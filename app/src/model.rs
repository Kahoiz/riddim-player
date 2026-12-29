use std::fmt;

use serde::{Deserialize, Serialize};

use crate::spotify::is_episode;

/// Stands in for a playlist URI: Spotify keeps liked songs in the collection.
pub const LIKED_SONGS: &str = "liked-songs";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub uri: String,
    pub name: String,
    /// Its own picture, or covers of the first albums in it: four, or one.
    #[serde(default)]
    pub covers: Vec<String>,
    /// Changes when its songs do.
    #[serde(default)]
    pub revision: String,
    /// The user may add and remove songs.
    #[serde(default)]
    pub editable: bool,
    /// Who made it, unless it is among the playlists of the user.
    #[serde(default)]
    pub owner: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Album {
    pub uri: String,
    pub name: String,
    pub artists: String,
    /// Spotify's ids of the 64-pixel and the 300-pixel cover.
    pub cover: Option<String>,
    pub large_cover: Option<String>,
    /// These are not in albums saved before Riddim kept them.
    #[serde(default)]
    pub release: Release,
    #[serde(default)]
    pub released: Option<ReleaseDate>,
    #[serde(default)]
    pub is_one_song: bool,
}

/// A podcast.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Show {
    pub uri: String,
    pub name: String,
    pub publisher: String,
    /// Spotify's ids of the 64-pixel and the 300-pixel cover.
    pub cover: Option<String>,
    pub large_cover: Option<String>,
}

/// What can be saved besides songs.
#[derive(Clone, Debug, PartialEq)]
pub enum LibraryItem {
    Album(Album),
    Artist(Artist),
    Show(Show),
}

/// As exact as Spotify knows it. Of two that are as exact, the later is the
/// greater.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReleaseDate {
    Year(i32),
    Month(i32, u8),
    Day(i32, u8, u8),
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl ReleaseDate {
    /// Leaves out what cannot be.
    pub fn new(year: i32, month: i32, day: i32) -> Option<Self> {
        let within = |number: i32, last: u8| {
            let number = u8::try_from(number).ok()?;
            (1..=last).contains(&number).then_some(number)
        };
        if year <= 0 {
            return None;
        }
        Some(match (within(month, 12), within(day, 31)) {
            (Some(month), Some(day)) => Self::Day(year, month, day),
            (Some(month), None) => Self::Month(year, month),
            (None, _) => Self::Year(year),
        })
    }
}

impl fmt::Display for ReleaseDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = |month: u8| MONTHS[usize::from(month) - 1];
        match *self {
            Self::Year(year) => write!(formatter, "{year}"),
            Self::Month(year, month) => write!(formatter, "{} {year}", name(month)),
            Self::Day(year, month, day) => write!(formatter, "{day} {} {year}", name(month)),
        }
    }
}

/// In the order they are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Release {
    #[default]
    Album,
    Ep,
    Single,
}

impl Release {
    pub const ALL: [Self; 3] = [Self::Album, Self::Ep, Self::Single];

    /// Of several.
    pub fn name(self) -> &'static str {
        match self {
            Self::Album => "Albums",
            Self::Ep => "EPs",
            Self::Single => "Singles",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Artist {
    pub uri: String,
    pub name: String,
    /// Spotify's id of a small portrait.
    pub cover: Option<String>,
}

/// The Spotify account that is signed in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub name: String,
    pub username: String,
    pub plan: Option<String>,
    /// Two letters.
    pub country: Option<String>,
}

/// What a search or an artist's page leads to, besides songs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub playlists: Vec<Playlist>,
    pub shows: Vec<Show>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.artists.is_empty()
            && self.albums.is_empty()
            && self.playlists.is_empty()
            && self.shows.is_empty()
    }
}

/// Songs that can be opened: a playlist, an album, those of an artist, or the
/// episodes of a podcast.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub uri: String,
    pub name: String,
}

