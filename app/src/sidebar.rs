//! The left side of the window: a tab for playlists, with the liked songs and
//! the folders, one for albums, one for artists and one for podcasts. Folded, it
//! shows only their pictures.

use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Direction, DragAndDrop, FontId, Frame, Id, Key,
    Layout, Popup, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, TextEdit, TextureId,
    Ui, UiBuilder, Vec2, WidgetInfo, lerp, pos2, vec2,
};

use crate::{
    add_to_home,
    collection::{
        Click, Collection, Dragged, DraggedFolder, DraggedSong, Opened, Tab, accept_among,
        accept_folder, dropped_songs,
    },
    folders::Folder,
    home::{HOME, Item, Kind},
    icons::{self, Icon},
    landing,
    liking::{self, Goal, Joy},
    model::{LIKED_SONGS, List, Playlist},
    motion, play_button,
    widgets::{
        accent, one_line, paint_cover, paint_covers, paint_focus, paint_picked, paint_portrait,
        paint_row, pressed, round, title_line, two_lines,
    },
    worker::Request,
};

const ROW_HEIGHT: f32 = 38.0;
const COVER_SIZE: f32 = 30.0;
const COUNT_SIZE: f32 = 12.0;
const HEART_SIZE: f32 = 14.0;
const HOME_SIZE: f32 = 15.0;
const HOME_GROWTH: f32 = 6.0;
const PLUS_SIZE: f32 = 12.0;
/// How wide the button for a new playlist or folder is.
const NEW_BUTTON: f32 = 34.0;
/// As wide as the panel is, inside, when folded.
const FOLDED_ROW: f32 = 46.0;
const ABOVE_TABS: f32 = 4.0;
const TAB_HEIGHT: f32 = 32.0;
const TAB_ICON: f32 = 17.0;
const FILTER_HEIGHT: f32 = 30.0;
const FILTER_ICON: f32 = 12.0;
const TAB_LINE: f32 = 2.0;
/// In front of the tabs, for the button that folds the panel.
const BUTTON_WIDTH: f32 = 36.0;
/// From the bottom of a tab, clear of its name.
const TAB_HEART: f32 = 2.0;
/// Between its icon and its name.
const TAB_GAP: f32 = 8.0;
/// A sidebar that is not as wide has no room for the name of the tab.
const LEAST_WITH_NAME: f32 = 250.0;
/// How many times as wide as the others the tab with the name is.
const NAMED_TAB: f32 = 2.9;
const ARROW_WIDTH: f32 = 22.0;
/// Puts what is in a folder under the folder's icon.
const FOLDER_INDENT: f32 = 22.0;
const UNFOLDING_REFRESH: Duration = Duration::from_millis(50);
const LONGEST_NAME: usize = 100;
/// How near the edge a drag scrolls, and how fast.
const SCROLL_EDGE: f32 = 40.0;
const SCROLL_SPEED: f32 = 300.0;

/// What the rows show from the rest of the window, and what they tell it.
struct Around<'a> {
    current: &'a str,
    /// The list that is played from, whose name has the accent as on Home.
    playing: Option<&'a str>,
    /// From 0 when folded to 1 when open.
    openness: f32,
    cover: &'a mut dyn FnMut(&str) -> Option<TextureId>,
    request: &'a mut dyn FnMut(Request),
    click: Option<Click>,
}

