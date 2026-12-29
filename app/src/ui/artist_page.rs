//! The page of an artist: a banner and the popular songs, and below them the
//! albums, EPs and singles, each in a tab.

use std::{collections::HashMap, ops::RangeInclusive};

use eframe::{
    egui::{
        Color32, FontId, Id, Mesh, Rect, RichText, Sense, TextureId, Ui, UiBuilder, Vec2,
        epaint::Vertex, lerp, pos2, vec2,
    },
    emath::TSTransform,
};

use super::{App, Page, heart};
use crate::{
    add_to_home,
    collection::Opened,
    covers::{glow_of, small_portrait},
    folder_page,
    home::{Item, Kind},
    model::{Artist, LibraryItem, List, Release},
    motion::{self, Entrance, Way},
    spotify::is_artist,
    widgets::{accent, one_line, pressed, tab},
    worker::Request,
};

const BANNER_HEIGHT: f32 = 200.0;
const NAME_SIZE: f32 = 34.0;
const NAME_HEIGHT: f32 = 44.0;
const MARGIN: f32 = 12.0;
/// Behind the name.
const HEART_GAP: f32 = 12.0;
/// The part of a folded banner that fades, so that the name on it can be read.
const FADING: f32 = 0.7;
/// What to show of a picture that is too high, from its top. Faces are near it.
const FOCUS: f32 = 0.2;
/// How far the colors of the banner reach into the page.
const GLOW_REACH: f32 = 240.0;
/// Behind the songs, which have to stay readable, and around the whole picture.
const GLOW_STRENGTH: RangeInclusive<f32> = 0.25..=0.7;
/// Where the picture turns into its glow.
const SOFT_EDGE: f32 = 40.0;
const TAB_SIZE: Vec2 = vec2(90.0, 32.0);

#[derive(Default)]
pub(super) struct ArtistPages {
    /// The pictures, by artist.
    banners: HashMap<String, String>,
    /// The tabs that were chosen, by artist.
    chosen: HashMap<String, Release>,
    /// The artist whose tab was changed last, and what came into view.
    turned: Option<(String, Entrance)>,
    /// How far down the page is.
    scrolled: f32,
    /// How much higher the banner is than usual.
    revealed: f32,
    /// How much higher it can get.
    room: f32,
    may_unfold: bool,
}

impl ArtistPages {
    pub(super) fn set_banner(&mut self, artist: String, picture: String) {
        self.banners.insert(artist, picture);
    }

    /// The name above the page takes over from the one on the banner.
    pub(super) fn heading_opacity(&self) -> f32 {
        let name = NAME_HEIGHT / BANNER_HEIGHT;
        let scrolled = (self.scrolled / BANNER_HEIGHT - (1.0 - name)) / name;
        scrolled.clamp(0.0, 1.0).max(self.unfolded())
    }

    pub(super) fn set_scrolled(&mut self, scrolled: f32) {
        self.scrolled = scrolled;
    }

    pub(super) fn banner_height(&self) -> f32 {
        BANNER_HEIGHT + self.revealed
    }

    pub(super) fn is_folded(&self) -> bool {
        self.revealed == 0.0
    }

    pub(super) fn fold(&mut self) {
        self.revealed = 0.0;
    }

    /// From 0 to 1, when the whole picture is in view.
    fn unfolded(&self) -> f32 {
        if self.is_folded() {
            0.0
        } else {
            self.revealed / self.room
        }
    }

    /// Returns how much of the scrolling it took.
    fn reveal(&mut self, scrolling: f32, room: f32) -> f32 {
        // Scrolling fast to the top of the page stops there.
        if self.scrolled > 0.0 {
            self.may_unfold = false;
        } else if scrolling == 0.0 {
            self.may_unfold = true;
        }
        let before = self.revealed.min(room);
        let is_wanted = scrolling < 0.0 || self.may_unfold;
        let change = if is_wanted { scrolling } else { 0.0 };
        self.room = room;
        let wanted = before + change;
        self.revealed = wanted.clamp(0.0, room);
        // Any rounding would scroll the page a little.
        change - (wanted - self.revealed)
    }
}

