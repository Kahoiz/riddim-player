//! Songs that were just taken out of the list on screen. They slide away, and
//! only then does the row below move up.

use std::ops::RangeInclusive;

use eframe::egui::{Context, Id, Rect, Ui, UiBuilder, emath::easing, vec2};

use super::{App, RowLook, cover, song_row};
use crate::{model::Track, motion};

/// The part of the time in which the song slides away.
const SLIDING: f32 = 0.6;
/// When the gap begins to close.
const CLOSING: f32 = 0.35;

pub(super) struct Leaving {
    list: String,
    /// Where it was among the songs that are still there.
    index: usize,
    song: Track,
    since: f64,
    /// From 0 to 1.
    progress: f32,
}

impl Leaving {
    /// The part of its row that is still open.
    fn gap(&self) -> f32 {
        let closed = ((self.progress - CLOSING) / (1.0 - CLOSING)).max(0.0);
        1.0 - easing::cubic_in_out(closed)
    }

    /// The part of the way out it has gone.
    fn slid(&self) -> f32 {
        easing::cubic_in((self.progress / SLIDING).min(1.0))
    }
}

impl App {
    /// The song itself is removed by the caller.
    pub(super) fn slide_away(&mut self, context: &Context, list: &str, song: &Track) {
        let Some(index) = self.position_of(&song.uri) else {
            return;
        };
        for leaving in &mut self.leaving {
            if leaving.index > index {
                leaving.index -= 1;
            }
        }
        self.leaving.push(Leaving {
            list: list.to_owned(),
            index,
            song: song.clone(),
            since: context.input(|input| input.time),
            progress: 0.0,
        });
    }

    /// Before the songs of `list` are drawn.
    pub(super) fn advance_leaving(&mut self, context: &Context, list: &str) {
        let now = context.input(|input| input.time);
        for leaving in &mut self.leaving {
            leaving.progress = motion::leaving(context, now - leaving.since);
        }
        let tracks = &self.tracks;
        self.leaving.retain(|leaving| {
            let is_back = || tracks.iter().any(|track| track.uri == leaving.song.uri);
            leaving.progress < 1.0 && leaving.list == list && !is_back()
        });
        if !self.leaving.is_empty() {
            context.request_repaint();
        }
    }

    /// Keeps the gaps open above the row with the last of `songs`, for those
    /// that were among them. Gives where they are.
    pub(super) fn leave_gaps(
        &self,
        ui: &mut Ui,
        songs: RangeInclusive<usize>,
    ) -> Vec<(usize, Rect)> {
        let height = self.song_height();
        let mut gaps = Vec::new();
        for (which, leaving) in self.leaving.iter().enumerate() {
            if !songs.contains(&leaving.index) {
                continue;
            }
            let size = vec2(ui.available_width(), height);
            gaps.push((which, Rect::from_min_size(ui.cursor().min, size)));
            let step = height + ui.spacing().item_spacing.y;
            ui.add_space(step * leaving.gap());
        }
        gaps
    }

    /// Lies over the other rows, so that a second click does not reach them.
    pub(super) fn leaving_row(&mut self, ui: &mut Ui, which: usize, area: Rect) {
        let leaving = &self.leaving[which];
        let track = &leaving.song;
        let playback = self.playback.as_ref();
        let look = RowLook {
            selected: false,
            playing: playback.is_some_and(|playback| playback.track.uri == track.uri),
            rating: self.ratings.get(&track.uri),
            is_liked: self.liked.contains(&track.uri),
            is_compact: self.settings.compact,
            can_be_played: false,
            is_among_picked: false,
        };
        let cover = if look.is_compact {
            None
        } else {
            cover(&mut self.covers, &self.worker, track.cover.as_deref())
        };
        let slid = leaving.slid();
        let place = UiBuilder::new()
            .scope_id(Id::unique(("leaving", &track.uri)))
            .max_rect(area.translate(vec2(slid * area.width(), 0.0)));
        let mut ui = ui.new_child(place);
        // It fades by how far it has gone, not because it is disabled.
        ui.visuals_mut().disabled_alpha = 1.0;
        ui.disable();
        ui.multiply_opacity(1.0 - slid);
        song_row(&mut ui, track, cover, look, &leaving.list);
    }
}
