//! The front page. Its modules are moved by their heading and resized by their
//! corner, and always fit the grid.

use std::{
    fmt::Debug,
    hash::Hash,
    sync::Arc,
    time::{Duration, Instant},
};

use eframe::egui::{
    Align, Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id,
    Layout as Direction, PointerButton, Popup, PopupCloseBehavior, Pos2, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextureId, Ui, UiBuilder, UiKind, UiStackInfo, Vec2,
    pos2, scroll_area::ScrollBarVisibility, vec2,
};

use super::{App, SongClick, header, song_menu, stars_of, time};
use crate::{
    add_to_home,
    collection::{DraggedSong, Opened, paint_empty_slot},
    covers::large_version,
    home::{
        Background, Block, COLUMNS, HOME, Home, Item, Kind, LINE_HEIGHT, Layout, Module,
        NEW_RELEASES, RATED, Recents, Tiles, place, refresh,
    },
    icons::{self, Icon},
    landing,
    model::{Album, Artist, Track},
    motion, play_button,
    ratings::Rule,
    sidebar::scroll_towards_pointer,
    spotify::is_artist,
    stars,
    themes::adapt,
    widgets::{
        accent, one_line, paint_cover, paint_portrait, paint_row, pressed, quarters, round,
        title_line,
    },
    worker::Request,
};

mod adding;
mod module_menu;
mod presets;

use adding::Adding;

/// Between modules, both ways.
/// Spotify has new music on most days.
const NEW_RELEASES_ASKED_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After Spotify could not tell about rated songs.
pub(super) const RATED_ASKED_AGAIN_AFTER: Duration = Duration::from_secs(30);
const GAP: f32 = 10.0;
const ROW: f32 = 48.0;
/// Clear of the corners that modules are resized by.
const SCROLL_BAR_WIDTH: f32 = 12.0;
const PADDING: f32 = 12.0;
const HEADING_HEIGHT: f32 = 34.0;
const NAME_SIZE: f32 = 15.0;
const BIG_NAME_SIZE: f32 = 22.0;
const TOOL_SIZE: f32 = 13.0;
const ARROW_SIZE: f32 = 11.0;
/// Around the sign of a button.
const TOOL_MARGIN: f32 = 9.0;
const CORNER: f32 = 18.0;
const ROUNDING: u8 = 8;
/// Lights up around what the pointer is on.
const REACH: f32 = 6.0;
const HEART_SHARE: f32 = 0.4;
/// Covers this small are sharp enough as they come.
const SMALL_COVER: f32 = 64.0;
/// Shows the place of the first one in an empty module.
const USUAL_COUNT: usize = 4;
const LENGTH_WIDTH: f32 = 44.0;
/// Rows narrower than this leave out the stars, or the length too.
const ROOM_FOR_STARS: f32 = 330.0;
const ROOM_FOR_LENGTH: f32 = 200.0;
/// How far a panel and a colour from a cover are from that of the page.
const PANEL_SHARE: f32 = 0.05;
const COVER_SHARE: f32 = 0.32;

#[derive(Default)]
pub(super) struct HomePage {
    held: Option<Held>,
    /// Something in a module on its way to another place there.
    held_item: Option<(u64, String)>,
    adding: Option<Adding>,
    /// One that was sent on, or back.
    turned: Option<(u64, bool)>,
    /// It was just created: what should be in it?
    new_module: Option<u64>,
    is_unsaved: bool,
}

impl HomePage {
    pub(super) fn held_uri(&self) -> Option<&str> {
        self.held_item.as_ref().map(|(_, uri)| uri.as_str())
    }
}

/// Whether a module that scrolls sideways has more on either side.
#[derive(Clone, Copy)]
struct More {
    back: bool,
    further: bool,
}

struct Held {
    module: u64,
    by: Handle,
    /// From the corner it is held by to the pointer.
    offset: Vec2,
    before: Vec<Block>,
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Grip,
    Corner,
}

enum TileClick {
    Open(Opened),
    Play,
    Song(Track, SongClick),
    TakeOut,
}

/// Where the blocks are, in points.
struct Grid {
    column: f32,
}

impl Grid {
    fn of(width: f32) -> Self {
        let columns = COLUMNS as f32;
        Self {
            column: (width - GAP * (columns - 1.0)) / columns,
        }
    }

    fn width(&self, columns: usize) -> f32 {
        columns as f32 * (self.column + GAP) - GAP
    }

    fn height(rows: usize) -> f32 {
        rows as f32 * (ROW + GAP) - GAP
    }

    fn nearest(&self, distance: Vec2) -> (usize, usize) {
        let steps = |distance: f32, step: f32| (distance / step).round().max(0.0) as usize;
        (
            steps(distance.x, self.column + GAP),
            steps(distance.y, ROW + GAP),
        )
    }

    fn places(&self, blocks: &[Block], layout: Layout) -> Vec<Rect> {
        let mut top = 0.0;
        let place = |block: &Block| match layout {
            Layout::Shelves => {
                let height = Self::height(block.shelf_height);
                let shelf = vec2(self.width(COLUMNS), height);
                let place = Rect::from_min_size(pos2(0.0, top), shelf);
                top = place.bottom() + GAP;
                place
            }
            Layout::Board => {
                let left = block.column as f32 * (self.column + GAP);
                let top = block.row as f32 * (ROW + GAP);
                let size = vec2(self.width(block.width), Self::height(block.height));
                Rect::from_min_size(pos2(left, top), size)
            }
        };
        blocks.iter().map(place).collect()
    }
}

