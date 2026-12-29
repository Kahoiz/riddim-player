//! From page to page, and back and forward again.

use std::time::Instant;

use eframe::egui::{Context, Key, Modifiers, PointerButton};

use super::{App, Page, SEARCH, arrival::Arrival};
use crate::{
    model::{Found, Track},
    motion::{Entrance, Way},
};

/// Each keeps its songs in memory.
const MOST_PAGES: usize = 20;

/// What browsers use.
pub(super) const MODIFIERS: Modifiers = if cfg!(target_os = "macos") {
    Modifiers::COMMAND
} else {
    Modifiers::ALT
};
pub(super) const BACK_KEY: Key = if cfg!(target_os = "macos") {
    Key::OpenBracket
} else {
    Key::ArrowLeft
};
pub(super) const FORWARD_KEY: Key = if cfg!(target_os = "macos") {
    Key::CloseBracket
} else {
    Key::ArrowRight
};

/// The pages around the one that is shown.
#[derive(Default)]
pub(super) struct History {
    /// The nearest last.
    pub(super) back: Vec<Shown>,
    forward: Vec<Shown>,
    /// The page was opened from the last one, and not from the sidebar.
    pub(super) is_step: bool,
}

/// A page as it was left.
pub(super) struct Shown {
    page: Page,
    tracks: Vec<Track>,
    found: Found,
    before_search: Option<Page>,
    is_step: bool,
}

impl History {
    /// The page this one was opened from.
    pub(super) fn step_back(&self) -> Option<&Page> {
        let last = self.back.last().filter(|_| self.is_step);
        last.map(|shown| &shown.page)
    }
}

impl App {
    /// From the sidebar.
    pub(super) fn open(&mut self, page: Page) {
        if page != self.page {
            self.leave();
        }
        self.history.is_step = false;
        self.turn_to(page, Way::AtOnce);
    }

    /// From the page shown now, with a button to go back there.
    pub(super) fn open_from_here(&mut self, page: Page) {
        self.leave();
        self.history.is_step = true;
        self.turn_to(page, Way::FromRight);
    }

    /// Without a way back to the page shown now.
    pub(super) fn turn_to(&mut self, page: Page, way: Way) {
        self.drawer.close();
        self.page_turned = Instant::now();
        self.first_click = None;
        self.picked.clear();
        self.entrance = Entrance::new(way);
        self.search.running = false;
        self.search.before = None;
        self.found = Found::default();
        self.artist_pages.fold();
        if let Page::Songs(list) = &page {
            // The saved copy is on screen in this very frame.
            let (tracks, order) = self.saved_tracks_and_order(&list.uri);
            self.tracks = tracks;
            self.learn_liked(&list.uri);
            self.arrival = self.arrival_in(&list.uri);
            self.selected = None;
            self.refresh(&list.uri, Some(order));
        }
        self.page = page;
    }

    /// Another page is about to be shown.
    pub(super) fn leave(&mut self) {
        let shown = self.put_away();
        self.history.forward.clear();
        self.history.back.push(shown);
        if self.history.back.len() > MOST_PAGES {
            self.history.back.remove(0);
        }
    }

    pub(super) fn go_back(&mut self) {
        if let Some(shown) = self.history.back.pop() {
            let left = self.put_away();
            self.history.forward.push(left);
            self.show_again(shown, Way::FromLeft);
        }
    }

    fn go_forward(&mut self) {
        if let Some(shown) = self.history.forward.pop() {
            let left = self.put_away();
            self.history.back.push(left);
            self.show_again(shown, Way::FromRight);
        }
    }

    /// The buttons on the side of a mouse, and the keys browsers use.
    pub(super) fn history_keys(&mut self, context: &Context) {
        let (back, forward) = context.input_mut(|input| {
            let back = input.pointer.button_pressed(PointerButton::Extra1)
                || input.key_pressed(Key::BrowserBack)
                || input.consume_key(MODIFIERS, BACK_KEY);
            let forward = input.pointer.button_pressed(PointerButton::Extra2)
                || input.key_pressed(Key::BrowserForward)
                || input.consume_key(MODIFIERS, FORWARD_KEY);
            (back, forward)
        });
        if back && self.drawer.is_open() {
            self.drawer.close();
        } else if back {
            self.go_back();
        } else if forward {
            self.go_forward();
        }
    }

    fn put_away(&mut self) -> Shown {
        Shown {
            page: self.page.clone(),
            tracks: std::mem::take(&mut self.tracks),
            found: std::mem::take(&mut self.found),
            before_search: self.search.before.take(),
            is_step: self.history.is_step,
        }
    }

    fn show_again(&mut self, shown: Shown, way: Way) {
        self.drawer.close();
        self.page_turned = Instant::now();
        self.first_click = None;
        self.picked.clear();
        self.entrance = Entrance::new(way);
        self.found_entrance = None;
        self.page = shown.page;
        self.tracks = shown.tracks;
        self.found = shown.found;
        self.selected = None;
        self.history.is_step = shown.is_step;
        self.search.running = false;
        self.search.due = None;
        self.search.before = shown.before_search;
        self.search.text.clear();
        if let Page::Songs(list) = &self.page {
            let query = list.uri.strip_prefix(SEARCH).unwrap_or_default();
            self.search.text.push_str(query);
            self.arrival = self.arrival_in(&list.uri);
            // The page is as it was left, which the saved copy may not be.
            self.refresh(&list.uri, None);
        } else {
            self.arrival = Arrival::WithPage;
        }
    }
}
