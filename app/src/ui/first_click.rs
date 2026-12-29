//! One click opens a list. If the user has chosen so, two play it, and the first
//! has to wait and see whether another one follows.

use std::time::{Duration, Instant};

use eframe::egui::Context;

use super::{App, Page};
use crate::{
    collection::Opened,
    model::{List, Track},
    worker::Request,
};

/// Songs that are newer than the saved ones replace them in the player only
/// when they are here this soon.
const JUST_STARTED: Duration = Duration::from_secs(2);

/// A list that opens unless it is clicked again.
pub(super) struct FirstClick {
    pub(super) list: List,
    from_page: bool,
    since: f64,
}

/// A list that plays from its first song when its songs are here.
pub(super) struct Awaited {
    list: String,
    /// The saved songs, which play meanwhile.
    playing: Vec<Track>,
    since: Instant,
}

impl App {
    /// `from_page` is for what is clicked outside of the sidebar.
    pub(super) fn obey_click(&mut self, context: &Context, opened: Opened, from_page: bool) {
        match opened {
            Opened::Home => self.open(Page::Home),
            Opened::Folder(folder) => self.open(Page::Folder(folder)),
            Opened::Played(list) => {
                let longest = longest_double_click(context);
                let is_second_click = self.awaited.as_ref().is_some_and(|awaited| {
                    awaited.list == list.uri && awaited.since.elapsed().as_secs_f64() < longest
                });
                if !is_second_click {
                    self.play_list(list.uri);
                }
            }
            Opened::List(list) => {
                let before = self.first_click.take();
                if before.is_some_and(|before| before.list == list) {
                    self.play_list(list.uri);
                    return;
                }
                let first_click = FirstClick {
                    list,
                    from_page,
                    since: context.input(|input| input.time),
                };
                let may_be_first = self.settings.double_click_plays_lists
                    && context.input(|input| input.pointer.any_click());
                if may_be_first {
                    self.first_click = Some(first_click);
                } else {
                    self.open_clicked(first_click);
                }
            }
        }
    }

    /// Opens what was clicked only once. A button that is down may still become
    /// the second click.
    pub(super) fn open_after_one_click(&mut self, context: &Context) {
        let Some(first_click) = &self.first_click else {
            return;
        };
        let longest = longest_double_click(context);
        let (now, is_down) = context.input(|input| (input.time, input.pointer.any_down()));
        let left = first_click.since + longest - now;
        if left > 0.0 {
            context.request_repaint_after(Duration::from_secs_f64(left));
        } else if !is_down && let Some(first_click) = self.first_click.take() {
            self.open_clicked(first_click);
        }
    }

    fn open_clicked(&mut self, clicked: FirstClick) {
        let page = Page::Songs(clicked.list);
        if clicked.from_page {
            self.open_from_here(page);
        } else {
            self.open(page);
        }
    }

    /// Plays it from the top, whatever page is shown.
    fn play_list(&mut self, list: String) {
        self.first_click = None;
        let songs = self.saved_tracks(&list);
        self.play_songs(&list, songs.clone(), 0);
        // The page may show the list, and not as it is saved.
        self.request(Request::List {
            uri: list.clone(),
            shown: None,
        });
        self.awaited = Some(Awaited {
            list,
            playing: songs,
            since: Instant::now(),
        });
    }

    /// The songs in `list` may be newer than the saved ones that play.
    pub(super) fn play_awaited(&mut self, list: &str, songs: &[Track]) {
        let Some(awaited) = self.awaited.take_if(|awaited| awaited.list == list) else {
            return;
        };
        let uris = |songs: &[Track]| -> Vec<String> {
            songs.iter().map(|song| song.uri.clone()).collect()
        };
        if uris(&awaited.playing) == uris(songs) {
            // The saved copy comes first. An empty list has none.
            self.awaited = Some(awaited).filter(|awaited| !awaited.playing.is_empty());
        } else if awaited.playing.is_empty() || awaited.since.elapsed() < JUST_STARTED {
            self.play_songs(list, songs.to_vec(), 0);
        }
    }
}

/// In seconds, from one click to the next.
fn longest_double_click(context: &Context) -> f64 {
    context.options(|options| options.input_options.max_double_click_delay)
}