impl App {
    pub(super) fn home_page(&mut self, ui: &mut Ui) {
        self.ask_for_new_releases();
        // Below all that is on the page, which has menus of its own.
        let page = ui.interact(ui.max_rect(), Id::unique("home page"), Sense::CLICK);
        page.context_menu(|ui| self.kinds(ui));
        header::name_row(ui, self.name_ends_at, |ui| {
            header::name(ui, "Home");
            let plus = icons::toggle_response(ui, Icon::Plus, TOOL_SIZE, "New module", false);
            Popup::menu(&plus).show(|ui| {
                self.kinds(ui);
            });
            self.layout_button(ui);
        });
        self.problems(ui);
        if self.home.modules.is_empty() {
            self.presets(ui);
        } else {
            ScrollArea::vertical()
                .id_salt(HOME)
                .auto_shrink(false)
                .show(ui, |ui| self.modules(ui));
        }
        let is_down = ui.input(|input| input.pointer.any_down());
        if !is_down {
            self.home_page.held_item = None;
        }
        // Once, and not all along a drag.
        if self.home_page.is_unsaved && !is_down {
            self.save_home();
        }
    }

    /// Shows how the modules lie now.
    fn layout_button(&mut self, ui: &mut Ui) {
        let (icon, name, other) = match self.settings.home.layout {
            Layout::Shelves => (Icon::Shelves, "Switch to board", Layout::Board),
            Layout::Board => (Icon::Board, "Switch to shelves", Layout::Shelves),
        };
        if icons::toggle(ui, icon, TOOL_SIZE, name, false) {
            self.settings.home.layout = other;
            self.save_settings();
        }
    }

    /// Of a new module.
    fn kinds(&mut self, ui: &mut Ui) {
        for kind in Kind::ALL {
            if ui.button(kind.name()).clicked() {
                self.create_module(kind);
            }
        }
    }

    fn create_module(&mut self, kind: Kind) {
        let mut id = 0;
        self.change_home(|home| id = home.create(kind));
        self.home_page.new_module = Some(id);
    }

    /// It is saved once the button of the mouse is up.
    pub(super) fn change_home(&mut self, change: impl FnOnce(&mut Home)) {
        change(Arc::make_mut(&mut self.home));
        self.home_page.is_unsaved = true;
        // A module may have got another rule.
        self.arrange_rated();
        self.ask_for_new_releases();
    }

    /// The lists of the modules that show rated songs. What is to show of a
    /// song that is only known by its rating is asked for, once, and again a
    /// while after that has failed.
    pub(super) fn arrange_rated(&mut self) {
        let home = Arc::clone(&self.home);
        let rated = home.modules.iter().filter(|it| it.kind == Kind::Rated);
        let rules: Vec<Rule> = rated.map(|module| module.rule).collect();
        Arc::make_mut(&mut self.rated).arrange(&self.ratings, rules.iter().copied());
        let has_just_failed = self
            .rated_failed
            .is_some_and(|failed| failed.elapsed() < RATED_ASKED_AGAIN_AFTER);
        if rules.is_empty() || has_just_failed {
            return;
        }
        let mut unknown = self.rated.unknown(&self.ratings);
        unknown.retain(|song| self.rated_asked.insert(song.clone()));
        if !unknown.is_empty() {
            self.request(Request::RatedSongs(unknown));
        }
    }

    /// The worker could not tell about these. They are asked for with the next
    /// change after a while, and not with every one while Spotify is away.
    pub(super) fn ask_for_rated_again(&mut self, songs: &[String]) {
        for song in songs {
            self.rated_asked.remove(song);
        }
        self.rated_failed = Some(Instant::now());
    }

    /// When a module shows them, and again now and then: Riddim can stay
    /// open for days, and the first time may have failed.
    pub(super) fn ask_for_new_releases(&mut self) {
        let is_due = self
            .new_releases_asked
            .is_none_or(|asked| asked.elapsed() >= NEW_RELEASES_ASKED_EVERY);
        if !is_due {
            return;
        }
        let mut modules = self.home.modules.iter();
        if modules.any(|module| module.kind == Kind::NewReleases) {
            self.new_releases_asked = Some(Instant::now());
            self.request(Request::NewReleases);
        }
    }

    pub(super) fn hear_new_releases(&mut self, albums: &[Album]) {
        let items: Vec<Item> = albums.iter().map(Item::from).collect();
        if let Err(error) = self.store.write(NEW_RELEASES, &items) {
            log::error!("new releases: {error:#}");
        }
        self.new_releases = Arc::new(items);
    }

    pub(super) fn learn_rated(&mut self, songs: Vec<Track>) {
        if !songs.is_empty() {
            Arc::make_mut(&mut self.rated).learn(songs);
            let known = self.rated.known(&self.ratings);
            if let Err(error) = self.store.write(RATED, &known) {
                log::error!("rated songs: {error:#}");
            }
        }
        self.arrange_rated();
    }

    pub(super) fn save_home(&mut self) {
        self.home_page.is_unsaved = false;
        if let Err(error) = self.store.write(HOME, &*self.home) {
            log::error!("home: {error:#}");
            self.tell_problem(format!("Home was not saved: {error:#}"));
        }
    }

