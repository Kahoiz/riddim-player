//! What can be put in a module: the user's own first, and then what a search
//! finds.

use std::time::Instant;

use eframe::egui::{
    Id, Popup, PopupCloseBehavior, Rect, Response, ScrollArea, Sense, TextEdit, Ui, Vec2, pos2,
    vec2,
};

use super::{App, icons::Icon};
use crate::{
    home::{Item, Kind, Module, ROW_HEIGHT},
    icons,
    model::{Found, LIKED_SONGS, Track},
    ui::TYPING_PAUSE,
    widgets::{accent, paint_row, title_line, two_lines},
    worker::Request,
};

/// Starts the name of a list of what was found for this menu.
const SEARCH: &str = "home-search:";
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 352.0;
const COVER_SIZE: f32 = 34.0;
const PADDING: f32 = 6.0;
const SIGN_SIZE: f32 = 11.0;
const LONGEST_SEARCH: usize = 200;

pub(super) struct Adding {
    module: u64,
    kind: Kind,
    text: String,
    own: Vec<Item>,
    /// For what the text was when they were asked for.
    found: Vec<Item>,
    due: Option<Instant>,
}

impl Adding {
    fn list(&self) -> String {
        format!("{SEARCH}{}", self.text.trim())
    }

    fn is_for(&self, list: &str) -> bool {
        !self.text.trim().is_empty() && list == self.list()
    }

    fn shown(&self) -> Vec<&Item> {
        let text = self.text.trim().to_lowercase();
        let fits = |item: &&Item| {
            let has_text = |name: &str| name.to_lowercase().contains(&text);
            text.is_empty() || has_text(item.name()) || has_text(item.below())
        };
        let own: Vec<&Item> = self.own.iter().filter(fits).collect();
        let is_own = |item: &Item| own.iter().any(|own| own.uri() == item.uri());
        let found: Vec<&Item> = self.found.iter().filter(|item| !is_own(item)).collect();
        own.into_iter().chain(found).collect()
    }
}

