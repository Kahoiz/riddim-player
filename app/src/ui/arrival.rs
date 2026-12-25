//! Songs that come later than their page: grey rows hold their place until
//! Spotify has answered.

use eframe::egui::{CornerRadius, Pos2, Rect, Ui, pos2, vec2};

use super::{App, columns::Columns};
use crate::motion::Entrance;

const LINE_HEIGHT: f32 = 9.0;
/// Of the row. Titles differ in length, and so do these.
const TITLE_WIDTHS: [f32; 5] = [0.24, 0.32, 0.19, 0.28, 0.22];
const ARTIST_WIDTH: f32 = 0.13;
const ALBUM_WIDTH: f32 = 0.16;
const DURATION_WIDTH: f32 = 28.0;
const GREY_OPACITY: f32 = 0.6;

/// When the songs of the page came.
#[derive(Default)]
pub(super) enum Arrival {
    #[default]
    WithPage,
    Awaited,
    /// They replace the grey rows.
    Later(Entrance),
}

impl App {
    pub(super) fn songs_opacity(&self) -> f32 {
        match &self.arrival {
            Arrival::Later(entrance) => entrance.progress(),
            Arrival::WithPage | Arrival::Awaited => 1.0,
        }
    }

    /// Fills `area`, with nothing behind songs that are fully there.
    pub(super) fn grey_rows(&self, ui: &Ui, area: Rect) {
        let left = match &self.arrival {
            Arrival::WithPage => return,
            Arrival::Awaited => 1.0,
            Arrival::Later(entrance) => 1.0 - entrance.progress(),
        };
        // They fade in, as the answer may be here before anyone sees them.
        let opacity = GREY_OPACITY * left * self.entrance.progress();
        if opacity <= 0.0 {
            return;
        }
        let is_compact = self.settings.compact;
        let height = self.song_height();
        let step = height + ui.spacing().item_spacing.y;
        let rows = (area.height() / step).ceil() as usize;
        for index in 0..rows {
            let top = area.top() + index as f32 * step;
            let size = vec2(area.width(), height);
            let row = Rect::from_min_size(pos2(area.left(), top), size);
            let columns = Columns::of(row, is_compact);
            paint_grey_row(
                ui,
                row,
                &columns,
                TITLE_WIDTHS[index % TITLE_WIDTHS.len()],
                opacity,
            );
        }
    }
}

/// Lies where a song has its cover, title, artist, album and duration.
fn paint_grey_row(ui: &Ui, row: Rect, columns: &Columns, title_width: f32, opacity: f32) {
    let color = ui.visuals().widgets.inactive.weak_bg_fill;
    let color = color.gamma_multiply(opacity);
    let paint = |area: Rect| {
        ui.painter().rect_filled(area, CornerRadius::same(3), color);
    };
    let line = |left: f32, middle: f32, width: f32| {
        let corner = Pos2::new(left, middle - LINE_HEIGHT / 2.0);
        paint(Rect::from_min_size(corner, vec2(width, LINE_HEIGHT)));
    };
    if let Some(cover) = columns.cover {
        paint(cover);
    }
    let middle = row.center().y;
    let (title, artists) = (columns.title, columns.artists);
    line(title.left(), title.center().y, title_width * row.width());
    line(
        artists.left(),
        artists.center().y,
        ARTIST_WIDTH * row.width(),
    );
    line(columns.album.left(), middle, ALBUM_WIDTH * row.width());
    line(
        columns.duration.right() - DURATION_WIDTH,
        middle,
        DURATION_WIDTH,
    );
}