    /// From a menu, wherever that was.
    pub(super) fn add_to_home(&mut self, context: &Context) {
        add_to_home::offer(context, &self.home);
        let Some(addition) = add_to_home::take(context) else {
            return;
        };
        let Some(kind) = addition.items.first().map(Item::kind) else {
            return;
        };
        self.change_home(|home| {
            let module = addition.module.unwrap_or_else(|| home.create(kind));
            home.add(module, addition.items);
        });
        self.save_home();
        motion::start_beat(context, Id::unique(HOME));
    }

    pub(super) fn put_module_back(&mut self, index: usize, module: Module) {
        self.change_home(|home| home.put_back(index, module));
        self.save_home();
    }

    /// Playlists get other names and covers.
    pub(super) fn refresh_home(&mut self) {
        let now = |uri: &str| self.collection.playlist(uri).map(Item::from);
        let mut home = Arc::clone(&self.home);
        let mut recents = Arc::clone(&self.recents);
        let played = Arc::make_mut(&mut recents).of_mut(Kind::Playlists);
        let are_recents_changed = refresh(played.iter_mut(), now);
        if refresh(Arc::make_mut(&mut home).items_mut(), now) {
            self.home = home;
            self.save_home();
        }
        if are_recents_changed {
            self.recents = recents;
            self.save_recents(Kind::Playlists);
        }
    }

    /// The song, who it is by, and the list it is played from.
    pub(super) fn remember_played(&mut self) {
        let Some(playback) = self.playback.as_ref().filter(|it| it.clock.playing) else {
            return;
        };
        let song = Item::Song(playback.track.clone());
        let list = playback.list.as_deref();
        let list = list.and_then(|list| self.known_item(list));
        // On the page of an artist, the songs of others with them are theirs too.
        let kind = list.as_ref().map(Item::kind);
        let maker = self.maker_of(&playback.track);
        let maker = maker.filter(|maker| Some(maker.kind()) != kind);
        for item in [Some(song), maker, list].into_iter().flatten() {
            let kind = item.kind();
            let without_portrait =
                (kind == Kind::Artists && item.covers().is_empty()).then(|| item.uri().to_owned());
            if Arc::make_mut(&mut self.recents).remember(item) {
                self.save_recents(kind);
                if let Some(artist) = without_portrait {
                    self.request(Request::Portrait(artist));
                }
            }
        }
    }

    /// The first artist of a song, as the others are guests, or the podcast of an
    /// episode.
    fn maker_of(&self, song: &Track) -> Option<Item> {
        let maker = song.links.as_ref()?.artists.first()?;
        self.known_item(&maker.uri).or_else(|| {
            is_artist(&maker.uri).then(|| {
                Item::from(&Artist {
                    uri: maker.uri.clone(),
                    name: maker.name.clone(),
                    cover: None,
                })
            })
        })
    }

    pub(super) fn show_portrait(&mut self, artist: &Artist) {
        let artists = Arc::make_mut(&mut self.recents).of_mut(Kind::Artists);
        let now = |uri: &str| (uri == artist.uri).then(|| Item::from(artist));
        if refresh(artists.iter_mut(), now) {
            self.save_recents(Kind::Artists);
        }
    }

    fn save_recents(&self, kind: Kind) {
        let (file, items) = (Recents::file(kind), self.recents.of(kind));
        if let Err(error) = self.store.write(&file, &items) {
            log::error!("{file}: {error:#}");
        }
    }

    /// Something on this page may be known from nowhere else.
    fn known_item(&self, uri: &str) -> Option<Item> {
        let elsewhere = self
            .item_of(uri)
            .or_else(|| self.artist_shown(uri).as_ref().map(Item::from));
        elsewhere.or_else(|| {
            let picked = self.home.modules.iter().flat_map(|module| &module.items);
            let played = Recents::KINDS
                .iter()
                .flat_map(|kind| self.recents.of(*kind));
            picked.chain(played).find(|item| item.uri() == uri).cloned()
        })
    }

    fn modules(&mut self, ui: &mut Ui) {
        let home = Arc::clone(&self.home);
        let layout = self.settings.home.layout;
        let width = ui.available_width() - SCROLL_BAR_WIDTH;
        let grid = Grid::of(width);
        let places = grid.places(&home.blocks(), layout);
        let bottom = places.iter().map(Rect::bottom).fold(0.0, f32::max);
        let held = self.home_page.held.as_ref();
        let held = held.map(|held| (held.module, held.by, held.offset));
        // There is room to move or grow into.
        let room = if held.is_some() { Grid::height(4) } else { 0.0 };
        let (_, page) = ui.allocate_space(vec2(width, bottom + room));
        let corner = page.min.to_vec2();
        let mut lifted = None;
        for (module, place) in home.modules.iter().zip(&places) {
            let is_lifted = held.is_some_and(|(id, by, _)| id == module.id && by == Handle::Grip);
            if is_lifted {
                lifted = Some((module, *place));
                continue;
            }
            if self.home_page.new_module == Some(module.id) {
                ui.scroll_to_rect(place.translate(corner), None);
            }
            let place = gliding(ui, ("module", module.id), *place).translate(corner);
            if ui.is_rect_visible(place) {
                self.module(ui, module, place);
            }
        }
        if let (Some((module, slot)), Some((_, _, offset))) = (lifted, held) {
            let stroke = Stroke::new(1.5, accent(ui));
            let rounding = CornerRadius::same(ROUNDING);
            let painter = ui.painter();
            painter.rect_stroke(slot.translate(corner), rounding, stroke, StrokeKind::Inside);
            let pointer = ui.ctx().pointer_latest_pos().unwrap_or(page.min);
            let place = Rect::from_min_size(pointer - offset, slot.size());
            // It comes to its place from where it is let go.
            gliding(ui, ("module", module.id), place.translate(-corner));
            let shadow = ui.visuals().popup_shadow;
            ui.painter().add(shadow.as_shape(place, rounding));
            self.module(ui, module, place);
        }
        self.follow_pointer(ui, page.min, &grid, &places);
    }