/// `current` is what the rest of the window shows, and `playing` the list that
/// is played from. `openness` goes from 0 when
/// folded to 1. `request` takes changes to playlists.
pub fn show(
    ui: &mut Ui,
    collection: &mut Collection,
    current: &str,
    playing: Option<&str>,
    openness: f32,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
    request: &mut dyn FnMut(Request),
) -> Result<Option<Opened>> {
    let mut around = Around {
        current,
        playing,
        openness,
        cover,
        request,
        click: None,
    };
    ui.add_space(ABOVE_TABS);
    tabs(ui, collection, &mut around);
    ui.add_space(4.0);
    filter_field(ui, &mut collection.filter, openness);
    match collection.tab() {
        Tab::Playlists if !collection.filter.trim().is_empty() => {
            filtered_playlists(ui, collection, &mut around);
        }
        Tab::Playlists => {
            home(ui, &mut around);
            if let Some(opened) = liked_songs(ui, collection, &mut around) {
                around.click = Some(Click::Open(opened));
            }
            name_new_playlist(ui, collection, &mut around);
            if folders_and_playlists(ui, collection, &mut around) {
                collection.finish_naming()?;
            }
        }
        Tab::Albums => rows(
            ui,
            "albums",
            collection,
            collection.albums(),
            &mut around,
            |album| Row {
                uri: &album.uri,
                name: &album.name,
                below: &album.artists,
                cover: album.cover.as_deref(),
                item: Item::from(album),
            },
        ),
        Tab::Artists => rows(
            ui,
            "artists",
            collection,
            collection.artists(),
            &mut around,
            |artist| Row {
                uri: &artist.uri,
                name: &artist.name,
                below: "",
                cover: artist.cover.as_deref(),
                item: Item::from(artist),
            },
        ),
        Tab::Podcasts => rows(
            ui,
            "podcasts",
            collection,
            collection.shows(),
            &mut around,
            |show| Row {
                uri: &show.uri,
                name: &show.name,
                below: &show.publisher,
                cover: show.cover.as_deref(),
                item: Item::from(show),
            },
        ),
    }
    match around.click {
        Some(click) => collection.obey(click),
        None => Ok(None),
    }
}

/// The middle of the button that folds the panel, in line with the pictures.
pub fn place_of_button(panel: Rect, openness: f32) -> Pos2 {
    let from_left = lerp(FOLDED_ROW / 2.0..=16.0, openness);
    panel.min + vec2(from_left, ABOVE_TABS + TAB_HEIGHT / 2.0)
}

/// Fades what is beside the pictures while the panel folds.
fn beside<Answer>(
    ui: &mut Ui,
    openness: f32,
    add: impl FnOnce(&mut Ui) -> Answer,
) -> Option<Answer> {
    if openness <= 0.0 {
        return None;
    }
    let mut ui = ui.new_child(UiBuilder::new());
    ui.multiply_opacity(openness);
    Some(add(&mut ui))
}

/// Drawn `offset` below where it belongs.
fn row(ui: &mut Ui, uri: &str, name: &str, offset: f32, around: &Around<'_>) -> (Rect, Response) {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (_, area) = ui.allocate_space(size);
    let area = area.translate(vec2(0.0, offset));
    // Named after the item, so a drag or menu stays with it when rows move.
    let response = ui.interact(area, Id::unique(("sidebar", uri)), Sense::click_and_drag());
    paint_row(ui, area, around.current == uri, response.hovered());
    landing::paint_light(ui, area, uri);
    paint_focus(ui, &response);
    let response = if around.openness < 1.0 {
        response.on_hover_text(name)
    } else {
        response
    };
    (area, response)
}

fn home(ui: &mut Ui, around: &mut Around<'_>) {
    let name = "Home";
    let (area, response) = row(ui, HOME, name, 0.0, around);
    let (picture, text) = picture_and_text(area.shrink2(vec2(8.0, 3.0)));
    let color = accent(ui);
    let tile = color.gamma_multiply(0.2);
    ui.painter().rect_filled(picture, 3, tile);
    // Something was added to it.
    let growth = HOME_GROWTH * motion::beat(ui.ctx(), Id::unique(HOME));
    icons::paint(ui.painter(), Icon::Home, picture, HOME_SIZE + growth, color);
    beside(ui, around.openness, |ui| {
        one_line(ui, text, RichText::new(name).size(14.0));
    });
    if response.clicked() {
        around.click = Some(Click::Open(Opened::Home));
    }
    let click = &mut around.click;
    response.context_menu(|ui| new_menu(ui, click));
    beside(ui, around.openness, |ui| {
        let place = area.with_min_x(area.right() - NEW_BUTTON);
        let layout = Layout::centered_and_justified(Direction::LeftToRight);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(place).layout(layout));
        let hint = "New playlist or folder";
        let plus = icons::toggle_response(&mut ui, Icon::Plus, PLUS_SIZE, hint, false);
        Popup::menu(&plus).show(|ui| new_menu(ui, click));
    });
}

