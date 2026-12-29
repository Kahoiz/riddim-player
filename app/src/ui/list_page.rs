//! The top of the page of a playlist, an album or a podcast: its picture, and next to it
//! what there is to know about it.

use eframe::egui::{
    Align, Align2, FontId, Id, Layout, Rect, RichText, Sense, TextureId, Ui, UiBuilder, Vec2, pos2,
    vec2,
};

use super::{App, Page, ROW_PADDING, arrival::Arrival, cover, header, heart};
use crate::{
    add_to_home,
    covers::large_version,
    home::Item,
    icons,
    liking::{self, Goal},
    links::{self, Pointed},
    model::{Album, LIKED_SONGS, LibraryItem, List, Playlist, Show, Track},
    play_button,
    spotify::{is_album, is_show},
    widgets::{is_fully_shown, one_line, paint_cover, quarters},
    worker::Request,
};

pub(super) const COVER_SIZE: f32 = 140.0;
const NAME_HEIGHT: f32 = 36.0;
pub(super) const FACT_HEIGHT: f32 = 22.0;
const FACT_SIZE: f32 = 13.0;
const HEART_SIZE: f32 = 56.0;
const SAVE_WIDTH: f32 = 22.0;

impl App {
    pub(super) fn list_heading(&mut self, ui: &mut Ui, list: &List) {
        let size = vec2(ui.available_width(), COVER_SIZE);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        // In line with the covers of the songs.
        let corner = area.min + vec2(ROW_PADDING, 0.0);
        let picture = Rect::from_min_size(corner, Vec2::splat(COVER_SIZE));
        self.list_picture(ui, list, picture);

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
        self.name_of_list(&mut ui.new_child(place), list);
        let mut facts = Vec::new();
        if let Some(released) = self.known_album(&list.uri).and_then(|it| it.released) {
            facts.push(released.to_string());
        }
        let owner = self.known_playlist(&list.uri);
        let owner = owner.and_then(|playlist| playlist.owner.clone());
        let publisher = self.known_show(&list.uri);
        let publisher = publisher.map(|show| show.publisher.clone());
        let maker = owner.or(publisher);
        facts.extend(maker.filter(|maker| !maker.is_empty()));
        if !matches!(self.arrival, Arrival::Awaited) {
            facts.push(self.summary());
        }
        let facts = RichText::new(facts.join(" · ")).size(FACT_SIZE).weak();
        let mut facts_area = line(NAME_HEIGHT, FACT_HEIGHT);
        if is_album(&list.uri) || is_show(&list.uri) {
            let (button, rest) = facts_area.split_left_right_at_x(left + SAVE_WIDTH);
            self.save_button(ui, &list.uri, button);
            facts_area = rest;
        }
        one_line(ui, facts_area, facts);
        self.featured_artists(ui, list, line(NAME_HEIGHT + FACT_HEIGHT, FACT_HEIGHT));
    }

    /// Not there until it is known what would be saved.
    fn save_button(&mut self, ui: &Ui, uri: &str, area: Rect) {
        let album = self.known_album(uri).cloned().map(LibraryItem::Album);
        let show = || self.known_show(uri).cloned().map(LibraryItem::Show);
        let Some(item) = album.or_else(show) else {
            return;
        };
        // The heart is in line with the text above it.
        self.heart_of(ui, item, area.with_max_x(area.left() + heart::SIZE));
    }

    pub(super) fn heart_of(&mut self, ui: &Ui, item: LibraryItem, area: Rect) {
        let is_saved = self.collection.holds(&item);
        let name = match (&item, is_saved) {
            (LibraryItem::Artist(_), false) => "Follow",
            (LibraryItem::Artist(_), true) => "Unfollow",
            (_, false) => "Save",
            (_, true) => "Remove",
        };
        if heart::show(ui, Id::unique("save"), area, is_saved, name, true, false) {
            if !is_saved {
                let goal = match &item {
                    LibraryItem::Album(_) => Goal::Albums,
                    LibraryItem::Artist(_) => Goal::Artists,
                    LibraryItem::Show(_) => Goal::Podcasts,
                };
                liking::send_heart(ui.ctx(), goal);
            }
            self.save_item(item, !is_saved);
        }
    }