    fn follow_pointer(&mut self, ui: &Ui, corner: Pos2, grid: &Grid, places: &[Rect]) {
        let Some(held) = &self.home_page.held else {
            return;
        };
        let pointer = ui.ctx().pointer_latest_pos();
        let is_down = ui.input(|input| input.pointer.primary_down());
        let modules = &self.home.modules;
        let index = modules.iter().position(|module| module.id == held.module);
        let (Some(pointer), Some(index), true) = (pointer, index, is_down) else {
            self.home_page.held = None;
            return;
        };
        scroll_towards_pointer(ui);
        if held.by == Handle::Corner {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
        }
        let at = pointer - held.offset - corner;
        let layout = self.settings.home.layout;
        if layout == Layout::Shelves && held.by == Handle::Grip {
            let (top, bottom) = (at.y, at.y + places[index].height());
            let above = index.checked_sub(1);
            let above = above.filter(|above| top < places[*above].center().y);
            let below = places.get(index + 1);
            let below = below.filter(|below| bottom > below.center().y);
            if let Some(other) = above.or(below.map(|_| index + 1)) {
                self.change_home(|home| home.modules.swap(index, other));
            }
            return;
        }
        let before = held.before.clone();
        let mut wanted = before[index];
        match held.by {
            Handle::Grip => (wanted.column, wanted.row) = grid.nearest(at),
            Handle::Corner => {
                let size = at - places[index].min.to_vec2() + Vec2::splat(GAP);
                let (width, height) = grid.nearest(size);
                if layout == Layout::Board {
                    wanted.width = width.min(COLUMNS - wanted.column);
                    wanted.height = height;
                } else {
                    wanted.shelf_height = height;
                }
            }
        }
        let mut blocks = before;
        place(&mut blocks, index, wanted);
        if blocks != self.home.blocks() {
            self.change_home(|home| home.arrange(|all| all.copy_from_slice(&blocks)));
        }
    }

    fn hold(&mut self, module: u64, by: Handle, offset: Vec2) {
        self.home_page.held = Some(Held {
            module,
            by,
            offset,
            before: self.home.blocks(),
        });
    }

    fn module(&mut self, ui: &mut Ui, module: &Module, area: Rect) {
        let id = Id::unique(("module", module.id));
        let (fill, is_painted) = self.fill(ui, module);
        // What scrolls out of sight fades into this colour.
        let frame = UiStackInfo::new(UiKind::Frame).with_frame(Frame::new().fill(fill));
        let place = UiBuilder::new().id_salt(id).max_rect(area);
        let ui = &mut ui.new_child(place.ui_stack_info(frame));
        ui.shrink_clip_rect(area.expand2(vec2(REACH, 0.0)));
        if is_painted {
            ui.painter()
                .rect_filled(area, CornerRadius::same(ROUNDING), fill);
            adapt(ui.visuals_mut(), fill);
        }
        let heading = area.with_max_y(area.top() + HEADING_HEIGHT);
        // An open shelf starts where the name of the page does.
        let is_open_shelf = !is_painted && self.settings.home.layout == Layout::Shelves;
        let padding = if is_open_shelf { 0.0 } else { PADDING };
        let top = if module.name.is_empty() {
            area.top() + PADDING
        } else {
            heading.bottom() + 2.0
        };
        let inside = Rect::from_min_max(
            pos2(area.left() + padding, top),
            area.max - vec2(padding, PADDING),
        );
        let more = self.items(ui, module, inside);
        let heading = heading.shrink2(vec2(padding, 0.0));
        self.heading(ui, module, area, heading, fill, more);
        self.corner(ui, module, area);
        self.open_when_new(ui, module, heading);
    }

    fn open_when_new(&mut self, ui: &Ui, module: &Module, heading: Rect) {
        let is_new = self.home_page.new_module == Some(module.id);
        // The click that created it would close the menu again.
        let is_clicking = ui.input(|input| input.pointer.any_click());
        if !is_new || is_clicking || !ui.clip_rect().contains_rect(heading) {
            return;
        }
        self.home_page.new_module = None;
        if !module.kind.fills_itself() {
            let id = Id::unique(("module", module.id));
            Popup::open_id(ui.ctx(), id.with("add"));
        }
    }

