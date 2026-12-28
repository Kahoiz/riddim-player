//! Offers to put back a song that was just removed from a playlist, or playlists
//! that were just deleted, or a module of the front page.

use eframe::egui::{
    Align2, Area, Context, Frame, Id, Label, Order, RichText, TextWrapMode, Ui, pos2,
};

use super::{App, PLAYER_HEIGHT, Page};
use crate::{
    home::Module,
    model::{List, Playlist, Track},
    motion::{self, Way},
    widgets::{accent, pressed},
    worker::Request,
};

/// In seconds.
const OFFERED_FOR: f64 = 6.0;
const ABOVE_PLAYER: f32 = 14.0;
const LONGEST_TEXT: f32 = 360.0;

pub(super) struct Removed {
    what: What,
    id: Id,
    since: f64,
}

enum What {
    Songs {
        playlist: List,
        /// With where each was on screen when it was taken away, one after
        /// the other.
        songs: Vec<(usize, Track)>,
    },
    Playlists(Vec<(usize, Playlist)>),
    /// Off the front page.
    Module(usize, Box<Module>),
}

impl Removed {
    fn new(context: &Context, what: What) -> Self {
        let since = context.input(|input| input.time);
        Self {
            what,
            id: Id::unique(("undo", since.to_bits())),
            since,
        }
    }

    fn told(&self) -> String {
        match &self.what {
            What::Songs { songs, .. } => match songs.as_slice() {
                [(_, song)] => format!("Removed \"{}\"", song.title),
                songs => format!("Removed {} songs", songs.len()),
            },
            What::Module(_, module) if module.name.is_empty() => "Removed the module".to_owned(),
            What::Module(_, module) => format!("Removed \"{}\"", module.name),
            What::Playlists(deleted) => match deleted.as_slice() {
                [(_, playlist)] => format!("Deleted \"{}\"", playlist.name),
                deleted => format!("Deleted {} playlists", deleted.len()),
            },
        }
    }
}

impl App {
    /// Together, so that one Undo brings all of them back.
    pub(super) fn remove(&mut self, context: &Context, playlist: &List, songs: Vec<Track>) {
        let mut removed = Vec::new();
        for song in songs {
            let Some(index) = self.position_of(&song.uri) else {
                continue;
            };
            self.slide_away(context, &playlist.uri, &song);
            self.tracks.retain(|track| track.uri != song.uri);
            removed.push((index, song));
        }
        if removed.is_empty() {
            return;
        }
        self.selected = None;
        self.picked.clear();
        self.request(Request::RemoveSongs {
            playlist: playlist.uri.clone(),
            songs: removed.iter().map(|(_, song)| song.uri.clone()).collect(),
        });
        let what = What::Songs {
            playlist: playlist.clone(),
            songs: removed,
        };
        self.removed = Some(Removed::new(context, what));
    }

    /// They are gone from the sidebar already.
    fn delete_playlists(&mut self, context: &Context, deleted: Vec<(usize, Playlist)>) {
        let uris: Vec<String> = deleted.iter().map(|(_, it)| it.uri.clone()).collect();
        if uris.iter().any(|uri| self.page.shows(uri)) {
            self.turn_to(Page::Songs(List::liked_songs()), Way::AtOnce);
        }
        self.request(Request::DeletePlaylists(uris));
        self.removed = Some(Removed::new(context, What::Playlists(deleted)));
        context.request_repaint();
    }

    pub(super) fn offer_module_back(&mut self, context: &Context, index: usize, module: Module) {
        let what = What::Module(index, Box::new(module));
        self.removed = Some(Removed::new(context, what));
    }

    pub(super) fn offer_undo(&mut self, context: &Context) {
        let deleted = self.collection.take_deleted();
        if !deleted.is_empty() {
            self.delete_playlists(context, deleted);
        }
        let side_panel = self.side_panel_width(context);
        let Some(removed) = &mut self.removed else {
            return;
        };
        let now = context.input(|input| input.time);
        let is_offered = now - removed.since < OFFERED_FOR;
        let id = removed.id;
        let told = removed.told();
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
                    .show(ui, |ui| ui.horizontal(|ui| offer(ui, told)).inner)
                    .inner
            });
        // It does not go away from under the pointer.
        if is_offered && offer.response.contains_pointer() {
            removed.since = now;
        }
        context.request_repaint_after_secs((removed.since + OFFERED_FOR - now).max(0.0) as f32);
        if offer.inner {
            self.undo();
        }
    }

    /// Shown at once. The worker tells when Spotify does not agree.
    fn undo(&mut self) {
        let Some(removed) = self.removed.take() else {
            return;
        };
        match removed.what {
            What::Songs { playlist, songs } => self.put_songs_back(playlist.uri, songs),
            What::Playlists(deleted) => {
                self.collection.put_back(deleted);
                self.request(Request::RestorePlaylists);
            }
            What::Module(index, module) => self.put_module_back(index, *module),
        }
    }

    /// The one taken away last goes back first, so that each finds its place.
    fn put_songs_back(&mut self, list: String, songs: Vec<(usize, Track)>) {
        if self.page.shows(&list) {
            let mut tracks = std::mem::take(&mut self.tracks);
            for (index, song) in songs.iter().rev() {
                if !tracks.iter().any(|track| track.uri == song.uri) {
                    tracks.insert((*index).min(tracks.len()), song.clone());
                }
            }
            self.arrange(&list, &mut tracks);
            self.tracks = tracks;
            self.selected = None;
        }
        self.request(Request::PutBack {
            playlist: list,
            songs: songs.into_iter().map(|(_, song)| song).collect(),
        });
    }
}

/// Gives whether it is accepted.
fn offer(ui: &mut Ui, told: String) -> bool {
    ui.scope(|ui| {
        ui.set_max_width(LONGEST_TEXT);
        ui.add(Label::new(told).wrap_mode(TextWrapMode::Truncate));
    });
    let undo = ui.button(RichText::new("Undo").color(accent(ui)));
    pressed(ui, &undo)
}