impl App {
    /// Scrolling up at the top of the page brings the whole picture into view.
    pub(super) fn unfold_banner(&mut self, ui: &Ui, artist: &List) {
        let page = ui.available_rect_before_wrap();
        let room = self.banner_picture(artist).map_or(0.0, |(_, picture)| {
            let whole = picture.y * page.width() / picture.x;
            (whole.min(page.height()) - BANNER_HEIGHT).max(0.0)
        });
        let scrolling = if ui.rect_contains_pointer(page) {
            ui.input(|input| input.smooth_scroll_delta().y)
        } else {
            0.0
        };
        let taken = self.artist_pages.reveal(scrolling, room);
        ui.input_mut(|input| input.smooth_scroll_delta.y -= taken);
    }

    /// The one whose page this is, for the front page. The banner may be a
    /// portrait. Without one, the cover of a song has to do.
    pub(super) fn artist_shown(&self, uri: &str) -> Option<Artist> {
        let Page::Songs(artist) = &self.page else {
            return None;
        };
        let banner = self.artist_pages.banners.get(uri);
        let portrait = banner.and_then(|id| small_portrait(id));
        let of_song = || self.tracks.first()?.cover.clone();
        (artist.uri == uri && is_artist(uri)).then(|| Artist {
            uri: uri.to_owned(),
            name: artist.name.clone(),
            cover: portrait.or_else(of_song),
        })
    }

    fn banner_glow(&mut self, artist: &List) -> Option<TextureId> {
        let id = self.artist_pages.banners.get(&artist.uri)?;
        // It comes together with the picture.
        let glow = self.covers.get(&glow_of(id), |_, _| {})?;
        Some(glow.id())
    }

    fn banner_picture(&mut self, artist: &List) -> Option<(TextureId, Vec2)> {
        let id = self.artist_pages.banners.get(&artist.uri)?;
        let picture = self.covers.get(id, |id, _| {
            if let Some(worker) = &self.worker {
                let _ = worker.requests.send(Request::Banner(id.to_owned()));
            }
        })?;
        Some((picture.id(), picture.resolution_vec2()))
    }

    /// Takes its place before the picture is here, so that nothing jumps. What
    /// comes after it on the page fades as the picture unfolds.
    pub(super) fn banner(&mut self, ui: &mut Ui, artist: &List) {
        let unfolded = self.artist_pages.unfolded();
        let size = vec2(ui.available_width(), self.artist_pages.banner_height());
        let (area, response) = ui.allocate_exact_size(size, Sense::click());
        let shown_artist = self.artist_shown(&artist.uri);
        if let Some(item) = shown_artist.as_ref().map(Item::from) {
            response.context_menu(|ui| {
                add_to_home::menu(ui, Kind::Artists, || vec![item.clone()]);
            });
        }
        if ui.is_rect_visible(area.expand(GLOW_REACH)) {
            let glow = self.banner_glow(artist);
            let picture = self.banner_picture(artist);
            if let (Some(glow), Some((texture, picture))) = (glow, picture) {
                let shown = motion::fade_in(ui.ctx(), Id::unique(("banner", texture)));
                let room = self.artist_pages.room;
                let place = place_of_picture(picture, area, unfolded, room);
                let visible = place.intersect(area);
                let below = ui.clip_rect().bottom() - visible.bottom();
                let strength = shown * lerp(GLOW_STRENGTH, unfolded);
                let glow = around(glow, place, visible, below, strength);
                ui.painter().add(glow);
                ui.painter()
                    .add(soft_picture(texture, place, visible, unfolded, shown));
            }
            let mut on_top = ui.new_child(UiBuilder::new().max_rect(area));
            on_top.multiply_opacity(1.0 - unfolded);
            let name = Rect::from_min_max(pos2(area.left(), area.bottom() - NAME_HEIGHT), area.max);
            let mut name = name.shrink2(vec2(MARGIN, 0.0));
            if let Some(shown_artist) = shown_artist.filter(|_| unfolded < 1.0) {
                name.max.x -= HEART_GAP + heart::SIZE;
                let font = FontId::proportional(NAME_SIZE);
                let text = artist.name.clone();
                let text = ui
                    .painter()
                    .layout_no_wrap(text, font, Color32::PLACEHOLDER);
                let left = name.left() + text.size().x.min(name.width()) + HEART_GAP;
                let area = Rect::from_x_y_ranges(left..=left + heart::SIZE, name.y_range());
                self.heart_of(&on_top, LibraryItem::Artist(shown_artist), area);
            }
            let text = RichText::new(&artist.name).size(NAME_SIZE).strong();
            one_line(&mut on_top, name, text);
        }
        if unfolded < 1.0 {
            ui.multiply_opacity(1.0 - unfolded);
        } else {
            ui.set_invisible();
        }
    }

