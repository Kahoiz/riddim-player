//! The columns every list of songs has, and their names above it.

use eframe::egui::{
    Align2, CursorIcon, FontId, Id, Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::{App, COVER_SIZE, ROW_PADDING};
use crate::{
    icons::{self, Icon},
    model::List,
    spotify::is_show,
    stars,
    widgets::{accent, pressed},
};

pub(super) const NAMES_HEIGHT: f32 = 26.0;
const NAME_SIZE: f32 = 12.0;
const SORT_BY_RATING: &str = "Sort by rating";
const GAP: f32 = 10.0;
const DURATION_WIDTH: f32 = 50.0;
pub(super) const HEART_WIDTH: f32 = 22.0;
/// Of the row, where the album starts.
const ALBUM_START: f32 = 0.55;
/// Of the title and the artists together, where they share a line.
const ARTISTS_START: f32 = 0.6;
/// A row that is not as wide has no room for the album.
const LEAST_WITH_ALBUM: f32 = 520.0;
const ARROW_SIZE: f32 = 7.0;

/// Where the parts of a song lie in its row.
pub(super) struct Columns {
    /// `None` in a compact list.
    pub cover: Option<Rect>,
    pub title: Rect,
    pub artists: Rect,
    pub album: Rect,
    pub heart: Rect,
    pub stars: Rect,
    pub duration: Rect,
    pub has_album: bool,
}

impl Columns {
    pub fn of(row: Rect, is_compact: bool) -> Self {
        let height = row.height().min(COVER_SIZE);
        let inside =
            Rect::from_center_size(row.center(), vec2(row.width() - 2.0 * ROW_PADDING, height));
        let between = |left: f32, right: f32| {
            Rect::from_min_max(pos2(left, inside.top()), pos2(right, inside.bottom()))
        };
        let duration_left = inside.right() - DURATION_WIDTH;
        let stars_left = duration_left - GAP - stars::WIDTH;
        let heart_left = stars_left - GAP - HEART_WIDTH;
        let has_album = row.width() >= LEAST_WITH_ALBUM;
        let album_left = inside.left() + inside.width() * ALBUM_START;
        let names_right = if has_album { album_left } else { heart_left } - GAP;
        let cover = Rect::from_min_size(inside.min, Vec2::splat(COVER_SIZE));
        let (title, artists) = if is_compact {
            let names = between(inside.left(), names_right);
            let artists_left = names.left() + names.width() * ARTISTS_START;
            (
                between(names.left(), artists_left - GAP),
                between(artists_left, names.right()),
            )
        } else {
            between(cover.right() + GAP, names_right).split_top_bottom_at_fraction(0.5)
        };
        Self {
            cover: (!is_compact).then_some(cover),
            title,
            artists,
            album: between(album_left, heart_left - GAP),
            heart: between(heart_left, heart_left + HEART_WIDTH),
            stars: between(stars_left, stars_left + stars::WIDTH),
            duration: between(duration_left, inside.right()),
            has_album,
        }
    }
}

impl App {
    /// `songs` is what to call the songs. A click on the ratings sorts by them.
    pub(super) fn column_names(&mut self, ui: &mut Ui, list: &List, songs: &str) {
        let size = vec2(ui.available_width(), NAMES_HEIGHT);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let is_compact = self.settings.compact;
        let columns = Columns::of(area, is_compact);
        let weak = ui.visuals().weak_text_color();
        let font = FontId::proportional(NAME_SIZE);
        let are_episodes = is_show(&list.uri);
        let (songs, album) = if are_episodes {
            ("Episodes", "Released")
        } else {
            (songs, "Album")
        };
        let songs_area = area
            .with_min_x(area.left() + ROW_PADDING)
            .with_max_x(columns.title.right());
        self.name_or_find_field(ui, list, songs, songs_area);
        for (name, place, align) in [
            (album, columns.album.left_center(), Align2::LEFT_CENTER),
            (
                "Time",
                columns.duration.right_center(),
                Align2::RIGHT_CENTER,
            ),
        ] {
            ui.painter().text(place, align, name, font.clone(), weak);
        }
        if is_compact {
            let place = columns.artists.left_center();
            let painter = ui.painter();
            let artist = if are_episodes { "Podcast" } else { "Artist" };
            painter.text(place, Align2::LEFT_CENTER, artist, font.clone(), weak);
        }
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(area.x_range(), area.bottom(), line);

        if are_episodes {
            return;
        }
        // Search results are already in order of how well they fit.
        let can_be_sorted = self.search.before.is_none();
        let is_sorted = can_be_sorted && self.ratings.sorts(&list.uri);
        let mut color = if is_sorted { accent(ui) } else { weak };
        if can_be_sorted {
            let response = ui
                .interact(columns.stars, Id::unique("sort by rating"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(SORT_BY_RATING);
            response.widget_info(|| {
                WidgetInfo::selected(Role::Button, true, is_sorted, SORT_BY_RATING)
            });
            if response.hovered() && !is_sorted {
                color = ui.visuals().strong_text_color();
            }
            if pressed(ui, &response) {
                self.sort_by_rating(&list.uri, !is_sorted);
            }
        }
        let place = columns.stars.left_center();
        let name = ui
            .painter()
            .text(place, Align2::LEFT_CENTER, "Rating", font, color);
        if is_sorted {
            let arrow = pos2(name.right() + GAP, name.center().y);
            let arrow = Rect::from_center_size(arrow, Vec2::splat(ARROW_SIZE));
            icons::paint(ui.painter(), Icon::Arrow(1.0), arrow, ARROW_SIZE, color);
        }
    }
}