fn new_menu(ui: &mut Ui, click: &mut Option<Click>) {
    if ui.button("New playlist").clicked() {
        *click = Some(Click::CreatePlaylist);
    }
    if ui.button("New folder").clicked() {
        *click = Some(Click::CreateFolder {
            holding: Vec::new(),
        });
    }
}

fn liked_songs(ui: &mut Ui, collection: &Collection, around: &mut Around<'_>) -> Option<Opened> {
    let name = "Liked Songs";
    let (area, response) = row(ui, LIKED_SONGS, name, 0.0, around);
    if let Some(songs) = dropped_songs(ui, &response) {
        landing::land_in(ui.ctx(), area);
        (around.request)(Request::Like { songs, liked: true });
    }
    let (picture, text) = picture_and_text(area.shrink2(vec2(8.0, 3.0)));
    let joy = liking::show(ui, Goal::LikedSongs, area, picture.center());
    let offset = joy.offset + collection.shake(ui, LIKED_SONGS);
    let (picture, text) = (picture.translate(offset), text.translate(offset));
    icons::paint_heart_tile(ui, picture, HEART_SIZE + joy.growth);
    beside(ui, around.openness, |ui| {
        one_line(ui, text, name_of(ui, name, LIKED_SONGS, around));
    });
    let plays = is_play_button(ui, &response, picture, icons::TILE_CORNERS, around);
    let list = List::liked_songs();
    add_to_home_menu(&response, &Item::liked_songs());
    response
        .clicked()
        .then(|| Opened::by_click(&response, list, plays))
}

/// Not when folded, as there is nothing else to click on.
fn is_play_button(
    ui: &Ui,
    row: &Response,
    picture: Rect,
    corners: CornerRadius,
    around: &Around<'_>,
) -> bool {
    around.openness >= 1.0 && play_button::over_cover(ui, row, picture, corners)
}

/// At the right end of a row.
fn paint_count(ui: &Ui, row: Rect, count: usize) {
    ui.painter().text(
        row.right_center() - vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        count,
        FontId::proportional(COUNT_SIZE),
        ui.visuals().weak_text_color(),
    );
}

/// True once the user is done typing the name of a folder.
fn folders_and_playlists(
    ui: &mut Ui,
    collection: &mut Collection,
    around: &mut Around<'_>,
) -> bool {
    let mut naming = collection.naming.take();
    let mut named = false;
    let mut held_over = None;
    ScrollArea::vertical()
        .id_salt("playlists")
        .auto_shrink(false)
        .show(ui, |ui| {
            if is_anything_dragged(ui) {
                scroll_towards_pointer(ui);
            }
            let all: Vec<&Folder> = collection.folders().collect();
            for (index, folder) in all.iter().enumerate() {
                match naming.as_mut().filter(|naming| naming.folder == folder.uri) {
                    Some(naming) => {
                        let done = name_field(ui, &mut naming.text, &mut naming.focused, "");
                        if done == Some(Done::Cancelled) {
                            naming.text.clear();
                        }
                        named = done.is_some();
                    }
                    None => {
                        let top = ui.cursor().min;
                        let offset = glide_to(ui, "folders", &folder.uri, index);
                        if folder_row(ui, collection, folder, offset, around) {
                            held_over = Some(folder.uri.clone());
                        }
                        playlists_in_folder(ui, collection, folder, offset, around);
                        let bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
                        let size = vec2(ui.available_width(), bottom - top.y);
                        let area = Rect::from_min_size(top, size);
                        let next = all.get(index + 1).copied();
                        accept_folder(ui, area, folder, next, &mut around.click);
                    }
                }
            }
            loose_playlists(ui, collection, around);
        });
    collection.naming = naming;
    let is_dragging = is_song_dragged(ui);
    if is_dragging || collection.unfolding.is_any_open() {
        ui.ctx().request_repaint_after(UNFOLDING_REFRESH);
    }
    let unfolding = &mut collection.unfolding;
    unfolding.update(is_dragging, held_over.as_deref(), Instant::now());
    named
}