    pub(super) fn releases(&mut self, ui: &mut Ui, artist: &List) -> Option<Opened> {
        let albums = self.finding.releases(&artist.uri, &self.found.albums);
        let kinds: Vec<Release> = Release::ALL
            .into_iter()
            .filter(|kind| albums.iter().any(|album| album.release == *kind))
            .collect();
        let chosen = self.artist_pages.chosen.get(&artist.uri).copied();
        let chosen = chosen
            .filter(|kind| kinds.contains(kind))
            .or(kinds.first().copied())?;
        let opacity = self.found_entrance.as_ref().map_or(1.0, Entrance::progress);
        ui.scope(|ui| {
            ui.multiply_opacity(opacity);
            if let Some(next) = tabs(ui, &artist.uri, &kinds, chosen) {
                self.turn_to_tab(&artist.uri, chosen, next);
            }
            self.tiles(ui, &artist.uri, chosen)
        })
        .inner
    }

    fn turn_to_tab(&mut self, artist: &str, from: Release, to: Release) {
        let way = if to > from {
            Way::FromRight
        } else {
            Way::FromLeft
        };
        let pages = &mut self.artist_pages;
        pages.turned = Some((artist.to_owned(), Entrance::new(way)));
        pages.chosen.insert(artist.to_owned(), to);
    }

    fn tiles(&mut self, ui: &mut Ui, artist: &str, kind: Release) -> Option<Opened> {
        let turned = self.artist_pages.turned.as_mut();
        let turned = turned.filter(|(turned, _)| turned == artist);
        let (mut opacity, mut offset) = (1.0, 0.0);
        if let Some((_, entrance)) = turned {
            entrance.advance(ui.ctx());
            (opacity, offset) = (entrance.page_opacity(), entrance.page_offset());
            // With fewer albums, the tabs would jump away from the pointer.
            ui.set_min_height(TAB_SIZE.y + ui.clip_rect().height());
        }
        let mut albums = self.finding.releases(artist, &self.found.albums);
        albums.retain(|album| album.release == kind);
        let (covers, worker) = (&mut self.covers, &self.worker);
        let mut cover = |id: &str| super::cover(covers, worker, Some(id));
        ui.with_visual_transform(TSTransform::from_translation(vec2(offset, 0.0)), |ui| {
            ui.multiply_opacity(opacity);
            folder_page::releases(ui, &albums, &mut cover)
        })
        .inner
    }
}

/// Gives the one that is chosen instead.
fn tabs(ui: &mut Ui, artist: &str, kinds: &[Release], chosen: Release) -> Option<Release> {
    let mut next = None;
    let size = vec2(ui.available_width(), TAB_SIZE.y);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    for (index, kind) in kinds.iter().enumerate() {
        let corner = area.min + vec2(index as f32 * TAB_SIZE.x, 0.0);
        let place = Rect::from_min_size(corner, TAB_SIZE);
        let is_chosen = *kind == chosen;
        if is_chosen {
            let id = Id::unique(("release line", artist));
            let offset = motion::glide(ui.ctx(), id, place.left());
            let line = place.translate(vec2(offset, 0.0));
            let line = line.with_min_y(line.bottom() - 2.0);
            ui.painter().rect_filled(line, 1, accent(ui));
        }
        let response = tab(
            ui,
            Id::unique(("release tab", kind.name())),
            place,
            kind.name(),
            is_chosen,
        );
        if pressed(ui, &response) && !is_chosen {
            next = Some(*kind);
        }
    }
    next
}

