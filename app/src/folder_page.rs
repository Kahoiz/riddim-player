//! What is in a folder, as covers.

use anyhow::Result;
use eframe::egui::{Id, Rect, ScrollArea, Sense, TextureId, Ui, Vec2, pos2, vec2};

use crate::{
    add_to_home,
    collection::{Collection, Opened, paint_empty_slot},
    folders::Folder,
    home::{Item, Kind},
    model::{Album, List, Playlist},
    play_button,
    widgets::{paint_cover, paint_covers, paint_picked, paint_row, two_lines},
};

const COVER_SIZE: f32 = 150.0;
const PADDING: f32 = 8.0;
const TEXT_HEIGHT: f32 = 38.0;
pub const TILE: Vec2 = vec2(
    COVER_SIZE + 2.0 * PADDING,
    COVER_SIZE + TEXT_HEIGHT + 3.0 * PADDING,
);

pub fn show(
    ui: &mut Ui,
    collection: &mut Collection,
    folder: &Folder,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) -> Result<Option<Opened>> {
    let mut click = None;
    let area = ui.available_rect_before_wrap();
    let drop_area = ui.interact(area, Id::unique("into this folder"), Sense::hover());
    collection.accept_drop(ui, &drop_area, Some(&folder.uri), &mut click);

    let shown = collection.playlists_in(folder);
    if shown.is_empty() {
        let (area, response) = ui.allocate_exact_size(TILE, Sense::hover());
        paint_empty_slot(ui, area.shrink(PADDING));
        response.on_hover_text("Drag playlists here");
    }
    let gap = ui.spacing().item_spacing.x;
    let columns = columns(area.width(), gap);
    ScrollArea::vertical()
        .id_salt(&folder.uri)
        .auto_shrink(false)
        .show_rows(ui, TILE.y, shown.len().div_ceil(columns), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for playlist in shown.iter().skip(row * columns).take(columns) {
                        let (_, area) = ui.allocate_space(TILE);
                        let id = Id::unique(("tile", &playlist.uri));
                        let response = ui.interact(area, id, Sense::click_and_drag());
                        paint_row(ui, area, false, response.hovered());
                        if collection.is_among_picked(&playlist.uri) {
                            paint_picked(ui, area);
                        }
                        let tile = area.shrink(PADDING);
                        paint_tile(ui, playlist, tile, cover);
                        let picture = Rect::from_min_size(tile.min, Vec2::splat(COVER_SIZE));
                        let plays = play_button::in_corner(ui, &response, picture);
                        collection.interact(ui, (&response, plays), playlist, &shown, &mut click);
                    }
                });
            }
        });
    match click {
        Some(click) => collection.obey(click),
        None => Ok(None),
    }
}

/// Albums by one artist, in an area that scrolls already.
pub fn releases(
    ui: &mut Ui,
    albums: &[&Album],
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) -> Option<Opened> {
    let mut opened = None;
    let columns = columns(ui.available_width(), ui.spacing().item_spacing.x);
    for row in albums.chunks(columns) {
        ui.horizontal(|ui| {
            for album in row {
                let (_, area) = ui.allocate_space(TILE);
                if ui.is_rect_visible(area) {
                    opened = release(ui, area, album, cover).or(opened.take());
                }
            }
        });
    }
    opened
}

fn release(
    ui: &mut Ui,
    area: Rect,
    album: &Album,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) -> Option<Opened> {
    let response = ui.interact(area, Id::unique(("release", &album.uri)), Sense::click());
    paint_row(ui, area, false, response.hovered());
    let tile = area.shrink(PADDING);
    let picture = Rect::from_min_size(tile.min, Vec2::splat(COVER_SIZE));
    paint_cover(ui, album.large_cover.as_deref().and_then(cover), picture);
    let released = album.released.map(|date| date.to_string());
    let below = text_below(picture, tile);
    two_lines(ui, below, &album.name, &released.unwrap_or_default(), false);
    let plays = play_button::in_corner(ui, &response, picture);
    response.context_menu(|ui| add_to_home::menu(ui, Kind::Albums, || vec![Item::from(album)]));
    if !response.clicked() {
        return None;
    }
    let list = List {
        uri: album.uri.clone(),
        name: album.name.clone(),
    };
    Some(if album.is_one_song {
        // Its page would have nothing else on it.
        Opened::Played(list)
    } else {
        Opened::by_click(&response, list, plays)
    })
}

fn text_below(picture: Rect, tile: Rect) -> Rect {
    Rect::from_min_max(pos2(tile.left(), picture.bottom() + PADDING), tile.max)
}

fn columns(width: f32, gap: f32) -> usize {
    (((width + gap) / (TILE.x + gap)) as usize).max(1)
}

fn paint_tile(
    ui: &mut Ui,
    playlist: &Playlist,
    area: Rect,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) {
    let picture = Rect::from_min_size(area.min, Vec2::splat(COVER_SIZE));
    paint_covers(ui, &playlist.covers, picture, cover);
    two_lines(
        ui,
        text_below(picture, area),
        &playlist.name,
        "Playlist",
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_column() {
        assert_eq!(columns(0.0, 8.0), 1);
        assert_eq!(columns(TILE.x, 8.0), 1);
        assert_eq!(columns(2.0 * TILE.x + 8.0, 8.0), 2);
    }
}
