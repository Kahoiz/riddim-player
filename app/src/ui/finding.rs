//! Looks for something within the page that is open, unlike the search at the
//! top, which looks through all of Spotify.

use eframe::egui::{
    Align, Align2, Color32, FontId, Frame, Id, Key, KeyboardShortcut, Layout, Modifiers, Rect,
    TextEdit, Ui, UiBuilder, Vec2,
};

use super::{App, Page, is_search};
use crate::{
    icons::{self, Icon},
    model::{Album, List, Track},
    sidebar::select_all,
    spotify::{is_album, is_artist, is_show},
};

pub(super) const SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F);
pub(super) const NAME: &str = "Find on this page";
const LONGEST: usize = 100;
const ICON_SIZE: f32 = 11.0;
const TEXT_SIZE: f32 = 12.0;
const GAP: f32 = 2.0;

#[derive(Default)]
pub(super) struct Finding {
    /// The page that is looked through.
    list: String,
    text: String,
    is_open: bool,
    /// With the shortcut, before the field is drawn.
    is_called: bool,
}

impl Finding {
    /// Another page starts with everything it has.
    fn stay_on(&mut self, list: &str) {
        if self.list != list {
            *self = Self {
                list: list.to_owned(),
                ..Self::default()
            };
        }
    }

    /// What is looked for on the page of `list`, in small letters.
    fn words_for(&self, list: &str) -> Vec<String> {
        let text = if self.list == list { &self.text } else { "" };
        text.split_whitespace().map(str::to_lowercase).collect()
    }

    /// Those of an artist's releases that are looked for.
    pub(super) fn releases<'a>(&self, artist: &str, albums: &'a [Album]) -> Vec<&'a Album> {
        let words = self.words_for(artist);
        let is_found = |album: &&Album| fits(&words, [&album.name, "", ""]);
        albums.iter().filter(is_found).collect()
    }
}

/// Every word is in one of the texts, in capitals or not. The words are in
/// small letters already.
fn fits(words: &[String], texts: [&str; 3]) -> bool {
    let is_there = |word: &String| texts.iter().any(|text| has_word(text, word));
    words.iter().all(is_there)
}

/// This runs for every song of the page on every frame, and most texts have
/// only plain letters, which are compared where they are. The others are
/// copied in small letters first.
fn has_word(text: &str, word: &str) -> bool {
    if !text.is_ascii() {
        return text.to_lowercase().contains(word);
    }
    let word = word.as_bytes();
    word.is_empty()
        || text
            .as_bytes()
            .windows(word.len())
            .any(|part| part.eq_ignore_ascii_case(word))
}

/// What is looked through in a song, which depends on the page it is on.
fn texts_of<'a>(list: &str, song: &'a Track) -> [&'a str; 3] {
    if is_show(list) {
        [&song.title, "", ""]
    } else if is_album(list) {
        [&song.title, &song.artists, ""]
    } else if is_artist(list) {
        [&song.title, &song.album, ""]
    } else {
        [&song.title, &song.artists, &song.album]
    }
}

impl App {
    /// Before the search at the top, which would take the shortcut for its own.
    pub(super) fn hear_finding(&mut self, ui: &Ui) {
        let list = match &self.page {
            Page::Songs(list) if !is_search(&list.uri) => list.uri.as_str(),
            _ => "",
        };
        self.finding.stay_on(list);
        self.finding.is_called =
            !list.is_empty() && ui.input_mut(|input| input.consume_shortcut(&SHORTCUT));
    }

    /// Where the songs that are looked for are among all of the page. `None`
    /// when nothing is looked for.
    pub(super) fn found_songs(&self) -> Option<Vec<usize>> {
        let Page::Songs(list) = &self.page else {
            return None;
        };
        let words = self.finding.words_for(&list.uri);
        if words.is_empty() {
            return None;
        }
        let songs = self.tracks.iter().enumerate();
        let found = songs.filter(|(_, song)| fits(&words, texts_of(&list.uri, song)));
        Some(found.map(|(index, _)| index).collect())
    }

    /// The `name` above the songs, with a button that makes it a field to type in.
    pub(super) fn name_or_find_field(&mut self, ui: &mut Ui, list: &List, name: &str, area: Rect) {
        let can_find = self.finding.list == list.uri;
        let is_opened = can_find && self.finding.is_called;
        if can_find && (self.finding.is_open || is_opened) {
            self.find_field(ui, list, area, is_opened);
            return;
        }
        let weak = ui.visuals().weak_text_color();
        let font = FontId::proportional(TEXT_SIZE);
        let place = area.left_center();
        let name = ui
            .painter()
            .text(place, Align2::LEFT_CENTER, name, font, weak);
        if !can_find {
            return;
        }
        let size = Vec2::splat(ICON_SIZE + 18.0);
        let button = Align2::LEFT_CENTER.anchor_size(name.right_center() + Vec2::X * GAP, size);
        let mut place = ui.new_child(UiBuilder::new().max_rect(button));
        let told = format!("{NAME} ({})", ui.ctx().format_shortcut(&SHORTCUT));
        let button = icons::toggle_response(&mut place, Icon::Search, ICON_SIZE, &told, false);
        // Not when it goes down: a click ends with the text field losing the focus.
        if button.clicked() {
            self.finding.is_open = true;
            self.find_field(ui, list, area, true);
        }
    }