/// It fills a folded banner, and is there as a whole in one that is unfolded.
fn place_of_picture(picture: Vec2, area: Rect, unfolded: f32, room: f32) -> Rect {
    let scales = |height: f32| (area.width() / picture.x, height / picture.y);
    let (across, down) = scales(BANNER_HEIGHT);
    let filling = across.max(down);
    let (across, down) = scales(BANNER_HEIGHT + room);
    let size = picture * lerp(filling..=across.min(down), unfolded);
    let hidden = size - area.size();
    let corner = area.min - vec2(hidden.x / 2.0, hidden.y * FOCUS);
    Rect::from_min_size(corner, size)
}

/// The colors at the edges of the picture run on beside and `below` it, and are
/// gone where the page ends.
fn around(glow: TextureId, place: Rect, visible: Rect, below: f32, strength: f32) -> Mesh {
    const STEPS: u8 = 6;
    let outwards = |reach: f32| {
        (0..=STEPS).map(move |step| {
            let share = f32::from(step) / f32::from(STEPS);
            (share * reach, (1.0 - share).powi(2))
        })
    };
    let mut across: Vec<(f32, f32)> = outwards(GLOW_REACH)
        .map(|(distance, opacity)| (visible.left() - distance, opacity))
        .collect();
    across.reverse();
    across.extend(
        outwards(GLOW_REACH).map(|(distance, opacity)| (visible.right() + distance, opacity)),
    );
    let mut down: Vec<(f32, f32)> = soft_edge(visible.top(), SOFT_EDGE, 0.0).collect();
    down.extend(
        outwards(below.clamp(0.0, GLOW_REACH))
            .map(|(distance, opacity)| (visible.bottom() + distance, opacity)),
    );
    grid(glow, place, &across, &down, strength)
}

fn soft_picture(
    picture: TextureId,
    place: Rect,
    visible: Rect,
    unfolded: f32,
    opacity: f32,
) -> Mesh {
    let mut across: Vec<(f32, f32)> = soft_edge(visible.left(), SOFT_EDGE, 0.0).collect();
    across.extend(soft_edge(visible.right(), -SOFT_EDGE, 0.0).rev());
    let fading = lerp(FADING * visible.height()..=SOFT_EDGE, unfolded);
    let mut down: Vec<(f32, f32)> = soft_edge(visible.top(), SOFT_EDGE, 0.0).collect();
    down.extend(soft_edge(visible.bottom(), -fading, 0.0).rev());
    grid(picture, place, &across, &down, opacity)
}

/// Lines from `edge` on. The first has `opacity`, and the last, `width` away,
/// hides what is behind it. With fewer of them, the corners would show triangles.
fn soft_edge(edge: f32, width: f32, opacity: f32) -> impl DoubleEndedIterator<Item = (f32, f32)> {
    const STEPS: u8 = 6;
    (0..=STEPS).map(move |step| {
        let share = f32::from(step) / f32::from(STEPS);
        let eased = share * share * (3.0 - 2.0 * share);
        (edge + share * width, lerp(opacity..=1.0, eased))
    })
}

