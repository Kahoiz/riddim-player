//! The left side of the window: a tab for playlists, with the liked songs and
//! the folders, one for albums and one for podcasts.

use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{
    self, Align2, CornerRadius, DragAndDrop, FontId, Id, Key, Popup, Rect, Response, RichText,
    Role, ScrollArea, Sense, TextEdit, TextureId, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use crate::{
    collection::{
        Click, Collection, Dragged, DraggedFolder, DraggedSong, Opened, Tab, accept_among,
        accept_folder, dropped_song,
    },
    folders::Folder,
    icons::{self, Icon},
    liking::{self, Joy},
    model::{LIKED_SONGS, List, Playlist},
    motion, play_button,
    widgets::{
        self, accent, one_line, paint_cover, paint_covers, paint_focus, paint_picked, paint_row,
        pressed, two_lines,
    },
    worker::Request,
};

const ROW_HEIGHT: f32 = 38.0;
const COVER_SIZE: f32 = 30.0;
const COUNT_SIZE: f32 = 12.0;
const HEART_SIZE: f32 = 14.0;
/// From the top of a tab.
const TAB_HEART: f32 = 3.0;
/// The tabs are about as wide as their names: of all, and of the rest.
const PLAYLISTS_TAB: f32 = 0.38;
const ALBUMS_TAB: f32 = 0.45;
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
    cover: &'a mut dyn FnMut(&str) -> Option<TextureId>,
    request: &'a mut dyn FnMut(Request),
    click: Option<Click>,
}

/// `current` is what the rest of the window shows. `request` takes changes to
/// playlists.
pub fn show(
    ui: &mut Ui,
    collection: &mut Collection,
    current: &str,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
    request: &mut dyn FnMut(Request),
) -> Result<Option<Opened>> {
    let mut around = Around {
        current,
        cover,
        request,
        click: None,
    };
    ui.add_space(4.0);
    tabs(ui, collection, &mut around.click);
    ui.add_space(4.0);
    match collection.tab() {
        Tab::Playlists => {
            if let Some(opened) = liked_songs(ui, collection, &mut around) {
                around.click = Some(Click::Open(opened));
            }
            if folders_and_playlists(ui, collection, &mut around) {
                collection.finish_naming()?;
            }
            new_playlist_or_folder(ui, collection, &mut around);
        }
        Tab::Albums => rows(ui, "albums", collection.albums(), &mut around, |album| {
            Row {
                uri: &album.uri,
                name: &album.name,
                below: &album.artists,
                cover: album.cover.as_deref(),
            }
        }),
        Tab::Podcasts => rows(ui, "podcasts", collection.shows(), &mut around, |show| {
            Row {
                uri: &show.uri,
                name: &show.name,
                below: &show.publisher,
                cover: show.cover.as_deref(),
            }
        }),
    }
    match around.click {
        Some(click) => collection.obey(click),
        None => Ok(None),
    }
}

/// Drawn `offset` below where it belongs.
fn row(ui: &mut Ui, uri: &str, selected: bool, offset: f32) -> (Rect, Response) {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (_, area) = ui.allocate_space(size);
    let area = area.translate(vec2(0.0, offset));
    // Named after the item, so a drag or menu stays with it when rows move.
    let response = ui.interact(area, Id::unique(("sidebar", uri)), Sense::click_and_drag());
    paint_row(ui, area, selected, response.hovered());
    paint_focus(ui, &response);
    (area, response)
}