    /// And whether it differs from the page.
    fn fill(&self, ui: &Ui, module: &Module) -> (Color32, bool) {
        let page = ui.visuals().panel_fill;
        let panel = page.lerp_to_gamma(ui.visuals().strong_text_color(), PANEL_SHARE);
        let mut options = self.settings.home;
        let background = module.background.unwrap_or(*options.background());
        match background {
            Background::None => (page, false),
            Background::Panel => (panel, true),
            Background::Own(color) => (color.into(), true),
            Background::FromCovers => {
                let color = self.items_of(module).iter().find_map(|item| {
                    let cover = item.covers().first()?;
                    let small = self.covers.color(cover);
                    small.or_else(|| self.covers.color(&large_version(cover)?))
                });
                let id = Id::unique(("tint", module.id));
                let shown = ui.ctx().animate_bool_responsive(id, color.is_some());
                let tint = color.map_or(panel, |color| page.lerp_to_gamma(color, COVER_SHARE));
                (panel.lerp_to_gamma(tint, shown), true)
            }
        }
    }

    fn items_of<'a>(&'a self, module: &'a Module) -> &'a [Item] {
        match module.kind {
            Kind::Recents => self.recents.of(module.recent),
            Kind::Rated => self.rated.of(module.rule),
            Kind::NewReleases => &self.new_releases,
            _ => &module.items,
        }
    }

    fn heading(
        &mut self,
        ui: &mut Ui,
        module: &Module,
        area: Rect,
        heading: Rect,
        fill: Color32,
        more: Option<More>,
    ) {
        let id = Id::unique(("module", module.id));
        let (more_id, add_id) = (id.with("more"), id.with("add"));
        let is_open = |id: Id| Popup::is_id_open(ui.ctx(), id);
        let is_menu_open = is_open(more_id) || is_open(add_id);
        let held = self.home_page.held.as_ref().map(|held| held.module);
        let is_dragging = ui.input(|input| input.pointer.is_decidedly_dragging());
        let whole = ui.interact(area, id.with("area"), Sense::hover());
        let is_pointed_at = whole.contains_pointer() && !is_dragging;
        let has_tools =
            held == Some(module.id) || is_menu_open || (held.is_none() && is_pointed_at);

        if has_tools && module.name.is_empty() {
            // What this hides is not to be clicked.
            ui.interact(heading, id.with("heading"), Sense::CLICK);
            ui.painter()
                .rect_filled(heading, CornerRadius::same(ROUNDING), fill);
        }
        let from_the_right = Direction::right_to_left(Align::Center);
        let place = UiBuilder::new()
            // The signs end where the pictures do.
            .max_rect(heading.with_max_x(heading.right() + TOOL_MARGIN))
            .layout(from_the_right);
        let tools = &mut ui.new_child(place);
        tools.spacing_mut().item_spacing.x = 0.0;
        if let Some(more) = more {
            self.arrows(tools, module, more);
        }
        if has_tools {
            self.tools(tools, module, (more_id, add_id));
            self.grip(tools, module, area);
        }
        let name = heading.with_max_x(tools.min_rect().left().min(heading.right()));
        let text = RichText::new(&module.name).size(NAME_SIZE).strong();
        one_line(ui, name, text);
    }

    fn arrows(&mut self, ui: &mut Ui, module: &Module, more: More) {
        for (icon, name, is_onward, is_enabled) in [
            (Icon::Arrow(0.0), "Further", true, more.further),
            (Icon::Back, "Back", false, more.back),
        ] {
            let arrow = |ui: &mut Ui| icons::button(ui, icon, ARROW_SIZE, name);
            if ui.add_enabled_ui(is_enabled, arrow).inner {
                self.home_page.turned = Some((module.id, is_onward));
            }
        }
        ui.add_space(PADDING);
    }

    fn grip(&mut self, ui: &mut Ui, module: &Module, area: Rect) {
        let size = Vec2::splat(TOOL_SIZE + 2.0 * TOOL_MARGIN);
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let id = Id::unique(("module", module.id)).with("grip");
        let response = ui.interact(place, id, Sense::DRAG);
        if response.drag_started_by(PointerButton::Primary) {
            let from = ui.input(|input| input.pointer.press_origin());
            let from = from.unwrap_or(area.min);
            self.hold(module.id, Handle::Grip, from - area.min);
        }
        let color = if response.hovered() || response.dragged() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        icons::paint(ui.painter(), Icon::Grip, place, TOOL_SIZE, color);
        response.on_hover_text("Drag to move");
    }

    fn tools(&mut self, ui: &mut Ui, module: &Module, (more_id, add_id): (Id, Id)) {
        let is_open = Popup::is_id_open(ui.ctx(), more_id);
        let more = icons::toggle_response(ui, Icon::More, TOOL_SIZE, "More", is_open);
        self.module_menu(&more, more_id, module);
        if !module.kind.fills_itself() {
            let is_open = Popup::is_id_open(ui.ctx(), add_id);
            let add = icons::toggle_response(ui, Icon::Plus, TOOL_SIZE, "Add", is_open);
            self.adding_menu(&add, add_id, module);
        }
    }