/// The picture that fills `place`, between lines across and down the screen
/// that each have an opacity.
fn grid(
    picture: TextureId,
    place: Rect,
    across: &[(f32, f32)],
    down: &[(f32, f32)],
    opacity: f32,
) -> Mesh {
    let mut mesh = Mesh::with_texture(picture);
    for (y, row_opacity) in down {
        for (x, column_opacity) in across {
            mesh.vertices.push(Vertex {
                pos: pos2(*x, *y),
                uv: ((pos2(*x, *y) - place.min) / place.size()).to_pos2(),
                color: Color32::WHITE.gamma_multiply(opacity * row_opacity * column_opacity),
            });
        }
    }
    let columns = across.len() as u32;
    for row in 1..down.len() as u32 {
        for column in 1..columns {
            let corner = row * columns + column;
            mesh.add_triangle(corner, corner - 1, corner - columns);
            mesh.add_triangle(corner - 1, corner - columns, corner - columns - 1);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 850.0;

    fn banner(height: f32) -> Rect {
        Rect::from_min_size(pos2(260.0, 90.0), vec2(WIDTH, height))
    }

    #[test]
    fn a_folded_banner_is_filled_and_an_unfolded_one_shows_the_whole_picture() {
        for (picture, room) in [
            (vec2(2660.0, 1140.0), 164.0),
            (vec2(640.0, 640.0), 300.0),
            (vec2(4000.0, 300.0), 0.0),
        ] {
            let folded = place_of_picture(picture, banner(BANNER_HEIGHT), 0.0, room);
            assert!(folded.expand(0.01).contains_rect(banner(BANNER_HEIGHT)));
            if room == 0.0 {
                continue;
            }
            let unfolded = banner(BANNER_HEIGHT + room);
            let place = place_of_picture(picture, unfolded, 1.0, room);
            assert!(unfolded.expand(0.5).contains_rect(place), "{place:?}");
            for place in [folded, place] {
                assert!((place.aspect_ratio() - picture.x / picture.y).abs() < 0.01);
            }
        }
    }

    #[test]
    fn an_unfolded_picture_has_no_edge_but_runs_into_the_page() {
        let place = banner(BANNER_HEIGHT + 300.0);
        let opacity = |mesh: &Mesh, x: f32, y: f32| {
            let at = pos2(x, y);
            let corner = mesh.vertices.iter().find(|corner| corner.pos == at);
            corner.unwrap().color.a()
        };
        let within = place.shrink(SOFT_EDGE);
        let picture = soft_picture(TextureId::User(1), place, place, 1.0, 1.0);
        assert_eq!(opacity(&picture, within.left(), within.top()), 255);
        assert_eq!(opacity(&picture, within.left(), within.bottom()), 255);
        for y in [place.top(), place.bottom()] {
            assert_eq!(opacity(&picture, within.left(), y), 0);
        }
        for x in [place.left(), place.right()] {
            assert_eq!(opacity(&picture, x, within.top()), 0);
        }
        let folded = soft_picture(TextureId::User(1), place, place, 0.0, 1.0);
        let behind_name = place.bottom() - NAME_HEIGHT / 2.0;
        let rows = folded.vertices.iter();
        let rows = rows.filter(|corner| corner.pos.y > behind_name);
        assert!(
            rows.map(|corner| corner.color.a())
                .all(|opacity| opacity < 30)
        );
        for below in [0.0, 90.0, 5000.0] {
            let glow = around(TextureId::User(1), place, place, below, 1.0);
            assert_eq!(opacity(&glow, place.left(), within.top()), 255);
            let end = place.bottom() + below.min(GLOW_REACH);
            assert_eq!(glow.calc_bounds().bottom(), end);
            let last = glow.vertices.iter().rev().take(5);
            assert!(last.into_iter().all(|corner| corner.color.a() == 0));
        }
    }

    #[test]
    fn only_scrolling_that_starts_at_the_top_unfolds_the_banner() {
        let mut pages = ArtistPages::default();
        pages.set_scrolled(50.0);
        assert_eq!(pages.reveal(30.0, 100.0), 0.0);
        pages.set_scrolled(0.0);
        assert_eq!(pages.reveal(30.0, 100.0), 0.0, "still the same scrolling");
        pages.reveal(0.0, 100.0);
        assert_eq!(pages.reveal(80.0, 100.0), 80.0);
        assert_eq!(pages.reveal(80.0, 100.0), 20.0);
        assert_eq!(pages.unfolded(), 1.0);
        assert_eq!(
            pages.reveal(-130.0, 100.0),
            -100.0,
            "the rest is for the page"
        );
        assert!(pages.is_folded());
        assert_eq!(pages.reveal(50.0, 0.0), 0.0, "without a picture");
        assert_eq!(pages.unfolded(), 0.0);
    }
}
