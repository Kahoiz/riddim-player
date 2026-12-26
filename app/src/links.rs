//! The names on a song that lead to its artists and its album.

use std::sync::Arc;

use eframe::egui::{
    Color32, CursorIcon, FontId, Galley, Id, Rect, Response, RichText, Role, Sense, Stroke,
    TextStyle, Ui, WidgetInfo, pos2,
    text::{LayoutJob, TextWrapping},
};

use crate::{
    model::{List, Track},
    widgets::{TITLE_SIZE, one_line, title_line},
};

/// Below a title.
pub const ARTISTS_SIZE: f32 = 12.0;

/// The name under the pointer.
pub struct Pointed {
    pub leads_to: List,
    pub response: Response,
}

/// `shown` is the list on screen. Names that lead to it are plain text.
pub fn title_and_artists(
    ui: &mut Ui,
    id: Id,
    (title_area, artists_area): (Rect, Rect),
    artists_size: f32,
    track: &Track,
    shown: &str,
    highlighted: bool,
) -> Option<Pointed> {
    title_line(ui, title_area, &track.title, highlighted);
    artists(ui, id, artists_area, artists_size, track, shown)
}

/// The name of the song that plays, which leads to its album.
pub fn title(ui: &mut Ui, id: Id, area: Rect, track: &Track, shown: &str) -> Option<Pointed> {
    let album = track.links.as_ref().map(|links| &links.album);
    let leads_away = |album: &&List| !album.uri.is_empty() && album.uri != shown;
    let Some(album) = album.filter(leads_away) else {
        title_line(ui, area, &track.title, false);
        return None;
    };
    let name = lay_out(ui, area, area.left(), &track.title, TITLE_SIZE);
    let response = link(
        ui,
        id.with("title"),
        &name,
        ui.visuals().strong_text_color(),
    );
    response.contains_pointer().then(|| Pointed {
        leads_to: album.clone(),
        response: if name.galley.elided {
            response.on_hover_text(&track.title)
        } else {
            response
        },
    })
}

pub fn artists(
    ui: &mut Ui,
    id: Id,
    artists_area: Rect,
    artists_size: f32,
    track: &Track,
    shown: &str,
) -> Option<Pointed> {
    let Some(links) = &track.links else {
        let names = RichText::new(&track.artists).size(artists_size).weak();
        one_line(ui, artists_area, names);
        return None;
    };
    names(
        ui,
        id.with("artist"),
        artists_area,
        &links.artists,
        shown,
        artists_size,
    )
}

pub fn album(ui: &mut Ui, id: Id, area: Rect, track: &Track, shown: &str) -> Option<Pointed> {
    let Some(links) = &track.links else {
        one_line(ui, area, RichText::new(&track.album).weak());
        return None;
    };
    let album = std::slice::from_ref(&links.album);
    let size = TextStyle::Body.resolve(ui.style()).size;
    names(ui, id.with("album"), area, album, shown, size)
}

/// Next to each other with commas between, as far as there is room.
pub fn names(
    ui: &Ui,
    id: Id,
    area: Rect,
    lists: &[List],
    shown: &str,
    size: f32,
) -> Option<Pointed> {
    let mut pointed = None;
    let mut left = area.left();
    for (index, list) in lists.iter().enumerate() {
        if index > 0 {
            let comma = lay_out(ui, area, left, ", ", size);
            paint(ui, &comma, ui.visuals().weak_text_color());
            if comma.galley.elided {
                break;
            }
            left = comma.place.right();
        }
        let name = lay_out(ui, area, left, &list.name, size);
        left = name.place.right();
        if list.uri.is_empty() || list.uri == shown {
            paint(ui, &name, ui.visuals().weak_text_color());
        } else {
            let response = link(ui, id.with(index), &name, ui.visuals().weak_text_color());
            if response.contains_pointer() {
                pointed = Some(Pointed {
                    leads_to: list.clone(),
                    response: if name.galley.elided {
                        response.on_hover_text(&list.name)
                    } else {
                        response
                    },
                });
            }
        }
        if name.galley.elided {
            break;
        }
    }
    pointed
}

struct Text {
    galley: Arc<Galley>,
    place: Rect,
}

fn paint(ui: &Ui, text: &Text, color: Color32) {
    ui.painter()
        .galley(text.place.min, text.galley.clone(), color);
}

/// Lies on top of the row, which still takes drags that start on the name.
fn link(ui: &Ui, id: Id, name: &Text, color: Color32) -> Response {
    let response = ui
        .interact(name.place, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name.galley.text()));
    if !response.hovered() {
        paint(ui, name, color);
        return response;
    }
    let color = ui.visuals().strong_text_color();
    paint(ui, name, color);
    let line = Stroke::new(1.0, color);
    ui.painter()
        .hline(name.place.x_range(), name.place.bottom(), line);
    response
}

/// In the middle of `area` from `left` on, cut short at its right side.
fn lay_out(ui: &Ui, area: Rect, left: f32, text: &str, size: f32) -> Text {
    let font = FontId::proportional(size);
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, Color32::PLACEHOLDER);
    job.wrap = TextWrapping::truncate_at_width(area.right() - left);
    let galley = ui.painter().layout_job(job);
    let top = area.center().y - galley.size().y / 2.0;
    let place = Rect::from_min_size(pos2(left, top), galley.size());
    Text { galley, place }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, Pos2, RawInput, Shape};

    use super::*;

    fn drawn(width: f32) -> String {
        let artists = ["Miles Davis", "John Coltrane", "Bill Evans"].map(|name| List {
            uri: name.into(),
            name: name.into(),
        });
        let area = Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(width, 20.0));
        let mut output = Context::default().run_ui(RawInput::default(), |ui| {
            names(ui, Id::unique("names"), area, &artists, "", 12.0);
        });
        output.textures_delta.clear();
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => Some(text.galley.rows.iter().flat_map(|row| &row.glyphs)),
            _ => None,
        });
        texts.flatten().map(|glyph| glyph.chr).collect()
    }

    #[test]
    fn names_without_room_end_in_one_ellipsis() {
        assert_eq!(drawn(1000.0), "Miles Davis, John Coltrane, Bill Evans");
        for width in 20..220 {
            let shown = drawn(width as f32);
            let cuts = shown.matches('…').count();
            let is_whole = shown.ends_with("Evans");
            assert_eq!(cuts, usize::from(!is_whole), "{width}: {shown}");
        }
    }
}