    fn module_menu(&mut self, button: &Response, id: Id, module: &Module) {
        let mut chosen = module.clone();
        let menu = Popup::menu(button)
            .id(id)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .show(|ui| module_menu::show(ui, id, &mut chosen));
        // A choice counts when the button of the mouse goes down, and the menu
        // may then grow and move away from under the pointer. So what closes it
        // is a press beside it, not the click that ends there.
        let is_left = menu.as_ref().is_some_and(|menu| {
            let now = menu.response.rect;
            // Where it was when the pointer was put there: a choice resizes it
            // in the frame it is made in.
            let place = id.with("place");
            let before = button.ctx.data(|data| data.get_temp::<Rect>(place));
            button.ctx.data_mut(|data| data.insert_temp(place, now));
            let pressed_at = button.ctx.input(|input| {
                let at = input.pointer.interact_pos();
                at.filter(|_| input.pointer.any_pressed())
            });
            let is_beside = pressed_at
                .is_some_and(|at| !now.contains(at) && !before.is_some_and(|it| it.contains(at)));
            is_beside && !button.contains_pointer()
        });
        if is_left {
            Popup::close_id(&button.ctx, id);
        }
        if menu.is_some_and(|menu| menu.inner) {
            Popup::close_id(&button.ctx, id);
            self.remove_module(&button.ctx, module.id);
        } else if chosen != *module {
            self.change_home(|home| {
                if let Some(module) = home.module_mut(chosen.id) {
                    *module = chosen;
                }
            });
        }
    }

    fn corner(&mut self, ui: &mut Ui, module: &Module, area: Rect) {
        let place = Rect::from_min_max(area.max - Vec2::splat(CORNER), area.max);
        let id = Id::unique(("module", module.id)).with("corner");
        let response = ui
            .interact(place, id, Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeNwSe)
            .on_hover_text("Drag to resize");
        let held = self.home_page.held.as_ref();
        let is_held =
            held.is_some_and(|held| held.module == module.id && held.by == Handle::Corner);
        if response.drag_started() {
            let from = ui.input(|input| input.pointer.press_origin());
            self.hold(
                module.id,
                Handle::Corner,
                from.unwrap_or(area.max) - area.max,
            );
        }
        if is_held || (held_is_none(self) && ui.rect_contains_pointer(area)) {
            let color = if is_held || response.hovered() {
                accent(ui)
            } else {
                ui.visuals().weak_text_color()
            };
            let stroke = Stroke::new(1.5, color);
            for size in [5.0, 10.0] {
                let corner = area.max - Vec2::splat(4.0);
                let line = [corner - vec2(size, 0.0), corner - vec2(0.0, size)];
                ui.painter().line_segment(line, stroke);
            }
        }
    }

    fn remove_module(&mut self, context: &Context, id: u64) {
        let mut removed = None;
        self.change_home(|home| removed = home.remove(id));
        if let Some((index, module)) = removed {
            self.offer_module_back(context, index, module);
        }
    }

    /// `None` when all of them can be seen, or scroll down.
    fn items(&mut self, ui: &mut Ui, module: &Module, area: Rect) -> Option<More> {
        let recents = Arc::clone(&self.recents);
        let rated = Arc::clone(&self.rated);
        let new_releases = Arc::clone(&self.new_releases);
        let items = match module.kind {
            Kind::Recents => recents.of(module.recent),
            Kind::Rated => rated.of(module.rule),
            Kind::NewReleases => &new_releases,
            _ => &module.items,
        };
        let layout = self.settings.home.layout;
        if items.is_empty() {
            let tiles = Tiles::of(module.look, USUAL_COUNT, area.size(), layout, 1);
            nothing_yet(ui, module, &tiles, area);
            return None;
        }
        let has_more_than_names = items.iter().any(|item| !item.below().is_empty());
        let text_lines = if has_more_than_names { 2 } else { 1 };
        let (tiles, items) = if module.kind == Kind::Recents {
            let tiles = Tiles::one_page(module.look, area.size(), layout, text_lines);
            (tiles, &items[..items.len().min(tiles.on_page())])
        } else {
            let tiles = Tiles::of(module.look, items.len(), area.size(), layout, text_lines);
            (tiles, items)
        };
        let is_sideways = tiles.scrolls_sideways();
        let turned = self.home_page.turned.take_if(|(id, _)| *id == module.id);
        let size = tiles.size(items.len());
        let bar = if is_sideways {
            ScrollBarVisibility::AlwaysHidden
        } else {
            ScrollBarVisibility::VisibleWhenNeeded
        };
        let place = UiBuilder::new().max_rect(area.expand(REACH));
        let ui = &mut ui.new_child(place);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if tiles.has_pages() {
            // Nothing is cut in half that would have to fade.
            ui.spacing_mut().scroll.fade.strength = 0.0;
        }
        let mut clicked = None;
        let output = ScrollArea::new([is_sideways, !is_sideways])
            .id_salt(("items", module.id))
            .auto_shrink(false)
            .scroll_bar_visibility(bar)
            .show_viewport(ui, |ui, seen| {
                if let Some((_, is_onward)) = turned {
                    let to = tiles.turned(seen.left(), area.width(), is_onward);
                    let distance = vec2(seen.left() - to, 0.0);
                    ui.scroll_with_delta_animation(distance, motion::scroll(ui.ctx()));
                }
                let (_, all) = ui.allocate_space(size + Vec2::splat(2.0 * REACH));
                let corner = all.min.to_vec2() + Vec2::splat(REACH);
                self.make_room(ui, module, |index| tiles.place(index).translate(corner));
                for (index, item) in items.iter().enumerate() {
                    let place = gliding(ui, (module.id, item.uri()), tiles.place(index));
                    let place = place.translate(corner);
                    if ui.is_rect_visible(place) {
                        let click = self.tile(ui, module, item, place, &tiles);
                        clicked = click.map(|click| (item, click)).or(clicked.take());
                    }
                }
            });
        if let Some((item, click)) = clicked {
            self.obey_tile(ui, module, item, click);
        }
        let hidden = size.x - area.width();
        let offset = output.state.clamped_offset().x;
        (is_sideways && hidden > 1.0).then_some(More {
            back: offset > 1.0,
            further: offset < hidden - 1.0,
        })
    }