/// Those in no folder. What is dropped among them leaves its folder.
fn loose_playlists(ui: &mut Ui, collection: &Collection, around: &mut Around<'_>) {
    let shown = collection.loose();
    let step = ROW_HEIGHT + ui.spacing().item_spacing.y;
    // Without any, there is still a place to drop one.
    let height = step * shown.len().max(1) as f32;
    let top = ui.cursor().min;
    let visible = ui.clip_rect();
    let bottom = visible.bottom().max(top.y + height);
    let area = Rect::from_min_max(top, pos2(ui.max_rect().right(), bottom));
    let id = Id::unique("out of folders");
    let drop_area = ui.interact(area.intersect(visible), id, Sense::CLICK);
    drop_area.context_menu(|ui| new_menu(ui, &mut around.click));
    collection.accept_drop(ui, &drop_area, None, &mut around.click);
    if shown.is_empty() {
        ui.add_space(ROW_HEIGHT);
    }
    for (index, playlist) in shown.iter().enumerate() {
        let size = vec2(ui.available_width(), ROW_HEIGHT);
        if !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size)) {
            ui.allocate_space(size);
            continue;
        }
        let place = Place {
            indent: 0.0,
            offset: glide_to(ui, "loose", &playlist.uri, index),
        };
        playlist_row(ui, collection, playlist, &shown, place, around);
    }
}

/// How far to draw a row from place `index` in `list`, while it moves there.
fn glide_to(ui: &Ui, list: &str, uri: &str, index: usize) -> f32 {
    let step = ROW_HEIGHT + ui.spacing().item_spacing.y;
    let id = Id::unique(("place", list, uri));
    motion::glide(ui.ctx(), id, index as f32 * step)
}

/// Slides open and shut below the row of the folder.
fn playlists_in_folder(
    ui: &mut Ui,
    collection: &Collection,
    folder: &Folder,
    offset: f32,
    around: &mut Around<'_>,
) {
    let step = ROW_HEIGHT + ui.spacing().item_spacing.y;
    let full_height = collection.count_in(folder) as f32 * step;
    let is_open = collection.is_open(folder);
    let place = if is_open { full_height } else { 0.0 };
    let id = Id::unique(("height", &folder.uri));
    let height = place + motion::glide(ui.ctx(), id, place);
    let top = ui.cursor().min;
    let area = Rect::from_min_size(top, vec2(ui.available_width(), height));
    if height <= 0.0 {
        // Not for one that opens under a drag: it would move away from the
        // pointer.
        if folder.open {
            scroll_into_view(ui, top.y - step, top.y + full_height);
        }
        return;
    }
    let shown = collection.playlists_in(folder);
    ui.add_space(height);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area.with_max_y(top.y + full_height)));
    ui.set_clip_rect(ui.clip_rect().intersect(area));
    for (index, playlist) in shown.iter().enumerate() {
        let place = Place {
            indent: FOLDER_INDENT * around.openness,
            offset: offset + glide_to(&ui, &folder.uri, &playlist.uri, index),
        };
        let area = playlist_row(&mut ui, collection, playlist, &shown, place, around);
        accept_among(&ui, area, folder, &shown, index, &mut around.click);
    }
}

/// Scrolls down as little as needed, and never past `top`.
fn scroll_into_view(ui: &Ui, top: f32, bottom: f32) {
    let view = ui.clip_rect();
    let distance = (bottom - view.bottom()).min(top - view.top());
    if distance > 0.0 {
        ui.scroll_with_delta_animation(vec2(0.0, -distance), motion::scroll(ui.ctx()));
    }
}

/// Where a row is drawn, compared to where it belongs.
struct Place {
    indent: f32,
    offset: f32,
}

/// `shown` is everything around it, in order.
fn playlist_row(
    ui: &mut Ui,
    collection: &Collection,
    playlist: &Playlist,
    shown: &[&Playlist],
    place: Place,
    around: &mut Around<'_>,
) -> Rect {
    let uri = playlist.uri.as_str();
    let (area, response) = row(ui, uri, &playlist.name, place.offset, around);
    let landing_area = area.with_min_x(area.left() + place.indent);
    accept_song(ui, &response, landing_area, playlist, around.request);
    if collection.is_among_picked(uri) {
        paint_picked(ui, area);
    }
    let mut plays = false;
    if ui.is_rect_visible(area) {
        let mut inside = area.shrink2(vec2(8.0, 3.0));
        inside.min.x += place.indent;
        let inside = inside.translate(collection.shake(ui, uri));
        let (picture, text) = picture_and_text(inside);
        paint_covers(ui, &playlist.covers, picture, around.cover);
        beside(ui, around.openness, |ui| {
            one_line(ui, text, name_of(ui, &playlist.name, uri, around));
        });
        plays = is_play_button(ui, &response, picture, CornerRadius::ZERO, around);
    }
    collection.interact(ui, (&response, plays), playlist, shown, &mut around.click);
    area
}

