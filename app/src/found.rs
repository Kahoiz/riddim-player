//! Artists, albums, playlists and podcasts next to the songs of a search.

use eframe::egui::{CornerRadius, Id, Rect, RichText, Sense, TextureId, Ui, Vec2, pos2, vec2};

use crate::{
    add_to_home,
    collection::Opened,
    home::Item,
    model::{Found, List},
    play_button,
    widgets::{one_line, paint_cover, paint_row, two_lines},
};

pub const ROW_HEIGHT: f32 = 44.0;
const HEADING_HEIGHT: f32 = 26.0;
const COVER_SIZE: f32 = 34.0;
const PADDING: f32 = 6.0;
/// For a kind that has the whole width to itself.
const COLUMNS: usize = 3;
const NARROWEST_COLUMN: f32 = 170.0;

struct Entry<'a> {
    uri: &'a str,
    name: &'a str,
    below: &'a str,
    cover: Option<&'a str>,
    item: Item,
}

/// Several kinds stand side by side, as far as there is room. Returns the one
/// clicked.
pub fn show(
    ui: &mut Ui,
    found: &Found,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) -> Option<Opened> {
    let fitting = (ui.available_width() / NARROWEST_COLUMN) as usize;
    let mut clicked = None;
    for groups in groups(found).chunks(fitting.max(1)) {
        clicked = side_by_side(ui, groups, cover).or(clicked);
    }
    clicked
}

fn side_by_side(
    ui: &mut Ui,
    groups: &[(&str, Vec<Entry<'_>>)],
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) -> Option<Opened> {
    let columns = if groups.len() == 1 {
        COLUMNS
    } else {
        groups.len()
    };
    let gaps = ui.spacing().item_spacing.x * columns.saturating_sub(1) as f32;
    let width = (ui.available_width() - gaps) / columns.max(1) as f32;

    ui.horizontal(|ui| {
        for (name, _) in groups {
            let (_, area) = ui.allocate_space(vec2(width, HEADING_HEIGHT));
            heading(ui, area, name);
        }
    });
    let mut clicked = None;
    for row in rows(groups) {
        ui.horizontal(|ui| {
            for entry in row {
                let (_, area) = ui.allocate_space(vec2(width, ROW_HEIGHT));
                if let Some(entry) = entry
                    && ui.is_rect_visible(area)
                {
                    clicked = entry_at(ui, area, entry, cover).or(clicked.take());
                }
            }
        });
    }
    clicked
}

fn heading(ui: &mut Ui, area: Rect, name: &str) {
    let area = area.shrink2(vec2(PADDING, 0.0));
    one_line(ui, area, RichText::new(name).size(12.0).weak());
}

/// Those with anything in them.
fn groups(found: &Found) -> Vec<(&'static str, Vec<Entry<'_>>)> {
    let artists = found.artists.iter().map(|artist| Entry {
        uri: &artist.uri,
        name: &artist.name,
        below: "Artist",
        cover: artist.cover.as_deref(),
        item: Item::from(artist),
    });
    let albums = found.albums.iter().map(|album| Entry {
        uri: &album.uri,
        name: &album.name,
        below: &album.artists,
        cover: album.cover.as_deref(),
        item: Item::from(album),
    });
    let playlists = found.playlists.iter().map(|playlist| Entry {
        uri: &playlist.uri,
        name: &playlist.name,
        below: playlist.owner.as_deref().unwrap_or("Your playlist"),
        cover: playlist.covers.first().map(String::as_str),
        item: Item::from(playlist),
    });
    let shows = found.shows.iter().map(|show| Entry {
        uri: &show.uri,
        name: &show.name,
        below: &show.publisher,
        cover: show.cover.as_deref(),
        item: Item::from(show),
    });
    let mut groups = vec![
        ("Artists", artists.collect::<Vec<_>>()),
        ("Albums", albums.collect()),
        ("Playlists", playlists.collect()),
        ("Podcasts", shows.collect()),
    ];
    groups.retain(|(_, entries)| !entries.is_empty());
    groups
}

/// One group fills the rows from the left. Of several, each has a column.
fn rows<'a>(groups: &'a [(&str, Vec<Entry<'a>>)]) -> Vec<Vec<Option<&'a Entry<'a>>>> {
    if let [(_, entries)] = groups {
        return entries
            .chunks(COLUMNS)
            .map(|row| row.iter().map(Some).collect())
            .collect();
    }
    let longest = groups.iter().map(|(_, entries)| entries.len()).max();
    (0..longest.unwrap_or_default())
        .map(|row| groups.iter().map(|(_, entries)| entries.get(row)).collect())
        .collect()
}

fn entry_at(
    ui: &mut Ui,
    area: Rect,
    entry: &Entry<'_>,
    cover: &mut dyn FnMut(&str) -> Option<TextureId>,
) -> Option<Opened> {
    let response = ui.interact(area, Id::unique(("found", entry.uri)), Sense::click());
    paint_row(ui, area, false, response.hovered());
    let inside = area.shrink2(vec2(PADDING, (ROW_HEIGHT - COVER_SIZE) / 2.0));
    let picture = Rect::from_min_size(inside.min, Vec2::splat(COVER_SIZE));
    paint_cover(ui, entry.cover.and_then(cover), picture);
    let text = Rect::from_min_max(pos2(picture.right() + 8.0, inside.top()), inside.max);
    two_lines(ui, text, entry.name, entry.below, false);
    let plays = play_button::over_cover(ui, &response, picture, CornerRadius::ZERO);
    let item = &entry.item;
    response.context_menu(|ui| add_to_home::menu(ui, item.kind(), || vec![item.clone()]));
    let list = || List {
        uri: entry.uri.to_owned(),
        name: entry.name.to_owned(),
    };
    response
        .clicked()
        .then(|| Opened::by_click(&response, list(), plays))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Album, Artist};

    fn names(found: &Found) -> Vec<String> {
        let groups = groups(found);
        let name = |entry: Option<&Entry<'_>>| entry.map_or("-", |entry| entry.name).to_owned();
        rows(&groups)
            .into_iter()
            .map(|row| row.into_iter().map(name).collect::<Vec<_>>().join(" "))
            .collect()
    }

    #[test]
    fn kinds_stand_side_by_side_and_one_alone_fills_the_width() {
        let albums = ["a", "b", "c", "d"].map(|name| Album {
            name: name.into(),
            ..Album::default()
        });
        let mut found = Found {
            albums: albums.to_vec(),
            ..Found::default()
        };
        assert_eq!(names(&found), ["a b c", "d"]);

        found.artists = vec![Artist {
            name: "x".into(),
            ..Artist::default()
        }];
        assert_eq!(names(&found), ["x a", "- b", "- c", "- d"]);
        assert!(names(&Found::default()).is_empty());
    }
}