    fn save_item(&mut self, item: LibraryItem, saved: bool) {
        self.collection.save_item(&item, saved);
        if !saved {
            // Its page still shows it.
            match item.clone() {
                LibraryItem::Album(album) => {
                    self.opened_albums.insert(album.uri.clone(), album);
                }
                LibraryItem::Artist(_) => {}
                LibraryItem::Show(show) => {
                    self.opened_shows.insert(show.uri.clone(), show);
                }
            }
        }
        self.request(Request::Save { item, saved });
    }

    fn known_album(&self, uri: &str) -> Option<&Album> {
        let saved = self.collection.album(uri);
        saved.or_else(|| self.opened_albums.get(uri))
    }

    fn known_show(&self, uri: &str) -> Option<&Show> {
        let followed = self.collection.show(uri);
        followed.or_else(|| self.opened_shows.get(uri))
    }

    /// For the front page.
    pub(super) fn item_of(&self, list: &str) -> Option<Item> {
        if list == LIKED_SONGS {
            return Some(Item::liked_songs());
        }
        let playlist = self.known_playlist(list).map(Item::from);
        let album = || self.known_album(list).map(Item::from);
        let show = || self.known_show(list).map(Item::from);
        let artist = || self.collection.artist(list).map(Item::from);
        playlist.or_else(album).or_else(show).or_else(artist)
    }

    pub(super) fn known_playlist(&self, uri: &str) -> Option<&Playlist> {
        let own = self.collection.playlist(uri);
        own.or_else(|| self.found_playlists.get(uri))
    }

    fn list_picture(&mut self, ui: &mut Ui, list: &List, area: Rect) {
        let response = ui.interact(area, Id::unique("picture"), Sense::click());
        if list.uri == LIKED_SONGS {
            icons::paint_heart_tile(ui, area, HEART_SIZE);
        } else if is_album(&list.uri) || is_show(&list.uri) {
            let album = self.known_album(&list.uri).map(|album| &album.large_cover);
            let show = self.known_show(&list.uri).map(|show| &show.large_cover);
            let large = album.or(show).cloned().flatten();
            let small = self.tracks.first().and_then(|track| track.cover.clone());
            self.large_cover(ui, small.as_deref(), large.as_deref(), area, paint_cover);
        } else {
            let covers = self.known_playlist(&list.uri);
            let covers = covers.map_or_else(Vec::new, |playlist| playlist.covers.clone());
            if let [_, _, _, _] = covers.as_slice() {
                for (id, area) in covers.iter().zip(quarters(area)) {
                    self.large_cover(
                        ui,
                        Some(id),
                        large_version(id).as_deref(),
                        area,
                        paint_cover,
                    );
                }
            } else {
                let id = covers.first().map(String::as_str);
                let large = id.and_then(large_version);
                self.large_cover(ui, id, large.as_deref(), area, paint_cover);
            }
        }
        if play_button::in_corner(ui, &response, area) && response.clicked() {
            self.play(0);
        }
        if let Some(item) = self.item_of(&list.uri) {
            let menu = |ui: &mut Ui| add_to_home::menu(ui, item.kind(), || vec![item.clone()]);
            response.context_menu(menu);
        }
    }

    /// The small one fills in until the large one is here.
    /// `paint` gives it its shape.
    pub(super) fn large_cover(
        &mut self,
        ui: &Ui,
        small: Option<&str>,
        large: Option<&str>,
        area: Rect,
        paint: fn(&Ui, Option<TextureId>, Rect),
    ) {
        let large = cover(&mut self.covers, &self.worker, large);
        let is_large_there = large.is_some_and(|large| is_fully_shown(ui, large));
        if !is_large_there {
            let small = cover(&mut self.covers, &self.worker, small);
            paint(ui, small, area);
        }
        if large.is_some() {
            paint(ui, large, area);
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