fn liked_songs(ui: &mut Ui, collection: &Collection, around: &mut Around<'_>) -> Option<Opened> {
    let (area, response) = row(ui, LIKED_SONGS, around.current == LIKED_SONGS, 0.0);
    if let Some(song) = dropped_song(ui, &response) {
        (around.request)(Request::Like { song, liked: true });
    }
    let (picture, text) = picture_and_text(area.shrink2(vec2(8.0, 3.0)));
    let joy = liking::show(ui, area, picture.center());
    let offset = joy.offset + collection.shake(ui, LIKED_SONGS);
    let (picture, text) = (picture.translate(offset), text.translate(offset));
    let tile = accent(ui).gamma_multiply(0.2);
    ui.painter()
        .rect_filled(picture, CornerRadius::same(3), tile);
    let size = HEART_SIZE + joy.growth;
    icons::paint(ui.painter(), Icon::Heart(true), picture, size, accent(ui));
    one_line(ui, text, RichText::new("Liked Songs").size(14.0));
    let plays = play_button::over_cover(ui, &response, picture);
    let list = List::liked_songs();
    response
        .clicked()
        .then(|| Opened::by_click(&response, list, plays))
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
    let below = ROW_HEIGHT + ui.spacing().item_spacing.y;
    ScrollArea::vertical()
        .id_salt("playlists")
        .auto_shrink(false)
        .max_height(ui.available_height() - below)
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
    let drop_area = ui.interact(area.intersect(visible), id, Sense::hover());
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
    let shown = collection.playlists_in(folder);
    let step = ROW_HEIGHT + ui.spacing().item_spacing.y;
    let full_height = shown.len() as f32 * step;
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
    ui.add_space(height);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area.with_max_y(top.y + full_height)));
    ui.set_clip_rect(ui.clip_rect().intersect(area));
    for (index, playlist) in shown.iter().enumerate() {
        let place = Place {
            indent: FOLDER_INDENT,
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
    let (area, response) = row(ui, uri, around.current == uri, place.offset);
    accept_song(ui, &response, playlist, around.request);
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
        one_line(ui, text, RichText::new(&playlist.name).size(14.0));
        plays = play_button::over_cover(ui, &response, picture);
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
    playlist: &Playlist,
    request: &mut dyn FnMut(Request),
) {
    if !playlist.editable {
        return;
    }
    if let Some(song) = dropped_song(ui, response) {
        request(Request::AddSong {
            playlist: playlist.uri.clone(),
            song: song.uri,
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
    pressed(ui, &response)
}

/// True while a song is held over it.
fn folder_row(
    ui: &mut Ui,
    collection: &Collection,
    folder: &Folder,
    offset: f32,
    around: &mut Around<'_>,
) -> bool {
    let click = &mut around.click;
    let (area, response) = row(ui, &folder.uri, around.current == folder.uri, offset);
    let is_arrow_pressed = arrow(ui, collection.is_open(folder), folder, area);
    let area = area.translate(collection.shake(ui, &folder.uri));
    let (_, area) = area.split_left_right_at_x(area.left() + ARROW_WIDTH);
    let (picture, text) = area.split_left_right_at_x(area.left() + 28.0);
    icons::paint(ui.painter(), Icon::Folder, picture, 15.0, accent(ui));
    let (text, _) = text.split_left_right_at_x(text.right() - 36.0);
    one_line(ui, text, RichText::new(&folder.name).size(14.0).strong());
    paint_count(ui, area, collection.playlists_in(folder).len());

    collection.accept_drop(ui, &response, Some(&folder.uri), click);
    if is_arrow_pressed {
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
fn new_playlist_or_folder(ui: &mut Ui, collection: &mut Collection, around: &mut Around<'_>) {
    let Some(mut playlist) = collection.new_playlist.take() else {
        let (area, response) = row(ui, "new", false, 0.0);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "New"));
        let color = ui.visuals().weak_text_color();
        icons::paint(ui.painter(), Icon::Plus, area, 12.0, color);
        Popup::menu(&response).show(|ui| {
            if ui.button("New playlist").clicked() {
                around.click = Some(Click::CreatePlaylist);
            }
            if ui.button("New folder").clicked() {
                around.click = Some(Click::CreateFolder {
                    holding: Vec::new(),
                });
            }
        });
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

fn tabs(ui: &mut Ui, collection: &Collection, click: &mut Option<Click>) {
    let size = vec2(ui.available_width(), 32.0);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let (playlists, others) = area.split_left_right_at_fraction(PLAYLISTS_TAB);
    let (albums, podcasts) = others.split_left_right_at_fraction(ALBUMS_TAB);
    let shown = collection.tab();
    // The liked songs are out of sight, so this stands in for them.
    let above_name = playlists.center_top() + vec2(0.0, TAB_HEART);
    let joy = if shown == Tab::Playlists {
        Joy::default()
    } else {
        liking::show(ui, playlists, above_name)
    };
    joy.paint_heart(ui, above_name);
    let place = match shown {
        Tab::Playlists => playlists,
        Tab::Albums => albums,
        Tab::Podcasts => podcasts,
    };
    let edge = |side: &str, x: f32| x + motion::glide(ui.ctx(), Id::unique(("tab line", side)), x);
    let line = Rect::from_x_y_ranges(
        edge("left", place.left())..=edge("right", place.right()),
        place.bottom() - 2.0..=place.bottom(),
    );
    ui.painter().rect_filled(line, 1, accent(ui));
    for (tab, name, place) in [
        (Tab::Playlists, "Playlists", playlists.translate(joy.offset)),
        (Tab::Albums, "Albums", albums),
        (Tab::Podcasts, "Podcasts", podcasts),
    ] {
        let is_shown = shown == tab;
        let response = widgets::tab(ui, Id::unique(("tab", name)), place, name, is_shown);
        // Neither can be dropped on an album or a podcast.
        let is_drop_coming = response.dnd_hover_payload::<DraggedSong>().is_some()
            || response.dnd_hover_payload::<Dragged>().is_some();
        let is_wanted = tab == Tab::Playlists && !is_shown && is_drop_coming;
        if pressed(ui, &response) || is_wanted {
            *click = Some(Click::Show(tab));
        }
    }
}

/// An album or a podcast.
struct Row<'a> {
    uri: &'a str,
    name: &'a str,
    below: &'a str,
    cover: Option<&'a str>,
}

fn rows<Item>(
    ui: &mut Ui,
    kind: &str,
    shown: &[Item],
    around: &mut Around<'_>,
    row: impl Fn(&Item) -> Row<'_>,
) {
    ScrollArea::vertical()
        .id_salt(kind)
        .auto_shrink(false)
        .show_rows(ui, ROW_HEIGHT, shown.len(), |ui, rows| {
            for index in rows {
                let row = row(&shown[index]);
                let offset = glide_to(ui, kind, row.uri, index);
                cover_row(ui, &row, offset, around);
            }
        });
}

fn cover_row(ui: &mut Ui, shown: &Row<'_>, offset: f32, around: &mut Around<'_>) {
    let (area, response) = row(ui, shown.uri, around.current == shown.uri, offset);
    let (picture, text) = picture_and_text(area.shrink2(vec2(8.0, 3.0)));
    let cover = shown.cover.and_then(&mut *around.cover);
    paint_cover(ui, cover, picture);
    two_lines(ui, text, shown.name, shown.below);
    let plays = play_button::over_cover(ui, &response, picture);
    if response.clicked() {
        let list = List {
            uri: shown.uri.to_owned(),
            name: shown.name.to_owned(),
        };
        around.click = Some(Click::Open(Opened::by_click(&response, list, plays)));
    }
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