impl App {
    pub(super) fn adding_menu(&mut self, button: &Response, id: Id, module: &Module) {
        let mut adding = self.home_page.adding.take();
        let is_other = adding.as_ref().is_some_and(|it| it.module != module.id);
        let is_open = Popup::is_id_open(&button.ctx, id);
        if is_open && (adding.is_none() || is_other) {
            adding = Some(Adding {
                module: module.id,
                kind: module.kind,
                text: String::new(),
                own: self.own_items(module.kind),
                found: Vec::new(),
                due: None,
            });
        }
        if !is_open && !is_other {
            adding = None;
        }
        let shown = adding.as_mut().filter(|_| is_open);
        let mut chosen = None;
        Popup::menu(button)
            .id(id)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if let Some(adding) = shown {
                    chosen = self.candidates(ui, adding, module);
                }
            });
        self.home_page.adding = adding;
        if let Some(item) = chosen {
            self.change_home(|home| {
                if module.holds(item.uri()) {
                    home.take_out(module.id, item.uri());
                } else {
                    home.add(module.id, vec![item]);
                }
            });
        }
    }

    /// Artists cannot be saved in Riddim, so there are none.
    pub(super) fn own_items(&self, kind: Kind) -> Vec<Item> {
        match kind {
            Kind::Albums => self.collection.albums().iter().map(Item::from).collect(),
            Kind::Podcasts => self.collection.shows().iter().map(Item::from).collect(),
            Kind::Playlists => {
                let playlists = self.collection.playlists().iter().map(Item::from);
                std::iter::once(Item::liked_songs())
                    .chain(playlists)
                    .collect()
            }
            Kind::Songs => {
                let songs = self.saved_tracks(LIKED_SONGS);
                songs.into_iter().map(Item::Song).collect()
            }
            Kind::Artists | Kind::Recents => Vec::new(),
        }
    }

    /// Gives the one to put in, or to take out if it is there.
    fn candidates(&mut self, ui: &mut Ui, adding: &mut Adding, module: &Module) -> Option<Item> {
        ui.set_width(WIDTH);
        let hint = match module.kind {
            Kind::Artists => "Search artists",
            _ => "Search",
        };
        let id = Id::unique("search for home");
        let is_new = ui.ctx().read_response(id).is_none();
        let field = ui.add(
            TextEdit::singleline(&mut adding.text)
                .id(id)
                .hint_text(hint)
                .char_limit(LONGEST_SEARCH)
                .margin(vec2(10.0, 5.0))
                .desired_width(f32::INFINITY),
        );
        if is_new {
            field.request_focus();
        }
        if field.changed() {
            adding.found.clear();
            let is_empty = adding.text.trim().is_empty();
            adding.due = (!is_empty).then(|| Instant::now() + TYPING_PAUSE);
        }
        self.search_when_due(ui, adding);

        let shown = adding.shown();
        let mut chosen = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .id_salt("candidates")
            .max_height(HEIGHT)
            .min_scrolled_height(HEIGHT)
            .show_rows(ui, ROW_HEIGHT, shown.len(), |ui, rows| {
                for item in &shown[rows] {
                    if self.candidate(ui, item, module.holds(item.uri())) {
                        chosen = Some((*item).clone());
                    }
                }
            });
        if chosen.is_some() {
            // For the next name.
            field.request_focus();
        }
        chosen
    }

    fn search_when_due(&self, ui: &Ui, adding: &mut Adding) {
        let Some(due) = adding.due else {
            return;
        };
        let wait = due.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            ui.ctx().request_repaint_after(wait);
            return;
        }
        adding.due = None;
        self.request(Request::Search {
            list: adding.list(),
            query: adding.text.trim().to_owned(),
        });
    }

    fn candidate(&mut self, ui: &mut Ui, item: &Item, is_in: bool) -> bool {
        let size = vec2(ui.available_width(), ROW_HEIGHT);
        let (_, area) = ui.allocate_space(size);
        let id = Id::unique(("for home", item.uri()));
        let response = ui.interact(area, id, Sense::click());
        paint_row(ui, area, false, response.hovered());
        let inside = area.shrink2(vec2(PADDING, (ROW_HEIGHT - COVER_SIZE) / 2.0));
        let picture = Rect::from_min_size(inside.min, Vec2::splat(COVER_SIZE));
        self.item_picture(ui, item, picture);
        let sign = inside.with_min_x(inside.right() - 2.0 * SIGN_SIZE);
        let text = Rect::from_min_max(
            pos2(picture.right() + 10.0, inside.top()),
            pos2(sign.left() - PADDING, inside.bottom()),
        );
        if item.below().is_empty() {
            title_line(ui, text, item.name(), false);
        } else {
            two_lines(ui, text, item.name(), item.below());
        }
        let (icon, color) = if is_in {
            (Icon::Remove, accent(ui))
        } else {
            (Icon::Plus, ui.visuals().weak_text_color())
        };
        icons::paint(ui.painter(), icon, sign, SIGN_SIZE, color);
        response.clicked()
    }

    /// Whether they were for this menu.
    pub(in crate::ui) fn learn_songs_for_home(&mut self, list: &str, songs: &[Track]) -> bool {
        self.learn_for_home(list, Kind::Songs, || {
            songs.iter().cloned().map(Item::Song).collect()
        })
    }

    pub(in crate::ui) fn learn_lists_for_home(&mut self, list: &str, found: &Found) -> bool {
        let Some(kind) = self.home_page.adding.as_ref().map(|adding| adding.kind) else {
            return list.starts_with(SEARCH);
        };
        if kind == Kind::Songs {
            return list.starts_with(SEARCH);
        }
        self.learn_for_home(list, kind, || match kind {
            Kind::Albums => found.albums.iter().map(Item::from).collect(),
            Kind::Artists => found.artists.iter().map(Item::from).collect(),
            Kind::Playlists => found.playlists.iter().map(Item::from).collect(),
            Kind::Podcasts => found.shows.iter().map(Item::from).collect(),
            Kind::Songs | Kind::Recents => Vec::new(),
        })
    }

    fn learn_for_home(
        &mut self,
        list: &str,
        kind: Kind,
        items: impl FnOnce() -> Vec<Item>,
    ) -> bool {
        if !list.starts_with(SEARCH) {
            return false;
        }
        let adding = self.home_page.adding.as_mut();
        if let Some(adding) = adding.filter(|it| it.kind == kind && it.is_for(list)) {
            adding.found = items();
        }
        true
    }
}
