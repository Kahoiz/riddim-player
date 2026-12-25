//! Offers to put a song back that was just removed from a playlist.

use eframe::egui::{
    Align2, Area, Context, Frame, Id, Label, Order, RichText, TextWrapMode, Ui, pos2,
};

use super::{App, PLAYER_HEIGHT};
use crate::{
    model::{List, Track},
    motion,
    widgets::{accent, pressed},
    worker::Request,
};

/// In seconds.
const OFFERED_FOR: f64 = 6.0;
const ABOVE_PLAYER: f32 = 14.0;
const LONGEST_TEXT: f32 = 360.0;

pub(super) struct Removed {
    playlist: List,
    song: Track,
    /// Where it was on screen.
    index: usize,
    since: f64,
}

impl App {
    pub(super) fn remove(&mut self, context: &Context, playlist: &List, song: Track) {
        let Some(index) = self.position_of(&song.uri) else {
            return;
        };
        self.slide_away(context, &playlist.uri, &song);
        self.tracks.retain(|track| track.uri != song.uri);
        self.selected = None;
        self.request(Request::RemoveSong {
            playlist: playlist.uri.clone(),
            song: song.uri.clone(),
        });
        self.removed = Some(Removed {
            playlist: playlist.clone(),
            song,
            index,
            since: context.input(|input| input.time),
        });
    }

    pub(super) fn offer_undo(&mut self, context: &Context) {
        let side_panel = self.side_panel_width(context);
        let Some(removed) = &mut self.removed else {
            return;
        };
        let now = context.input(|input| input.time);
        let is_offered = now - removed.since < OFFERED_FOR;
        let id = Id::unique(("undo", &removed.playlist.uri, &removed.song.uri));
        let opacity = context.animate_bool(id.with("stays"), is_offered);
        if !is_offered && opacity == 0.0 {
            self.removed = None;
            return;
        }
        let window = context.content_rect();
        let place = pos2(
            (window.left() + side_panel + window.right()) / 2.0,
            window.bottom() - PLAYER_HEIGHT - ABOVE_PLAYER,
        );
        let offer = Area::new(id)
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(place)
            .fade_in(false)
            .default_width(LONGEST_TEXT * 2.0)
            .show(context, |ui| {
                ui.multiply_opacity(opacity * motion::fade_in(context, id.with("comes")));
                Frame::popup(ui.style())
                    .show(ui, |ui| {
                        ui.horizontal(|ui| offer(ui, &removed.song.title)).inner
                    })
                    .inner
            });
        // It does not go away from under the pointer.
        if is_offered && offer.response.contains_pointer() {
            removed.since = now;
        }
        context.request_repaint_after_secs((removed.since + OFFERED_FOR - now).max(0.0) as f32);
        if offer.inner {
            self.undo_remove();
        }
    }

    /// Shown at once. The worker tells when Spotify does not agree.
    fn undo_remove(&mut self) {
        let Some(removed) = self.removed.take() else {
            return;
        };
        let list = removed.playlist.uri;
        if self.page.shows(&list) && self.position_of(&removed.song.uri).is_none() {
            let mut tracks = std::mem::take(&mut self.tracks);
            tracks.insert(removed.index.min(tracks.len()), removed.song.clone());
            self.arrange(&list, &mut tracks);
            self.tracks = tracks;
            self.selected = None;
        }
        self.request(Request::PutBack {
            playlist: list,
            song: removed.song,
        });
    }
}

/// Gives whether it is accepted.
fn offer(ui: &mut Ui, title: &str) -> bool {
    ui.scope(|ui| {
        ui.set_max_width(LONGEST_TEXT);
        let told = format!("Removed \"{title}\"");
        ui.add(Label::new(told).wrap_mode(TextWrapMode::Truncate));
    });
    let undo = ui.button(RichText::new("Undo").color(accent(ui)));
    pressed(ui, &undo)
}
