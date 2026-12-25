//! The top of the page of an album: its cover, and next to it when it came out
//! and who else is on it.

use eframe::egui::{
    Align, Align2, FontId, Id, Layout, Rect, RichText, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::{App, Page, ROW_PADDING, arrival::Arrival, cover, header};
use crate::{
    links::{self, Pointed},
    model::{Album, List, Track},
    play_button,
    widgets::{is_fully_shown, one_line, paint_cover},
};

pub(super) const COVER_SIZE: f32 = 140.0;
const NAME_HEIGHT: f32 = 36.0;
const FACT_HEIGHT: f32 = 22.0;
const FACT_SIZE: f32 = 13.0;

impl App {
    pub(super) fn album_heading(&mut self, ui: &mut Ui, album: &List) {
        let size = vec2(ui.available_width(), COVER_SIZE);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        // In line with the covers of the songs.
        let corner = area.min + vec2(ROW_PADDING, 0.0);
        let picture = Rect::from_min_size(corner, Vec2::splat(COVER_SIZE));
        self.album_cover(ui, &album.uri, picture);

        // Every line has its place, so that nothing moves when more is known.
        let height = NAME_HEIGHT + 2.0 * FACT_HEIGHT;
        let left = picture.right() + 2.0 * ROW_PADDING;
        // The buttons are beside the cover too, above the text.
        let below_buttons = area.with_min_y(area.top() + header::HEIGHT);
        let top = below_buttons.center().y - height / 2.0;
        let line = |from: f32, height: f32| {
            Rect::from_min_max(
                pos2(left, top + from),
                pos2(area.right(), top + from + height),
            )
        };
        let place = UiBuilder::new()
            .max_rect(line(0.0, NAME_HEIGHT))
            .layout(Layout::left_to_right(Align::Center));
        self.name_of_list(&mut ui.new_child(place), album);
        let released = self
            .known_album(&album.uri)
            .and_then(|album| album.released);
        let mut facts: Vec<String> = released.iter().map(ToString::to_string).collect();
        if !matches!(self.arrival, Arrival::Awaited) {
            facts.push(self.summary());
        }
        let facts = RichText::new(facts.join(" · ")).size(FACT_SIZE).weak();
        one_line(ui, line(NAME_HEIGHT, FACT_HEIGHT), facts);
        self.featured_artists(ui, album, line(NAME_HEIGHT + FACT_HEIGHT, FACT_HEIGHT));
    }

    fn known_album(&self, uri: &str) -> Option<&Album> {
        let saved = self.collection.album(uri);
        saved.or_else(|| self.opened_albums.get(uri))
    }

    /// The small cover of its songs fills in until the large one is here.
    fn album_cover(&mut self, ui: &mut Ui, album: &str, area: Rect) {
        let id = Id::unique("album cover");
        let response = ui.interact(area, id, Sense::click());
        let large = self.known_album(album);
        let large = large.and_then(|album| album.large_cover.clone());
        let small = self.tracks.first().and_then(|track| track.cover.as_ref());
        let large = cover(&mut self.covers, &self.worker, large.as_deref());
        let is_large_there = large.is_some_and(|large| is_fully_shown(ui, large));
        if !is_large_there {
            let small = cover(&mut self.covers, &self.worker, small.map(String::as_str));
            paint_cover(ui, small, area);
        }
        if large.is_some() {
            paint_cover(ui, large, area);
        }
        if play_button::in_corner(ui, &response, area) && response.clicked() {
            self.play(0);
        }
    }

    fn featured_artists(&mut self, ui: &mut Ui, album: &List, area: Rect) {
        let Some(known) = self.known_album(&album.uri) else {
            return;
        };
        let featured = featured(&self.tracks, &known.artists);
        if featured.is_empty() {
            return;
        }
        let color = ui.visuals().weak_text_color();
        let font = FontId::proportional(FACT_SIZE);
        let label = ui.painter().text(
            area.left_center(),
            Align2::LEFT_CENTER,
            "feat. ",
            font,
            color,
        );
        let names = area.with_min_x(label.right());
        let id = Id::unique("featured");
        let pointed = links::names(ui, id, names, &featured, &album.uri, FACT_SIZE);
        if let Some(Pointed { leads_to, response }) = pointed
            && response.clicked()
        {
            self.open_from_here(Page::Songs(leads_to));
        }
    }
}

/// Those on a song together with one of the album's own artists. On an album
/// by various artists, nobody is a guest.
fn featured(songs: &[Track], artists: &str) -> Vec<List> {
    // The names are not split, as a comma can be part of one.
    let artists = format!(", {artists}, ");
    let is_own = |artist: &List| artists.contains(&format!(", {}, ", artist.name));
    let mut featured: Vec<List> = Vec::new();
    for links in songs.iter().filter_map(|song| song.links.as_ref()) {
        if !links.artists.iter().any(is_own) {
            continue;
        }
        for guest in links.artists.iter().filter(|artist| !is_own(artist)) {
            if !featured.contains(guest) {
                featured.push(guest.clone());
            }
        }
    }
    featured
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Links;

    fn song(artists: &[&str]) -> Track {
        let artist = |name: &&str| List {
            uri: format!("spotify:artist:{name}"),
            name: (*name).to_owned(),
        };
        let links = Links {
            artists: artists.iter().map(artist).collect(),
            ..Links::default()
        };
        Track {
            links: Some(links),
            ..Track::default()
        }
    }

    #[test]
    fn guests_are_named_once_and_in_order() {
        let songs = [
            song(&["Tyler, The Creator", "Kali"]),
            song(&["Ty", "Tyler, The Creator", "Kali"]),
            song(&["Tyler, The Creator"]),
            Track::default(),
        ];
        let names = |artists: &str| -> Vec<String> {
            let featured = featured(&songs, artists);
            featured.into_iter().map(|artist| artist.name).collect()
        };
        assert_eq!(names("Tyler, The Creator"), ["Kali", "Ty"]);
        assert_eq!(names("Tyler, The Creator, Kali"), ["Ty"]);
        assert!(names("Various Artists").is_empty());
        assert!(names("").is_empty());
    }
}
