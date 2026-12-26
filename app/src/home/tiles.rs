//! How what is in a module lies in it.

use eframe::egui::{Rect, Vec2, pos2, vec2};

use super::{Layout, Look};

pub const ROW_HEIGHT: f32 = 44.0;
/// Above and below the cover in a row, together.
const ROW_MARGINS: f32 = 10.0;
const NARROWEST_ROW: f32 = 300.0;
pub const LINE_HEIGHT: f32 = 18.0;
/// Between a cover and its name.
const ABOVE_TEXT: f32 = 6.0;
const SMALLEST_COVER: f32 = 72.0;
const LARGEST_COVER: f32 = 240.0;
const GAP: f32 = 14.0;
const WIDEST_GAP: f32 = 30.0;
const ROW_GAP: f32 = 2.0;
/// A cover alone has its name beside it from this shape on.
const WIDE: f32 = 2.0;

/// Where those go that there is no room for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rest {
    /// Below, as in any list.
    Below,
    /// To the right, each line filled from the top.
    Right,
    /// On a page to the right that looks like this one.
    NextPage,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiles {
    cell: Vec2,
    gap: Vec2,
    cover: f32,
    /// That can be seen at once.
    columns: usize,
    lines: usize,
    rest: Rest,
    pub is_text_beside: bool,
    pub is_row: bool,
}

impl Tiles {
    /// None of them is ever cut in half, except at the end of a shelf.
    /// `text_lines` is how many there are below a cover.
    pub fn of(look: Look, count: usize, area: Vec2, layout: Layout, text_lines: usize) -> Self {
        let text = ABOVE_TEXT + text_lines as f32 * LINE_HEIGHT;
        let is_shelf = layout == Layout::Shelves;
        match look {
            Look::Rows => Self::rows(area, is_shelf),
            Look::Covers if count == 1 && area.x >= WIDE * area.y => Self {
                cell: area,
                gap: Vec2::ZERO,
                cover: area.y.clamp(1.0, LARGEST_COVER),
                columns: 1,
                lines: 1,
                rest: Rest::Right,
                is_text_beside: true,
                is_row: false,
            },
            Look::Covers => {
                let grid = if is_shelf {
                    Grid {
                        cover: area.y - text,
                        gap: GAP,
                        columns: 1,
                        lines: 1,
                    }
                } else {
                    all_covers(count, area, text).unwrap_or_else(|| page_of_covers(area, text))
                };
                let rest = if is_shelf {
                    Rest::Right
                } else {
                    Rest::NextPage
                };
                Self::covers(&grid, text, rest)
            }
        }
    }

    /// The same however many there are, for lists that grow by themselves. Those
    /// after the first `on_page` are to be left out.
    pub fn one_page(look: Look, area: Vec2, layout: Layout, text_lines: usize) -> Self {
        let text = ABOVE_TEXT + text_lines as f32 * LINE_HEIGHT;
        match look {
            Look::Rows => Self::rows(area, layout == Layout::Shelves),
            Look::Covers => Self::covers(&page_of_covers(area, text), text, Rest::NextPage),
        }
    }

    pub fn on_page(&self) -> usize {
        self.columns * self.lines
    }

    fn covers(grid: &Grid, text: f32, rest: Rest) -> Self {
        let cover = grid.cover.clamp(1.0, LARGEST_COVER);
        Self {
            cell: vec2(cover, cover + text),
            gap: vec2(grid.gap, GAP),
            cover,
            columns: grid.columns,
            lines: grid.lines,
            rest,
            is_text_beside: false,
            is_row: false,
        }
    }

    fn rows(area: Vec2, is_shelf: bool) -> Self {
        let columns = fitting(area.x, NARROWEST_ROW, GAP);
        let lines = fitting(area.y, ROW_HEIGHT, ROW_GAP);
        let height = share(area.y, lines, ROW_GAP).max(ROW_HEIGHT);
        Self {
            cell: vec2(share(area.x, columns, GAP), height),
            gap: vec2(GAP, ROW_GAP),
            cover: height - ROW_MARGINS,
            columns,
            lines,
            rest: if is_shelf { Rest::Right } else { Rest::Below },
            is_text_beside: true,
            is_row: true,
        }
    }

    pub fn scrolls_sideways(&self) -> bool {
        self.rest != Rest::Below
    }

    pub fn has_pages(&self) -> bool {
        self.rest == Rest::NextPage
    }