impl List {
    pub fn liked_songs() -> Self {
        Self {
            uri: LIKED_SONGS.to_owned(),
            name: "Liked Songs".to_owned(),
        }
    }
}

/// A song, or an episode of a podcast. That has its show for an artist, and the
/// day it came out for an album.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub uri: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub duration_ms: u64,
    /// Spotify's id of the 64-pixel cover.
    pub cover: Option<String>,
    /// `None` in lists saved before Riddim kept them.
    #[serde(default)]
    pub links: Option<Links>,
}

impl Track {
    pub fn is_on_album_of(&self, other: &Self) -> bool {
        match (&self.links, &other.links) {
            (Some(links), Some(others)) if links.album.uri.is_empty() => {
                links.artists == others.artists
            }
            (Some(links), Some(others)) => links.album.uri == others.album.uri,
            _ => self.album == other.album,
        }
    }

    /// A copy, with what only the player knows. The length of an episode depends
    /// on the adverts in it, while that of a song leaves out the crossfade at times.
    pub fn as_played(&self, played: Self) -> Self {
        // Soloist names a song only a moment after it began to play it, for
        // one that another device chose: what was known until then is less.
        if self.title.is_empty() && !played.title.is_empty() {
            return Self {
                uri: self.uri.clone(),
                cover: played.cover.clone().or(self.cover.clone()),
                ..played
            };
        }
        let is_song = !is_episode(&self.uri);
        let is_known = played.duration_ms == 0 || (is_song && self.duration_ms > 0);
        Self {
            links: self.links.clone().or(played.links),
            cover: self.cover.clone().or(played.cover),
            duration_ms: if is_known {
                self.duration_ms
            } else {
                played.duration_ms
            },
            ..self.clone()
        }
    }
}

/// Where the names on a song lead. A URI is empty when Spotify gives none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Links {
    pub artists: Vec<List>,
    pub album: List,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_that_was_known_without_its_name_takes_what_the_player_tells() {
        let nameless = Track {
            uri: "spotify:track:a".into(),
            ..Track::default()
        };
        let told = Track {
            uri: "spotify:track:a".into(),
            title: "Blue".into(),
            artists: "Somebody".into(),
            album: "Colours".into(),
            duration_ms: 1000,
            cover: Some("cover".into()),
            links: None,
        };
        assert_eq!(nameless.as_played(told.clone()), told);
        // And keeps a cover that only it knew.
        let with_cover = Track {
            cover: Some("own".into()),
            ..nameless.clone()
        };
        let without = Track {
            cover: None,
            ..told.clone()
        };
        assert_eq!(with_cover.as_played(without).cover.as_deref(), Some("own"));
        // One that is known by name stays as the library has it.
        let known = Track {
            title: "Blue (Remastered)".into(),
            cover: None,
            ..told.clone()
        };
        let shown = known.as_played(told.clone());
        assert_eq!(shown.title, "Blue (Remastered)");
        assert_eq!(
            shown.cover.as_deref(),
            Some("cover"),
            "with the cover it lacked"
        );
        // Nothing is lost when the player knows no more either.
        assert_eq!(nameless.as_played(nameless.clone()), nameless);
    }

    #[test]
    fn a_song_keeps_its_length_when_the_player_leaves_out_the_crossfade() {
        let lasts = |uri: &str, known: u64, played: u64| {
            let track = |duration_ms: u64| Track {
                uri: uri.into(),
                duration_ms,
                ..Track::default()
            };
            track(known).as_played(track(played)).duration_ms
        };
        assert_eq!(lasts("spotify:track:a", 275_932, 270_932), 275_932);
        assert_eq!(lasts("spotify:track:a", 0, 270_932), 270_932);
        assert_eq!(lasts("spotify:episode:a", 900_000, 960_000), 960_000);
        assert_eq!(lasts("spotify:episode:a", 900_000, 0), 900_000);
    }
}
