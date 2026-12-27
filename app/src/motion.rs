//! Things glide to a new place instead of jumping there, and pages come into
//! view instead of popping in.

use std::f32::consts::PI;

use eframe::egui::{Context, Id, emath::easing, style::ScrollAnimation};

/// Slow enough to follow, short enough not to wait for.
const PACE: f32 = 0.25;
/// Smaller differences come from rounding while the page scrolls.
const SAME_PLACE: f32 = 0.5;
/// Two things happen one after the other.
const LEAVING_PACE: f32 = 1.8;
/// Up, across and down again, in seconds.
pub const SWING: f32 = 0.35;
/// How far a page slides.
const SLIDE: f32 = 48.0;

/// Also of what egui moves by itself, such as folders that open.
pub fn set_pace(context: &Context, is_animated: bool) {
    let pace = if is_animated { PACE } else { 0.0 };
    context.all_styles_mut(|style| style.animation_time = pace);
}

/// 0 when nothing is to move.
fn pace(context: &Context) -> f32 {
    context.global_style().animation_time
}

pub fn is_animated(context: &Context) -> bool {
    pace(context) > 0.0
}

/// From 0 to 1, for a row that began to leave its list `age` seconds ago.
pub fn leaving(context: &Context, age: f64) -> f32 {
    progress(age as f32, pace(context) * LEAVING_PACE)
}

/// From 0 to 1, for a pickup that was lifted at `since`.
pub fn swing(context: &Context, since: f64) -> f32 {
    let age = context.input(|input| input.time) - since;
    let progress = if is_animated(context) {
        progress(age as f32, SWING)
    } else {
        1.0
    };
    if progress < 1.0 {
        context.request_repaint();
    }
    progress
}

