//! The arm that follows the song across the record, from the edge to the label.

mod arm;

use std::f32::consts::PI;

use eframe::egui::{CursorIcon, Id, Pos2, Rect, Sense, Ui, Vec2, emath::easing, lerp};

use crate::motion;

/// A place beside the record, counted like those of a song.
const BESIDE: f32 = -0.25;
/// Of the song. The pickup is lifted for any further way.
const JUMP: f32 = 0.02;
/// In points, of what is taken hold of. A small record has a small head.
const SMALLEST_GRIP: f32 = 26.0;
/// Of the radius of the record. The head is a little less.
const GRIP: f32 = 0.26;

#[derive(Debug, Default, PartialEq)]
pub struct Pickup {
    song: Option<String>,
    /// Of the song, from 0 to 1.
    progress: f32,
    needle: Option<Needle>,
    swing: Option<Swing>,
    /// Where the pointer holds it, as a place on the record.
    held_at: Option<f32>,
    /// From where the pointer took the head to where the needle was then.
    grip_offset: f32,
}

/// What the pointer does with the pickup. The places are shares of the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    Over(f32),
    LetGo(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Needle {
    /// From 0 at the edge to 1 at the label, or `BESIDE` the record.
    place: f32,
    /// From 0 on the record to 1.
    height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Swing {
    from: Needle,
    since: f64,
}

impl Pickup {
    /// `area` is that of the record. Without `progress` the needle is beside it.
    /// While it lies on the record it can be held and moved, if `can_be_held`.
    pub fn show(
        &mut self,
        ui: &Ui,
        area: Rect,
        song: Option<&str>,
        progress: Option<f32>,
        can_be_held: bool,
    ) -> Option<Held> {
        let radius = area.size().min_elem() / 2.0;
        let middle = area.center();
        let is_on_record = progress.is_some() && self.swing.is_none();
        let held = if can_be_held && (is_on_record || self.held_at.is_some()) {
            self.hold(ui, middle, radius)
        } else {
            self.held_at = None;
            None
        };
        let place = progress.map_or(BESIDE, |progress| progress.clamp(0.0, 1.0));
        let needle = match held {
            Some(Held::Over(place) | Held::LetGo(place)) => self.lie_at(song, place),
            None => self.follow(ui, song, place),
        };
        arm::paint(ui, middle, radius, needle.place, needle.height);
        held
    }

    /// The head is taken hold of where it was drawn last.
    fn hold(&mut self, ui: &Ui, middle: Pos2, radius: f32) -> Option<Held> {
        let place = self.needle.map_or(self.progress, |needle| needle.place);
        let size = (GRIP * radius).max(SMALLEST_GRIP);
        let grip = Rect::from_center_size(arm::head(middle, radius, place), Vec2::splat(size));
        let response = ui.interact(grip, Id::unique("pickup"), Sense::drag());
        let pointer = response.interact_pointer_pos();
        let pointer = pointer.map(|pointer| arm::place_at(middle, radius, pointer));
        if response.drag_started() {
            // It stays as far from the pointer as it was taken.
            self.grip_offset = pointer.map_or(0.0, |pointer| place - pointer);
        }
        if let Some(pointer) = pointer.filter(|_| response.dragged()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let over = (pointer + self.grip_offset).clamp(0.0, 1.0);
            self.held_at = Some(over);
            return Some(Held::Over(over));
        }
        response.on_hover_cursor(CursorIcon::Grab);
        self.held_at.take().map(Held::LetGo)
    }

    /// Under the pointer, at once and on the record.
    fn lie_at(&mut self, song: Option<&str>, place: f32) -> Needle {
        if self.song.as_deref() != song {
            self.song = song.map(str::to_owned);
        }
        self.swing = None;
        self.progress = place;
        let needle = Needle { place, height: 0.0 };
        self.needle = Some(needle);
        needle
    }

    /// Another swing starts from wherever the last one has come to.
    fn follow(&mut self, ui: &Ui, song: Option<&str>, progress: f32) -> Needle {
        let is_far = (progress - self.progress).abs() > JUMP;
        if let Some(from) = self.needle
            && (is_far || self.song.as_deref() != song)
        {
            let since = ui.input(|input| input.time);
            self.swing = Some(Swing { from, since });
        }
        if self.song.as_deref() != song {
            self.song = song.map(str::to_owned);
        }
        self.progress = progress;
        let mut needle = Needle {
            place: progress,
            height: 0.0,
        };
        if let Some(Swing { from, since }) = self.swing {
            let done = motion::swing(ui.ctx(), since);
            if done < 1.0 {
                needle.place = lerp(from.place..=progress, easing::cubic_in_out(done));
                needle.height = lerp(from.height..=(PI * done).sin(), done.sqrt());
            } else {
                self.swing = None;
            }
        }
        self.needle = Some(needle);
        needle
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, RawInput};

    use super::*;

    fn follow(
        pickup: &mut Pickup,
        context: &Context,
        time: f64,
        song: &str,
        progress: f32,
    ) -> Needle {
        let input = RawInput {
            time: Some(time),
            ..RawInput::default()
        };
        let mut needle = None;
        let mut output = context.run_ui(input, |ui| {
            needle = Some(pickup.follow(ui, Some(song), progress));
        });
        output.textures_delta.clear();
        needle.unwrap()
    }

    fn on_record(place: f32) -> Needle {
        Needle { place, height: 0.0 }
    }

    #[test]
    fn it_follows_a_song_and_swings_to_the_next() {
        let context = Context::default();
        motion::set_pace(&context, true);
        let mut pickup = Pickup::default();
        let mut at = |time, song, progress| follow(&mut pickup, &context, time, song, progress);
        assert_eq!(at(0.0, "a", 0.8), on_record(0.8), "it starts in place");
        assert_eq!(at(1.0, "a", 0.81), on_record(0.81));
        assert_eq!(at(2.0, "b", 0.0), on_record(0.81));
        let halfway = at(2.15, "b", 0.0);
        assert!(0.0 < halfway.place && halfway.place < 0.81 && halfway.height > 0.5);

        let skipped = at(2.15, "c", 0.0);
        assert_eq!(skipped, halfway, "it goes on from where it is");
        assert_eq!(at(3.0, "c", 0.01), on_record(0.01));

        assert_eq!(at(4.0, "c", 0.5), on_record(0.01));
        assert!(at(4.15, "c", 0.5).height > 0.5, "also within a song");
        assert_eq!(at(5.0, "c", 0.5), on_record(0.5));
    }

    #[test]
    fn where_the_head_is_held_tells_the_place_in_the_song() {
        let middle = eframe::egui::pos2(300.0, 200.0);
        let at = |distance: f32| arm::place_at(middle, 100.0, middle + Vec2::new(distance, 0.0));
        assert_eq!(at(95.0), 0.0, "the edge");
        assert_eq!(at(69.0), 1.0, "the label");
        assert!((at(82.0) - 0.5).abs() < 0.001);
        assert_eq!(at(400.0), 0.0, "beside the record");
        assert_eq!(at(0.0), 1.0, "on the label");
        let above = arm::place_at(middle, 100.0, middle - Vec2::new(0.0, 82.0));
        assert!((above - 0.5).abs() < 0.001, "only the distance counts");

        // The head lies between the edge and the label all the way.
        let mut last = f32::INFINITY;
        for place in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let distance = (arm::head(middle, 100.0, place) - middle).length();
            assert!(distance < last && distance > 50.0, "{place}: {distance}");
            last = distance;
        }
    }

    #[test]
    fn it_is_there_at_once_without_animations() {
        let context = Context::default();
        motion::set_pace(&context, false);
        let mut pickup = Pickup::default();
        follow(&mut pickup, &context, 0.0, "a", 0.8);
        assert_eq!(follow(&mut pickup, &context, 1.0, "b", 0.0), on_record(0.0));
    }
}