/// Of a row.
fn picture_and_text(inside: Rect) -> (Rect, Rect) {
    let corner = pos2(inside.left(), inside.center().y - COVER_SIZE / 2.0);
    let picture = Rect::from_min_size(corner, Vec2::splat(COVER_SIZE));
    (picture, inside.with_min_x(picture.right() + 8.0))
}

fn accept_song(
    ui: &Ui,
    response: &Response,
    landing_area: Rect,
    playlist: &Playlist,
    request: &mut dyn FnMut(Request),
) {
    if !playlist.editable {
        return;
    }
    if let Some(songs) = dropped_songs(ui, response) {
        landing::land_in(ui.ctx(), landing_area);
        request(Request::AddSongs {
            playlist: playlist.uri.clone(),
            songs: songs.into_iter().map(|song| song.uri).collect(),
        });
    }
}

/// Opens and closes a folder. It lies on top of the folder's row.
fn arrow(ui: &Ui, is_open: bool, folder: &Folder, row: Rect) -> bool {
    let (area, _) = row.split_left_right_at_x(row.left() + ARROW_WIDTH);
    let id = Id::unique(("arrow", &folder.uri));
    let response = ui.interact(area, id, Sense::click());
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let openness = ui.ctx().animate_bool_responsive(id, is_open);
    icons::paint(ui.painter(), Icon::Arrow(openness), area, 10.0, color);
    let is_pressed = pressed(ui, &response);
    response.on_hover_text(if is_open { "Close" } else { "Open" });
    is_pressed
}

/// True while a song is held over it.
fn folder_row(
    ui: &mut Ui,
    collection: &Collection,
    folder: &Folder,
    offset: f32,
    around: &mut Around<'_>,
) -> bool {
    let openness = around.openness;
    let (area, response) = row(ui, &folder.uri, &folder.name, offset, around);
    let is_arrow_pressed = beside(ui, openness, |ui| {
        arrow(ui, collection.is_open(folder), folder, area)
    });
    let area = area.translate(collection.shake(ui, &folder.uri));
    let (_, area) = area.split_left_right_at_x(area.left() + ARROW_WIDTH * openness);
    let picture_width = lerp(FOLDED_ROW..=28.0, openness);
    let (picture, text) = area.split_left_right_at_x(area.left() + picture_width);
    icons::paint(ui.painter(), Icon::Folder, picture, 15.0, accent(ui));
    beside(ui, openness, |ui| {
        let text = text.with_max_x(text.right() - 36.0);
        one_line(ui, text, RichText::new(&folder.name).size(14.0).strong());
        paint_count(ui, area, collection.count_in(folder));
    });

    let click = &mut around.click;
    collection.accept_drop(ui, &response, Some(&folder.uri), click);
    if is_arrow_pressed == Some(true) {
        *click = Some(Click::OpenOrClose(folder.uri.clone()));
    } else if response.clicked() {
        // On release: a drag must not turn the page.
        *click = Some(Click::Open(Opened::Folder(folder.uri.clone())));
    }
    if response.drag_started() {
        response.dnd_set_drag_payload(DraggedFolder {
            uri: folder.uri.clone(),
            name: folder.name.clone(),
        });
    }
    response.context_menu(|ui| {
        if ui.button("Rename").clicked() {
            *click = Some(Click::Rename(folder.uri.clone()));
        }
        if ui.button("Ungroup").clicked() {
            *click = Some(Click::Remove(folder.uri.clone()));
        }
    });
    response.dnd_hover_payload::<DraggedSong>().is_some()
}

/// Creates a playlist on Enter only: clicking elsewhere should not change
/// anything in Spotify.
fn name_new_playlist(ui: &mut Ui, collection: &mut Collection, around: &mut Around<'_>) {
    let Some(mut playlist) = collection.new_playlist.take() else {
        return;
    };
    let hint = "Name";
    let done = name_field(ui, &mut playlist.name, &mut playlist.focused, hint);
    match done {
        None => collection.new_playlist = Some(playlist),
        Some(Done::Entered) if !playlist.name.trim().is_empty() => {
            (around.request)(Request::CreatePlaylist {
                name: playlist.name.trim().to_owned(),
                songs: playlist.songs,
            });
        }
        Some(_) => {}
    }
}