    pub fn size(&self, count: usize) -> Vec2 {
        let on_page = self.on_page();
        let (columns, lines) = match self.rest {
            Rest::Below => (self.columns.min(count), count.div_ceil(self.columns)),
            Rest::Right => (count.div_ceil(self.lines), self.lines.min(count)),
            Rest::NextPage if count > on_page => {
                (count.div_ceil(on_page) * self.columns, self.lines)
            }
            Rest::NextPage => (self.columns.min(count), count.div_ceil(self.columns)),
        };
        let all = |cells: usize, cell: f32, gap: f32| (cells as f32 * (cell + gap) - gap).max(0.0);
        vec2(
            all(columns, self.cell.x, self.gap.x),
            all(lines, self.cell.y, self.gap.y),
        )
    }

    /// From the corner of the first one.
    pub fn place(&self, index: usize) -> Rect {
        let (column, line) = match self.rest {
            Rest::Below => (index % self.columns, index / self.columns),
            Rest::Right => (index / self.lines, index % self.lines),
            Rest::NextPage => {
                let (page, index) = (
                    index / (self.columns * self.lines),
                    index % (self.columns * self.lines),
                );
                let column = page * self.columns + index % self.columns;
                (column, index / self.columns)
            }
        };
        let corner = vec2(column as f32, line as f32) * (self.cell + self.gap);
        Rect::from_min_size(corner.to_pos2(), self.cell)
    }

    /// Where to scroll to from `offset` to see the next or the previous ones,
    /// with the first of them at the edge.
    pub fn turned(&self, offset: f32, width: f32, is_onward: bool) -> f32 {
        let step = self.cell.x + self.gap.x;
        let seen = ((width + self.gap.x + 0.5) / step).floor().max(1.0);
        let first = (offset / step).round();
        let first = if is_onward {
            first + seen
        } else {
            first - seen
        };
        first.max(0.0) * step
    }

    pub fn picture_and_text(&self, tile: Rect) -> (Rect, Rect) {
        if self.is_text_beside {
            let corner = pos2(tile.left(), tile.center().y - self.cover / 2.0);
            let picture = Rect::from_min_size(corner, Vec2::splat(self.cover));
            let gap = if self.is_row { 10.0 } else { GAP };
            return (picture, tile.with_min_x(picture.right() + gap));
        }
        let picture = Rect::from_min_size(tile.min, Vec2::splat(self.cover));
        (picture, tile.with_min_y(picture.bottom() + ABOVE_TEXT))
    }
}

/// How covers lie next to and below each other.
struct Grid {
    cover: f32,
    /// Between columns.
    gap: f32,
    columns: usize,
    lines: usize,
}

/// As large as they can be while all are seen. `None` if they would be too small.
fn all_covers(count: usize, area: Vec2, text: f32) -> Option<Grid> {
    let grids = (1..=count.max(1)).map(|columns| {
        let lines = count.max(1).div_ceil(columns);
        let height = share(area.y, lines, GAP) - text;
        let cover = share(area.x, columns, GAP).min(height);
        Grid {
            cover: cover.min(LARGEST_COVER),
            gap: GAP,
            columns,
            lines,
        }
    });
    let best = grids.max_by(|one, other| one.cover.total_cmp(&other.cover));
    best.filter(|grid| grid.cover >= SMALLEST_COVER)
}

/// As wide as the area, and with as little as possible of it left empty.
fn page_of_covers(area: Vec2, text: f32) -> Grid {
    let most_lines = fitting(area.y, SMALLEST_COVER + text, GAP);
    let pages = (1..=most_lines).flat_map(|lines| {
        let highest = (share(area.y, lines, GAP) - text).clamp(1.0, LARGEST_COVER);
        let fitting = fitting(area.x, highest, GAP);
        // They get smaller to fill the width, or the gaps get wider.
        [fitting, fitting + 1].map(|columns| {
            let cover = share(area.x, columns, GAP).min(highest);
            let gaps = columns.saturating_sub(1).max(1) as f32;
            Grid {
                cover,
                gap: ((area.x - columns as f32 * cover) / gaps).max(GAP),
                columns,
                lines,
            }
        })
    });
    let pages = pages.filter(|page| page.gap <= WIDEST_GAP || page.columns == 1);
    let used = |page: &Grid| {
        let cells = (page.columns * page.lines) as f32;
        cells * page.cover * (page.cover + text)
    };
    let best = pages.max_by(|one, other| used(one).total_cmp(&used(other)));
    best.unwrap_or(Grid {
        cover: SMALLEST_COVER,
        gap: GAP,
        columns: 1,
        lines: 1,
    })
}

/// At least one.
fn fitting(room: f32, smallest: f32, gap: f32) -> usize {
    (((room + gap) / (smallest + gap)) as usize).max(1)
}