/// From 0 to 1.
fn progress(age: f32, pace: f32) -> f32 {
    if pace > 0.0 {
        (age / pace).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// For what has to scroll into view.
pub fn scroll(context: &Context) -> ScrollAnimation {
    ScrollAnimation::duration(pace(context))
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: f64,
    last_pass: u64,
}

impl Glide {
    fn at(&self, now: f64, pace: f32) -> f32 {
        let progress = progress((now - self.since) as f32, pace);
        self.from + (self.to - self.from) * easing::cubic_out(progress)
    }
}

/// How far from `place` to draw `id` now. What was not on screen a moment ago
/// appears where it belongs.
pub fn glide(context: &Context, id: Id, place: f32) -> f32 {
    let now = context.input(|input| input.time);
    let pass = context.cumulative_pass_nr();
    let pace = pace(context);
    let known = context.data(|data| data.get_temp::<Glide>(id));
    let mut glide = known
        .filter(|glide| glide.last_pass + 1 >= pass)
        .unwrap_or(Glide {
            from: place,
            to: place,
            since: now,
            last_pass: pass,
        });
    if (glide.to - place).abs() > SAME_PLACE {
        glide.from = glide.at(now, pace);
        glide.to = place;
        glide.since = now;
    }
    glide.last_pass = pass;
    context.data_mut(|data| data.insert_temp(id, glide));
    let offset = glide.at(now, pace) - glide.to;
    if offset != 0.0 {
        context.request_repaint();
    }
    offset
}

pub fn start_beat(context: &Context, id: Id) {
    start_beat_in(context, id, 0.0);
}

/// The same, but `wait` seconds from now.
pub fn start_beat_in(context: &Context, id: Id, wait: f32) {
    let since = context.input(|input| input.time) + f64::from(wait);
    context.data_mut(|data| data.insert_temp(beat_id(id), since));
    context.request_repaint();
}

/// From 0 to 1 and back, once after it was started.
pub fn beat(context: &Context, id: Id) -> f32 {
    long_beat(context, id, PACE)
}

/// The same, in as many `seconds`.
pub fn long_beat(context: &Context, id: Id, seconds: f32) -> f32 {
    let Some(since) = context.data(|data| data.get_temp::<f64>(beat_id(id))) else {
        return 0.0;
    };
    let now = context.input(|input| input.time);
    let seconds = if is_animated(context) { seconds } else { 0.0 };
    let progress = progress((now - since) as f32, seconds);
    if progress >= 1.0 {
        context.data_mut(|data| data.remove::<f64>(beat_id(id)));
        return 0.0;
    }
    context.request_repaint();
    (progress * PI).sin()
}

fn beat_id(id: Id) -> Id {
    id.with("beat")
}

/// 0 when `id` is first drawn, then up to 1.
pub fn fade_in(context: &Context, id: Id) -> f32 {
    let now = context.input(|input| input.time);
    let since = context.data_mut(|data| *data.get_temp_mut_or(id, now));
    let progress = progress((now - since) as f32, pace(context));
    if progress < 1.0 {
        context.request_repaint();
    }
    progress
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// It is simply there.
    AtOnce,
    /// A page further in.
    FromRight,
    /// On the way back.
    FromLeft,
}

/// A page, or something on it, coming into view.
#[derive(Clone, Copy)]
pub struct Entrance {
    way: Way,
    /// When it was first drawn, so that a slow frame does not skip the start.
    since: Option<f64>,
    now: f64,
    pace: f32,
}

impl Entrance {
    pub fn new(way: Way) -> Self {
        Self {
            way,
            since: None,
            now: 0.0,
            pace: PACE,
        }
    }

    /// Before anything is drawn in a frame.
    pub fn advance(&mut self, context: &Context) {
        self.now = context.input(|input| input.time);
        self.pace = pace(context);
        self.since.get_or_insert(self.now);
        if self.progress() < 1.0 {
            context.request_repaint();
        }
    }

    /// From 0 to 1, also for a page that is there at once.
    pub fn progress(&self) -> f32 {
        let age = self.since.map_or(0.0, |since| (self.now - since) as f32);
        easing::cubic_out(progress(age, self.pace))
    }

    pub fn page_opacity(&self) -> f32 {
        match self.way {
            Way::AtOnce => 1.0,
            Way::FromRight | Way::FromLeft => self.progress(),
        }
    }

    /// How far to the right to draw the page.
    pub fn page_offset(&self) -> f32 {
        let left = SLIDE * (1.0 - self.progress());
        match self.way {
            Way::AtOnce => 0.0,
            Way::FromRight => left,
            Way::FromLeft => -left,
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::RawInput;

    use super::*;

    fn offset(context: &Context, time: f64, place: Option<f32>) -> f32 {
        let input = RawInput {
            time: Some(time),
            ..RawInput::default()
        };
        let mut offset = 0.0;
        let mut output = context.run_ui(input, |ui| {
            if let Some(place) = place {
                offset = glide(ui.ctx(), Id::unique("row"), place);
            }
        });
        output.textures_delta.clear();
        offset
    }

    #[test]
    fn a_row_starts_where_it_was_and_ends_where_it_belongs() {
        let context = Context::default();
        set_pace(&context, true);
        assert_eq!(offset(&context, 0.0, Some(100.0)), 0.0);
        assert_eq!(offset(&context, 1.0, Some(40.0)), 60.0);
        let halfway = offset(&context, 1.1, Some(40.0));
        assert!(0.0 < halfway && halfway < 60.0, "{halfway}");
        assert_eq!(offset(&context, 1.3, Some(40.0)), 0.0);
    }

    #[test]
    fn nothing_moves_when_animations_are_off() {
        let context = Context::default();
        set_pace(&context, false);
        offset(&context, 0.0, Some(100.0));
        assert_eq!(offset(&context, 0.1, Some(40.0)), 0.0);
        assert_eq!(fade_in(&context, Id::unique("cover")), 1.0);
        let mut entrance = Entrance::new(Way::FromRight);
        entrance.advance(&context);
        assert_eq!(
            (entrance.page_offset(), entrance.page_opacity()),
            (0.0, 1.0)
        );
    }

    fn aged(way: Way, age: f64) -> Entrance {
        Entrance {
            way,
            since: Some(1.0),
            now: 1.0 + age,
            pace: PACE,
        }
    }

    #[test]
    fn a_page_slides_in_from_the_side_it_lies_on() {
        assert!(aged(Way::FromRight, 0.1).page_offset() > 0.0);
        assert!(aged(Way::FromLeft, 0.1).page_offset() < 0.0);
        assert_eq!(aged(Way::FromRight, 0.5).page_offset(), 0.0);
        let at_once = aged(Way::AtOnce, 0.0);
        assert_eq!((at_once.page_offset(), at_once.page_opacity()), (0.0, 1.0));
    }

    #[test]
    fn a_row_that_scrolls_into_view_does_not_glide() {
        let context = Context::default();
        offset(&context, 0.0, Some(100.0));
        offset(&context, 0.1, None);
        assert_eq!(offset(&context, 0.2, Some(40.0)), 0.0);
    }
}