#[derive(PartialEq)]
enum Done {
    Entered,
    Cancelled,
    ClickedElsewhere,
}

/// `None` while the user is typing.
fn name_field(ui: &mut Ui, name: &mut String, focused: &mut bool, hint: &str) -> Option<Done> {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let place = UiBuilder::new().max_rect(area.shrink2(vec2(8.0, 6.0)));
    let field = ui.new_child(place).add(
        TextEdit::singleline(name)
            .id(Id::unique("name"))
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .char_limit(LONGEST_NAME),
    );
    if !*focused {
        *focused = true;
        field.request_focus();
        field.scroll_to_me(None);
        select_all(ui, &field, name);
        return None;
    }
    if !field.lost_focus() {
        return None;
    }
    let (enter, escape) = ui.input(|input| {
        (
            input.key_pressed(Key::Enter),
            input.key_pressed(Key::Escape),
        )
    });
    Some(match (enter, escape) {
        (true, _) => Done::Entered,
        (_, true) => Done::Cancelled,
        _ => Done::ClickedElsewhere,
    })
}

pub fn select_all(ui: &Ui, field: &Response, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
    let everything = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(everything));
    state.store(ui.ctx(), field.id);
}

/// Goes away with the names when the panel folds.
fn filter_field(ui: &mut Ui, filter: &mut String, openness: f32) {
    if openness <= 0.0 {
        filter.clear();
        return;
    }
    let size = vec2(ui.available_width(), FILTER_HEIGHT * openness);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut inside = ui.new_child(UiBuilder::new().max_rect(area));
    inside.multiply_opacity(openness);
    inside.shrink_clip_rect(area);
    let (icon, text) = picture_and_text(area.shrink2(vec2(8.0, 0.0)));
    let (text, clear) = text.split_left_right_at_x(text.right() - FILTER_HEIGHT);
    let weak = ui.visuals().weak_text_color();
    icons::paint(inside.painter(), Icon::Search, icon, FILTER_ICON, weak);
    let place = UiBuilder::new()
        .max_rect(text)
        .layout(Layout::left_to_right(Align::Center));
    let field = inside.new_child(place).add(
        TextEdit::singleline(filter)
            .id(Id::unique("filter"))
            .hint_text("Filter")
            .char_limit(LONGEST_NAME)
            .frame(Frame::NONE)
            .background_color(Color32::TRANSPARENT)
            .desired_width(text.width()),
    );
    let is_escaped = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape));
    let is_cleared = !filter.is_empty() && {
        let mut place = inside.new_child(UiBuilder::new().max_rect(clear));
        icons::button(&mut place, Icon::Remove, FILTER_ICON, "Clear")
    };
    if is_escaped || is_cleared {
        filter.clear();
    }
}

/// Also those in folders.
fn filtered_playlists(ui: &mut Ui, collection: &Collection, around: &mut Around<'_>) {
    let shown = collection.filtered(collection.playlists(), |playlist| [&playlist.name, ""]);
    ScrollArea::vertical()
        .id_salt("filtered playlists")
        .auto_shrink(false)
        .show_rows(ui, ROW_HEIGHT, shown.len(), |ui, rows| {
            for index in rows {
                let place = Place {
                    indent: 0.0,
                    offset: glide_to(ui, "filtered", &shown[index].uri, index),
                };
                playlist_row(ui, collection, shown[index], &shown, place, around);
            }
        });
}