fn share(room: f32, count: usize, gap: f32) -> f32 {
    let count = count.max(1) as f32;
    (room - gap * (count - 1.0)) / count
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUTS: [Layout; 2] = [Layout::Shelves, Layout::Board];

    fn board(count: usize, area: Vec2) -> Tiles {
        Tiles::of(Look::Covers, count, area, Layout::Board, 2)
    }

    #[test]
    fn covers_are_as_large_as_a_block_allows() {
        let area = vec2(400.0, 200.0);
        for count in 1..=4 {
            let size = board(count, area).size(count);
            assert!(size.x <= area.x + 0.1 && size.y <= area.y + 0.1);
        }
        assert!(board(2, area).cover > board(4, area).cover);
        assert!(board(4, area * 1.5).cover > board(4, area).cover);
    }

    #[test]
    fn names_alone_leave_more_room_for_the_covers() {
        let area = vec2(900.0, 200.0);
        for layout in LAYOUTS {
            let of = |lines| Tiles::of(Look::Covers, 4, area, layout, lines);
            assert_eq!(of(1).cover, of(2).cover + LINE_HEIGHT);
            assert!(of(1).size(4).y <= area.y + 0.1);
        }
    }

    #[test]
    fn too_many_covers_go_on_whole_pages() {
        for (width, height) in [(372.0, 174.0), (372.0, 406.0), (900.0, 290.0)] {
            let tiles = board(100, vec2(width, height));
            let on_page = tiles.columns * tiles.lines;
            assert!(on_page < 100 && tiles.cover >= SMALLEST_COVER);
            let last = tiles.place(on_page - 1);
            assert!((last.right() - width).abs() < 0.1, "it fills the width");
            assert!(last.bottom() <= height + 0.1);
            let first_of_next = tiles.place(on_page).min;
            assert!((first_of_next - pos2(width + tiles.gap.x, 0.0)).length() < 0.1);
            let next = tiles.turned(0.0, width, true);
            assert!((next - first_of_next.x).abs() < 0.1);
            let half_way = tiles.turned(next * 0.99, width, true);
            assert!(
                (half_way - 2.0 * next).abs() < 0.1,
                "it stays on whole covers"
            );
            assert_eq!(tiles.turned(next, width, false), 0.0);
            assert_eq!(tiles.turned(0.0, width, false), 0.0);
        }
    }

    #[test]
    fn one_page_fits_and_does_not_need_to_scroll() {
        for area in [vec2(372.0, 174.0), vec2(1290.0, 340.0), vec2(700.0, 600.0)] {
            for look in [Look::Covers, Look::Rows] {
                for layout in LAYOUTS {
                    let tiles = Tiles::one_page(look, area, layout, 1);
                    let size = tiles.size(tiles.on_page());
                    assert!(size.x <= area.x + 0.1 && size.y <= area.y + 0.1);
                }
            }
        }
    }

    #[test]
    fn a_shelf_goes_on_to_the_right() {
        let area = vec2(400.0, 200.0);
        let shelf = Tiles::of(Look::Covers, 50, area, Layout::Shelves, 2);
        assert!(shelf.size(50).y <= area.y && shelf.size(50).x > area.x);
        assert!(shelf.scrolls_sideways() && !shelf.has_pages());
    }

    #[test]
    fn rows_fill_the_width_and_the_height() {
        let area = vec2(700.0, 200.0);
        for (layout, second) in [
            (Layout::Shelves, vec2(0.0, 1.0)),
            (Layout::Board, vec2(1.0, 0.0)),
        ] {
            let rows = Tiles::of(Look::Rows, 8, area, layout, 2);
            assert_eq!(rows.size(8), area);
            let step = rows.cell + rows.gap;
            assert_eq!(rows.place(1).min.to_vec2(), second * step);
            assert!(rows.cell.y >= ROW_HEIGHT);
        }
    }

    #[test]
    fn a_cover_alone_has_its_name_beside_it_when_there_is_room() {
        assert!(board(1, vec2(500.0, 200.0)).is_text_beside);
        assert!(!board(1, vec2(200.0, 200.0)).is_text_beside);
    }

    #[test]
    fn nothing_breaks_in_the_smallest_place() {
        for look in [Look::Covers, Look::Rows] {
            for count in [0, 1, 30] {
                for layout in LAYOUTS {
                    let tiles = Tiles::of(look, count, vec2(1.0, 1.0), layout, 2);
                    let size = tiles.size(count);
                    assert!(size.x >= 0.0 && size.y >= 0.0);
                    assert!(tiles.columns > 0 && tiles.lines > 0);
                    let (picture, _) = tiles.picture_and_text(tiles.place(0));
                    assert!(picture.is_positive());
                }
            }
        }
    }
}