    /// What is held goes to the slot it is over, whatever is still on its way
    /// there or from there.
    fn make_room(&mut self, ui: &Ui, module: &Module, slot: impl Fn(usize) -> Rect) {
        let Some((from, held)) = self.home_page.held_item.clone() else {
            return;
        };
        if from != module.id {
            return;
        }
        let is_over = |index: &usize| ui.rect_contains_pointer(slot(*index));
        let over = (0..module.items.len()).find(is_over);
        if let Some(other) = over.map(|index| module.items[index].uri())
            && other != held
        {
            self.change_home(|home| home.move_item(module.id, &held, other));
        }
    }

    fn tile(
        &mut self,
        ui: &mut Ui,
        module: &Module,
        item: &Item,
        place: Rect,
        tiles: &Tiles,
    ) -> Option<TileClick> {
        let id = Id::unique(("home", module.id, item.uri()));
        let response = ui.interact(place, id, Sense::click_and_drag());
        let is_pointed_at = response.contains_pointer();
        let around = if tiles.is_row {
            place.expand2(vec2(REACH, 0.0))
        } else {
            place.expand(REACH - 1.0)
        };
        paint_row(ui, around, false, is_pointed_at);
        let (picture, mut text) = tiles.picture_and_text(place);
        self.item_picture(ui, item, picture);
        let mut click = None;
        if let (Item::Song(song), true) = (item, tiles.is_row) {
            click = self.stars_and_length(ui, id, song, &mut text, is_pointed_at);
        }
        self.item_names(ui, item, text, tiles);
        let plays = if tiles.is_row {
            play_button::over_cover(ui, &response, picture, corners_of(item, picture))
        } else {
            play_button::in_corner(ui, &response, picture)
        };
        if response.clicked() {
            click = Some(match item {
                Item::Song(_) => TileClick::Play,
                Item::List(shortcut) => {
                    let list = shortcut.list.clone();
                    TileClick::Open(Opened::by_click(&response, list, plays))
                }
            });
        }
        if response.drag_started() {
            if !module.kind.fills_itself() {
                self.home_page.held_item = Some((module.id, item.uri().to_owned()));
            }
            if let Item::Song(song) = item {
                response.dnd_set_drag_payload(DraggedSong {
                    song: song.clone(),
                    queued: Vec::new(),
                    picked: Vec::new(),
                });
            }
        }
        let held = self.home_page.held_uri() == Some(item.uri());
        if held && response.contains_pointer() && ui.input(|input| input.pointer.any_released()) {
            landing::land(ui.ctx(), picture.center());
        }
        response.context_menu(|ui| {
            click = self.tile_menu(ui, module, item).or(click.take());
        });
        click
    }

    fn tile_menu(&self, ui: &mut Ui, module: &Module, item: &Item) -> Option<TileClick> {
        let mut click = None;
        match item {
            Item::Song(song) => {
                let playlists = self.collection.editable_playlists();
                let is_liked = self.liked.contains(&song.uri);
                let follows = self.up_next.follows;
                let chosen = song_menu(ui, song, &playlists, HOME, is_liked, follows);
                click = chosen.map(|click| TileClick::Song(song.clone(), click));
            }
            Item::List(_) => add_to_home::menu(ui, item.kind(), || vec![item.clone()]),
        }
        if !module.kind.fills_itself() {
            ui.separator();
            if ui.button("Remove from Home").clicked() {
                click = Some(TileClick::TakeOut);
            }
        }
        click
    }

    fn obey_tile(&mut self, ui: &Ui, module: &Module, item: &Item, click: TileClick) {
        match click {
            TileClick::Open(opened) => self.obey_click(ui.ctx(), opened, true),
            TileClick::Song(song, click) => self.obey_about(ui.ctx(), song, click),
            TileClick::TakeOut => self.change_home(|home| home.take_out(module.id, item.uri())),
            TileClick::Play => {
                let song = |item: &Item| match item {
                    Item::Song(song) => Some(song.clone()),
                    Item::List(_) => None,
                };
                let songs: Vec<Track> = self.items_of(module).iter().filter_map(song).collect();
                let index = songs.iter().position(|song| song.uri == item.uri());
                let list = format!("{HOME}:{}", module.id);
                self.play_songs(&list, songs, index.unwrap_or(0));
            }
        }
    }