/// Icons beside each other, or below each other when folded. The shown one has
/// its name with it.
fn tabs(ui: &mut Ui, collection: &Collection, around: &mut Around<'_>) {
    let openness = around.openness;
    let height = TAB_HEIGHT * lerp(5.0..=1.0, openness);
    let size = vec2(ui.available_width(), height);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let shown = collection.tab();
    let tabs = [
        (
            Tab::Playlists,
            Icon::Playlists,
            "Playlists",
            Goal::LikedSongs,
        ),
        (Tab::Albums, Icon::Albums, "Albums", Goal::Albums),
        (Tab::Artists, Icon::Artists, "Artists", Goal::Artists),
        (Tab::Podcasts, Icon::Podcasts, "Podcasts", Goal::Podcasts),
    ];
    // A folded one is on its way to its full width.
    let has_room = area.width() >= LEAST_WITH_NAME * openness;
    let named = tabs.map(|(tab, _, name, _)| {
        let id = Id::unique(("tab is shown", name));
        let is_named = tab == shown && has_room;
        ui.ctx().animate_bool_responsive(id, is_named)
    });
    let places = tab_places(area, named, openness);
    paint_tab_line(ui, places, named, openness);
    for (((tab, icon, name, goal), place), named) in tabs.into_iter().zip(places).zip(named) {
        let is_shown = shown == tab;
        let below_name = place.center_bottom() + vec2(0.0, TAB_HEART);
        // The liked songs have a row of their own, when that is in sight.
        let joy = if is_shown && goal == Goal::LikedSongs {
            Joy::default()
        } else {
            liking::show(ui, goal, place, below_name)
        };
        joy.paint_heart(ui, below_name);
        let place = place.translate(joy.offset);
        let response = tab_at(ui, place, icon, name, is_shown, named * openness);
        // Neither can be dropped on what is in the other tabs.
        let is_drop_coming = response.dnd_hover_payload::<DraggedSong>().is_some()
            || response.dnd_hover_payload::<Dragged>().is_some();
        let is_wanted = tab == Tab::Playlists && !is_shown && is_drop_coming;
        if pressed(ui, &response) || is_wanted {
            around.click = Some(Click::Show(tab));
        }
    }
}

/// `named` is how much of its name each has, from 0 to 1.
fn tab_places(area: Rect, named: [f32; 4], openness: f32) -> [Rect; 4] {
    let shares = named.map(|named| lerp(1.0..=NAMED_TAB, named));
    let beside_button = area.width() - BUTTON_WIDTH;
    let share = beside_button / shares.iter().sum::<f32>();
    let mut left = area.left() + BUTTON_WIDTH;
    let mut top = area.top();
    shares.map(|tab| {
        let open = vec2(tab * share, TAB_HEIGHT);
        let open = Rect::from_min_size(pos2(left, area.top()), open);
        left = open.right();
        top += TAB_HEIGHT;
        let folded = vec2(area.width(), TAB_HEIGHT);
        let folded = Rect::from_min_size(pos2(area.left(), top), folded);
        folded.lerp_towards(&open, openness)
    })
}

/// `named` is how much of the name is beside the icon, from 0 to 1.
fn tab_at(ui: &Ui, area: Rect, icon: Icon, name: &str, is_shown: bool, named: f32) -> Response {
    let response = ui.interact(area, Id::unique(("tab", name)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_shown, name));
    let strong = ui.visuals().strong_text_color();
    let color = if is_shown {
        accent(ui)
    } else if response.hovered() {
        strong
    } else {
        ui.visuals().weak_text_color()
    };
    let font = FontId::proportional(14.0);
    let text = ui.painter().layout_no_wrap(name.to_owned(), font, strong);
    let width = TAB_ICON + named * (TAB_GAP + text.size().x);
    let place = Align2::CENTER_CENTER.align_size_within_rect(vec2(width, TAB_ICON), area);
    let picture = Rect::from_min_size(place.min, Vec2::splat(TAB_ICON));
    icons::paint(ui.painter(), icon, picture, TAB_ICON, color);
    if named > 0.0 {
        let corner = pos2(
            picture.right() + TAB_GAP,
            area.center().y - text.size().y / 2.0,
        );
        let painter = ui.painter_at(area);
        painter.galley(corner, text, strong.gamma_multiply(named));
    }
    if named < 1.0 {
        return response.on_hover_text(name);
    }
    response
}