    fn find_field(&mut self, ui: &mut Ui, list: &List, area: Rect, is_opened: bool) {
        self.finding.is_open = true;
        let corners = ui.visuals().widgets.inactive.corner_radius;
        let background = ui.visuals().text_edit_bg_color();
        ui.painter().rect_filled(area, corners, background);
        let (icon, rest) = area.split_left_right_at_x(area.left() + area.height());
        let (text, close) = rest.split_left_right_at_x(rest.right() - area.height());
        let weak = ui.visuals().weak_text_color();
        icons::paint(ui.painter(), Icon::Search, icon, ICON_SIZE, weak);

        let place = UiBuilder::new()
            .max_rect(text)
            .layout(Layout::left_to_right(Align::Center));
        let mut place = ui.new_child(place);
        place.shrink_clip_rect(text);
        let field = place.add(
            TextEdit::singleline(&mut self.finding.text)
                .id(Id::unique("find"))
                .hint_text(NAME)
                .font(FontId::proportional(TEXT_SIZE))
                .char_limit(LONGEST)
                .frame(Frame::NONE)
                .background_color(Color32::TRANSPARENT)
                .desired_width(text.width()),
        );
        if is_opened {
            field.request_focus();
            select_all(ui, &field, &self.finding.text);
            if is_artist(&list.uri) {
                // The page may have been scrolled past it.
                field.scroll_to_me(None);
            }
        }
        if field.changed() {
            self.selected = None;
        }
        let is_escaped = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape));
        let size = Vec2::splat(ICON_SIZE + 18.0);
        let close = Rect::from_center_size(close.center(), size);
        let mut place = ui.new_child(UiBuilder::new().max_rect(close));
        let is_closed = icons::button(&mut place, Icon::Remove, ICON_SIZE, "Close");
        if is_escaped || is_closed {
            field.surrender_focus();
            self.finding.text.clear();
            self.finding.is_open = false;
            self.selected = None;
        } else if field.lost_focus() && self.finding.text.is_empty() {
            self.finding.is_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artists: &str, album: &str) -> Track {
        Track {
            title: title.into(),
            artists: artists.into(),
            album: album.into(),
            ..Track::default()
        }
    }

    fn finds(list: &str, typed: &str, song: &Track) -> bool {
        let finding = Finding {
            list: list.into(),
            text: typed.into(),
            ..Finding::default()
        };
        fits(&finding.words_for(list), texts_of(list, song))
    }

    #[test]
    fn a_word_is_found_in_capitals_or_not_in_any_letters() {
        for (text, word, is_there) in [
            ("Feather", "feat", true),
            ("FEATHER", "ther", true),
            ("Feather", "", true),
            ("", "a", false),
            ("", "", true),
            ("Fe", "feather", false),
            ("Feather", "æ", false),
            ("Ærø Sommer", "ærø", true),
            ("ÆRØ SOMMER", "sommer", true),
            ("東京 Nights", "nights", true),
            ("東京 Nights", "東京", true),
            ("Nights", "東京", false),
            ("a.b*c", ".b*", true),
        ] {
            assert_eq!(has_word(text, word), is_there, "{word:?} in {text:?}");
        }
    }

    #[test]
    fn every_word_has_to_be_somewhere_in_the_song() {
        let song = song(
            "Blå Måndag",
            "Röyksopp, Susanne Sundfør",
            "The Inevitable End",
        );
        let playlist = "spotify:playlist:a";
        for typed in ["blå", "MÅNDAG röyk", "  end   susanne ", "inevit", "å"] {
            assert!(finds(playlist, typed, &song), "{typed}");
        }
        for typed in [
            "bla",
            "blå tisdag",
            "måndagen",
            "röyksopp x",
            "%",
            ".*",
            "\\",
        ] {
            assert!(!finds(playlist, typed, &song), "{typed}");
        }
    }

    #[test]
    fn a_page_is_not_looked_through_for_what_all_its_songs_share() {
        let song = song("Title", "Artist", "Album");
        let finds =
            |list: &str| ["title", "artist", "album"].map(|typed| finds(list, typed, &song));
        assert_eq!(finds("spotify:playlist:a"), [true, true, true]);
        assert_eq!(finds(crate::model::LIKED_SONGS), [true, true, true]);
        assert_eq!(finds("spotify:album:a"), [true, true, false]);
        assert_eq!(finds("spotify:artist:a"), [true, false, true]);
        assert_eq!(finds("spotify:show:a"), [true, false, false]);
    }
}