    fn item_names(&self, ui: &mut Ui, item: &Item, area: Rect, tiles: &Tiles) {
        let playback = self.playback.as_ref();
        let is_playing = playback.is_some_and(|playback| match item {
            Item::Song(song) => playback.track.uri == song.uri,
            Item::List(shortcut) => playback.list.as_ref() == Some(&shortcut.list.uri),
        });
        let is_large = !tiles.is_row && area.height() > 2.0 * HEADING_HEIGHT;
        let below = RichText::new(item.below()).size(12.0).weak();
        if is_large {
            let middle = area.center().y;
            let name = RichText::new(item.name()).font(FontId::proportional(BIG_NAME_SIZE));
            let color = if is_playing {
                accent(ui)
            } else {
                ui.visuals().strong_text_color()
            };
            let height = vec2(area.width(), 28.0);
            let above_middle = if item.below().is_empty() { 14.0 } else { 26.0 };
            let top = Rect::from_min_size(pos2(area.left(), middle - above_middle), height);
            one_line(ui, top, name.color(color));
            one_line(ui, top.translate(vec2(0.0, 26.0)), below);
            return;
        }
        if item.below().is_empty() {
            let name = if tiles.is_text_beside {
                area
            } else {
                area.with_max_y(area.top() + LINE_HEIGHT)
            };
            title_line(ui, name, item.name(), is_playing);
            return;
        }
        let height = area.height().min(2.0 * LINE_HEIGHT);
        let area = Rect::from_center_size(area.center(), vec2(area.width(), height));
        let (top, bottom) = area.split_top_bottom_at_fraction(0.5);
        title_line(ui, top, item.name(), is_playing);
        one_line(ui, bottom, below);
    }

    /// At the right end of `text`, which gets that much shorter.
    fn stars_and_length(
        &self,
        ui: &Ui,
        id: Id,
        song: &Track,
        text: &mut Rect,
        is_pointed_at: bool,
    ) -> Option<TileClick> {
        let width = text.width();
        if width < ROOM_FOR_LENGTH {
            return None;
        }
        let (rest, length) = text.split_left_right_at_x(text.right() - LENGTH_WIDTH);
        *text = rest;
        let color = ui.visuals().weak_text_color();
        ui.painter().text(
            length.right_center(),
            Align2::RIGHT_CENTER,
            time(Duration::from_millis(song.duration_ms)),
            FontId::proportional(13.0),
            color,
        );
        if width < ROOM_FOR_STARS {
            return None;
        }
        let (rest, place) = text.split_left_right_at_x(text.right() - stars::WIDTH);
        *text = rest.with_max_x(rest.right() - GAP);
        let rating = self.ratings.get(&song.uri);
        let click = stars::show(ui, id.with("stars"), place, rating, is_pointed_at, false)?;
        Some(TileClick::Song(song.clone(), stars_of(click)))
    }

    pub(super) fn item_picture(&mut self, ui: &Ui, item: &Item, area: Rect) {
        if item.is_liked_songs() {
            icons::paint_heart_tile(ui, area, area.width() * HEART_SHARE);
            return;
        }
        let paint = if item.kind() == Kind::Artists {
            paint_portrait
        } else {
            paint_cover
        };
        let covers = item.covers();
        if let [_, _, _, _] = covers {
            for (id, area) in covers.iter().zip(quarters(area)) {
                self.sharp_cover(ui, Some(id), area, paint);
            }
        } else {
            self.sharp_cover(ui, covers.first().map(String::as_str), area, paint);
        }
    }

    fn sharp_cover(
        &mut self,
        ui: &Ui,
        id: Option<&str>,
        area: Rect,
        paint: fn(&Ui, Option<TextureId>, Rect),
    ) {
        let large = id.and_then(large_version);
        let large = large.filter(|_| area.width() > SMALL_COVER);
        self.large_cover(ui, id, large.as_deref(), area, paint);
    }
}

fn nothing_yet(ui: &mut Ui, module: &Module, tiles: &Tiles, area: Rect) {
    let tile = tiles.place(0).translate(area.min.to_vec2());
    let (picture, text) = tiles.picture_and_text(tile);
    let nothing = match module.kind {
        Kind::Recents => Some("Nothing played yet"),
        Kind::Rated => Some("No songs with these stars yet"),
        Kind::NewReleases => Some("Nothing new from the artists you follow"),
        _ => None,
    };
    if let Some(nothing) = nothing {
        let line = area.with_max_y(area.top() + HEADING_HEIGHT);
        one_line(ui, line, RichText::new(nothing).weak());
        return;
    }
    let id = Id::unique(("module", module.id));
    let response = ui.interact(tile, id.with("empty"), Sense::click());
    paint_row(ui, tile.expand(REACH - 1.0), false, response.hovered());
    paint_empty_slot(ui, picture);
    let text = if tiles.is_row {
        text
    } else {
        text.with_max_y(text.top() + LINE_HEIGHT)
    };
    let hint = format!("Add {}", module.kind.name().to_lowercase());
    one_line(ui, text, RichText::new(hint).weak());
    if pressed(ui, &response) {
        Popup::open_id(ui.ctx(), id.with("add"));
    }
}

fn held_is_none(app: &App) -> bool {
    app.home_page.held.is_none()
}

/// Where to draw it now, while it moves to `place` or gets its size.
fn gliding(ui: &Ui, id: impl Hash + Debug, place: Rect) -> Rect {
    let id = Id::unique(("on the grid", id));
    let glide = |name: &str, to: f32| to + motion::glide(ui.ctx(), id.with(name), to);
    Rect::from_min_size(
        pos2(glide("left", place.left()), glide("top", place.top())),
        vec2(
            glide("width", place.width()),
            glide("height", place.height()),
        ),
    )
}

/// As round as `item_picture` draws them.
fn corners_of(item: &Item, picture: Rect) -> CornerRadius {
    if item.is_liked_songs() {
        icons::TILE_CORNERS
    } else if item.kind() == Kind::Artists {
        round(picture)
    } else {
        CornerRadius::ZERO
    }
}