/// Below the tab that is shown, or at the left of its icon.
fn paint_tab_line(ui: &Ui, tabs: [Rect; 4], named: [f32; 4], openness: f32) {
    let all: f32 = named.iter().sum();
    let middle = |edge: fn(&Rect) -> f32| -> f32 {
        let parts = tabs.iter().zip(named).map(|(tab, named)| edge(tab) * named);
        parts.sum::<f32>() / all
    };
    let tab = Rect::from_min_max(
        pos2(middle(Rect::left), middle(Rect::top)),
        pos2(middle(Rect::right), middle(Rect::bottom)),
    );
    let below = tab.with_min_y(tab.bottom() - TAB_LINE);
    let beside = tab.shrink2(vec2(0.0, 6.0));
    let beside = beside.with_max_x(tab.left() + TAB_LINE);
    let line = beside.lerp_towards(&below, openness);
    ui.painter().rect_filled(line, 1, accent(ui));
}

/// An album, an artist or a podcast.
struct Row<'a> {
    uri: &'a str,
    name: &'a str,
    below: &'a str,
    cover: Option<&'a str>,
    item: Item,
}

fn rows<Item>(
    ui: &mut Ui,
    kind: &str,
    collection: &Collection,
    all: &[Item],
    around: &mut Around<'_>,
    row: impl Fn(&Item) -> Row<'_>,
) {
    let shown = collection.filtered(all, |item| {
        let row = row(item);
        [row.name, row.below]
    });
    ScrollArea::vertical()
        .id_salt(kind)
        .auto_shrink(false)
        .show_rows(ui, ROW_HEIGHT, shown.len(), |ui, rows| {
            for index in rows {
                let row = row(shown[index]);
                let offset = glide_to(ui, kind, row.uri, index);
                cover_row(ui, &row, offset, around);
            }
        });
}

fn cover_row(ui: &mut Ui, shown: &Row<'_>, offset: f32, around: &mut Around<'_>) {
    let (area, response) = row(ui, shown.uri, shown.name, offset, around);
    let (picture, text) = picture_and_text(area.shrink2(vec2(8.0, 3.0)));
    add_to_home_menu(&response, &shown.item);
    let cover = shown.cover.and_then(&mut *around.cover);
    let corners = if shown.item.kind() == Kind::Artists {
        paint_portrait(ui, cover, picture);
        round(picture)
    } else {
        paint_cover(ui, cover, picture);
        CornerRadius::ZERO
    };
    beside(ui, around.openness, |ui| {
        let is_playing = around.playing == Some(shown.uri);
        if shown.below.is_empty() {
            title_line(ui, text, shown.name, is_playing);
        } else {
            two_lines(ui, text, shown.name, shown.below, is_playing);
        }
    });
    let plays = is_play_button(ui, &response, picture, corners, around);
    if response.clicked() {
        let list = List {
            uri: shown.uri.to_owned(),
            name: shown.name.to_owned(),
        };
        around.click = Some(Click::Open(Opened::by_click(&response, list, plays)));
    }
}

/// In the accent while it is played from.
fn name_of(ui: &Ui, name: &str, uri: &str, around: &Around<'_>) -> RichText {
    let name = RichText::new(name).size(14.0);
    if around.playing == Some(uri) {
        name.color(accent(ui))
    } else {
        name
    }
}

fn add_to_home_menu(row: &Response, item: &Item) {
    row.context_menu(|ui| add_to_home::menu(ui, item.kind(), || vec![item.clone()]));
}

pub fn is_song_dragged(ui: &Ui) -> bool {
    DragAndDrop::has_payload_of_type::<DraggedSong>(ui.ctx())
}

fn is_anything_dragged(ui: &Ui) -> bool {
    is_song_dragged(ui)
        || DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx())
        || DragAndDrop::has_payload_of_type::<DraggedFolder>(ui.ctx())
}

/// Brings what is beyond the edge within reach, as the wheel does nothing
/// during a drag.
pub fn scroll_towards_pointer(ui: &Ui) {
    let area = ui.clip_rect();
    let Some(pointer) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    if !area.contains(pointer) {
        return;
    }
    let distance = SCROLL_SPEED * ui.input(|input| input.stable_dt);
    let up = if pointer.y < area.top() + SCROLL_EDGE {
        distance
    } else if pointer.y > area.bottom() - SCROLL_EDGE {
        -distance
    } else {
        return;
    };
    let at_once = egui::style::ScrollAnimation::none();
    ui.scroll_with_delta_animation(vec2(0.0, up), at_once);
    ui.ctx().request_repaint();
}
