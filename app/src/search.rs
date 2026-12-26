//! The search of Spotify's own desktop app, which finds more than songs. It
//! goes by the number of a query that Spotify has stored, so it may stop
//! working one day.

use anyhow::{Context, Result};
use serde::{
    Deserialize,
    de::{DeserializeOwned, IgnoredAny},
};
use serde_json::{Value, json};

use crate::model::{Album, Artist, Found, Playlist, Show};

pub const ADDRESS: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
/// Starts the name of a list of search results.
pub const SEARCH: &str = "search:";
const STORED_QUERY: &str = "dd4baf2c2759133c5422531bda654eadd8363589991778e0496abb8b9d9a40bc";
/// Of a cover id, in hexadecimal digits.
const COVER_ID_LENGTH: usize = 40;
const SMALL: u32 = 64;
const LARGE: u32 = 300;

pub fn is_search(list: &str) -> bool {
    list.starts_with(SEARCH)
}

pub fn request(text: &str, of_each: usize) -> Value {
    json!({
        "operationName": "searchDesktop",
        "variables": {
            "searchTerm": text,
            "offset": 0,
            "limit": of_each,
            "numberOfTopResults": 1,
            "includeArtistHasConcertsField": false,
            "includeAudiobooks": false,
            "includeAuthors": false,
            "includeEpisodeContentRatingsV2": false,
            "includeLocalConcertsField": false,
            "includePreReleases": false,
        },
        "extensions": {
            "persistedQuery": { "version": 1, "sha256Hash": STORED_QUERY },
        },
    })
}

pub fn read(answer: &[u8]) -> Result<Found> {
    let answer: Answer = serde_json::from_slice(answer).context("reading the search results")?;
    let results = answer
        .data
        .and_then(|data| data.results)
        .with_context(|| format!("Spotify did not search: {:?}", answer.errors))?;
    Ok(Found {
        artists: results.artists.known().map(Artist::from).collect(),
        albums: results.albums.known().map(Album::from).collect(),
        playlists: results.playlists.known().map(Playlist::from).collect(),
        shows: results.podcasts.known().map(Show::from).collect(),
    })
}

#[derive(Deserialize)]
struct Answer {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<Problem>,
}

#[derive(Debug, Deserialize)]
struct Problem {
    #[expect(dead_code, reason = "it is only logged")]
    message: String,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "searchV2")]
    results: Option<Results>,
}

#[derive(Deserialize)]
struct Results {
    artists: Items<FoundArtist>,
    #[serde(rename = "albumsV2")]
    albums: Items<FoundAlbum>,
    playlists: Items<FoundPlaylist>,
    podcasts: Items<FoundShow>,
}

#[derive(Deserialize)]
#[serde(bound = "T: DeserializeOwned")]
struct Items<T> {
    items: Vec<Item<T>>,
}

#[derive(Deserialize)]
#[serde(bound = "T: DeserializeOwned")]
struct Item<T> {
    data: Entry<T>,
}

/// Spotify leaves out everything about what is not available.
#[derive(Deserialize)]
#[serde(untagged, bound = "T: DeserializeOwned")]
enum Entry<T> {
    Known(T),
    Unavailable(IgnoredAny),
}

impl<T> Items<T> {
    fn known(self) -> impl Iterator<Item = T> {
        self.items.into_iter().filter_map(|item| match item.data {
            Entry::Known(entry) => Some(entry),
            Entry::Unavailable(_) => None,
        })
    }
}

#[derive(Deserialize)]
struct FoundArtist {
    uri: String,
    profile: Profile,
    visuals: Option<Visuals>,
}

#[derive(Deserialize)]
struct Profile {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Visuals {
    avatar_image: Option<Picture>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundAlbum {
    uri: String,
    name: String,
    artists: AlbumArtists,
    cover_art: Option<Picture>,
}

#[derive(Deserialize)]
struct AlbumArtists {
    items: Vec<AlbumArtist>,
}

#[derive(Deserialize)]
struct AlbumArtist {
    profile: Profile,
}

#[derive(Deserialize)]
struct FoundPlaylist {
    uri: String,
    name: String,
    images: Option<Pictures>,
    #[serde(rename = "ownerV2")]
    owner: Option<Item<Profile>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundShow {
    uri: String,
    name: String,
    publisher: Option<Profile>,
    cover_art: Option<Picture>,
}

#[derive(Deserialize)]
struct Pictures {
    items: Vec<Picture>,
}

/// In several sizes.
#[derive(Deserialize)]
struct Picture {
    sources: Vec<Source>,
}

#[derive(Deserialize)]
struct Source {
    url: String,
    height: Option<u32>,
}

impl Picture {
    /// The smallest that is at least `height` high, or else any.
    fn covers(&self, height: u32) -> Vec<String> {
        let large_enough = self
            .sources
            .iter()
            .filter(|source| source.height.is_some_and(|it| it >= height))
            .min_by_key(|source| source.height);
        let source = large_enough.or(self.sources.first());
        source.map_or_else(Vec::new, |source| covers_at(&source.url))
    }

    fn cover(&self, height: u32) -> Option<String> {
        self.covers(height).into_iter().next()
    }
}

/// The ids of a cover, or of the four in a collage. A picture that Spotify draws
/// itself has none, and goes by its address.
pub fn covers_at(url: &str) -> Vec<String> {
    let name = url.rsplit('/').next().unwrap_or(url);
    let is_ids = !name.is_empty()
        && name.len().is_multiple_of(COVER_ID_LENGTH)
        && name.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_ids {
        return vec![url.to_owned()];
    }
    name.as_bytes()
        .chunks(COVER_ID_LENGTH)
        .map(|id| String::from_utf8_lossy(id).into_owned())
        .collect()
}

impl From<FoundArtist> for Artist {
    fn from(artist: FoundArtist) -> Self {
        let picture = artist.visuals.and_then(|visuals| visuals.avatar_image);
        Self {
            uri: artist.uri,
            name: artist.profile.name,
            cover: picture.and_then(|picture| picture.cover(SMALL)),
        }
    }
}

impl From<FoundAlbum> for Album {
    fn from(album: FoundAlbum) -> Self {
        let artists = album.artists.items.into_iter();
        let artists: Vec<String> = artists.map(|artist| artist.profile.name).collect();
        let picture = album.cover_art.as_ref();
        Self {
            uri: album.uri,
            name: album.name,
            artists: artists.join(", "),
            cover: picture.and_then(|picture| picture.cover(SMALL)),
            large_cover: picture.and_then(|picture| picture.cover(LARGE)),
            ..Self::default()
        }
    }
}

impl From<FoundPlaylist> for Playlist {
    fn from(playlist: FoundPlaylist) -> Self {
        let owner = playlist.owner.and_then(|owner| match owner.data {
            Entry::Known(owner) => Some(owner.name),
            Entry::Unavailable(_) => None,
        });
        let pictures = playlist.images.map(|images| images.items);
        let picture = pictures.and_then(|pictures| pictures.into_iter().next());
        Self {
            uri: playlist.uri,
            name: playlist.name,
            covers: picture.map_or_else(Vec::new, |picture| picture.covers(SMALL)),
            owner: Some(owner.unwrap_or_default()),
            ..Self::default()
        }
    }
}

impl From<FoundShow> for Show {
    fn from(show: FoundShow) -> Self {
        let picture = show.cover_art.as_ref();
        let publisher = show.publisher.map(|publisher| publisher.name);
        Self {
            uri: show.uri,
            name: show.name,
            publisher: publisher.unwrap_or_default(),
            cover: picture.and_then(|picture| picture.cover(SMALL)),
            large_cover: picture.and_then(|picture| picture.cover(LARGE)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL_ID: &str = "ab67616d00004851387a29c90de3b2398c29c34f";
    const LARGE_ID: &str = "ab67616d00001e02387a29c90de3b2398c29c34f";

    fn picture(id: &str, height: Option<u32>) -> Value {
        json!({ "url": format!("https://i.scdn.co/image/{id}"), "height": height, "width": height })
    }

    fn found(artists: Value, albums: Value, playlists: Value) -> Found {
        let answer = json!({ "data": { "searchV2": {
            "artists": { "items": artists, "totalCount": 190 },
            "albumsV2": { "items": albums },
            "playlists": { "items": playlists },
            "podcasts": { "items": [
                { "data": { "__typename": "NotFound" } },
                { "data": {
                    "uri": "spotify:show:a",
                    "name": "Kind of a Show",
                    "publisher": { "name": "Ella" },
                    "coverArt": { "sources": [picture(LARGE_ID, Some(300)), picture(SMALL_ID, Some(64))] },
                } },
                { "data": { "uri": "spotify:show:b", "name": "Bare" } },
            ] },
            "tracksV2": { "items": [] },
        } } });
        read(answer.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn artists_albums_and_playlists_are_read_with_their_pictures() {
        let sizes = json!([picture(LARGE_ID, Some(300)), picture(SMALL_ID, Some(64))]);
        let found = found(
            json!([{ "data": {
                "uri": "spotify:artist:a",
                "profile": { "name": "Miles Davis" },
                "visuals": { "avatarImage": { "sources": sizes } },
            } }, { "data": {
                "uri": "spotify:artist:b",
                "profile": { "name": "Nobody" },
                "visuals": { "avatarImage": null },
            } }]),
            json!([{ "data": {
                "uri": "spotify:album:a",
                "name": "Kind Of Blue",
                "artists": { "items": [
                    { "profile": { "name": "Miles Davis" } },
                    { "profile": { "name": "Bill Evans" } },
                ] },
                "coverArt": { "sources": sizes },
            } }]),
            json!([{ "data": {
                "uri": "spotify:playlist:a",
                "name": "Jazz",
                "images": { "items": [{ "sources": [picture(LARGE_ID, None)] }] },
                "ownerV2": { "data": { "name": "Ella" } },
            } }]),
        );
        let small = Some(SMALL_ID.to_owned());
        assert_eq!(found.artists[0].name, "Miles Davis");
        assert_eq!(found.artists[0].cover, small);
        assert_eq!(found.artists[1].cover, None);
        assert_eq!(found.albums[0].artists, "Miles Davis, Bill Evans");
        assert_eq!(found.albums[0].cover, small);
        assert_eq!(found.albums[0].large_cover.as_deref(), Some(LARGE_ID));
        assert_eq!(found.playlists[0].covers, [LARGE_ID]);
        assert_eq!(found.playlists[0].owner.as_deref(), Some("Ella"));
        assert!(!found.playlists[0].editable);
    }

    #[test]
    fn podcasts_are_read_with_their_publishers() {
        let shows = found(json!([]), json!([]), json!([])).shows;
        assert_eq!(shows.len(), 2);
        assert_eq!(
            (shows[0].name.as_str(), shows[0].publisher.as_str()),
            ("Kind of a Show", "Ella")
        );
        assert_eq!(shows[0].cover.as_deref(), Some(SMALL_ID));
        assert_eq!(shows[0].large_cover.as_deref(), Some(LARGE_ID));
        assert_eq!((shows[1].publisher.as_str(), &shows[1].cover), ("", &None));
    }

    #[test]
    fn what_is_not_available_is_left_out() {
        let playlists = json!([
            { "data": { "__typename": "NotFound" } },
            { "data": { "uri": "spotify:playlist:a", "name": "Bare" } },
        ]);
        let found = found(json!([]), json!([]), playlists);
        assert_eq!(found.playlists.len(), 1);
        assert_eq!(found.playlists[0].name, "Bare");
        assert!(found.playlists[0].covers.is_empty());
    }

    #[test]
    fn a_picture_without_an_id_goes_by_its_address() {
        let drawn = "https://pickasso.spotifycdn.com/image/ab67c0de0000deef/dt/v1/img/x/en";
        assert_eq!(covers_at(drawn), [drawn]);
        for odd in [
            "",
            "https://i.scdn.co/image/",
            "https://i.scdn.co/image/abc",
        ] {
            assert_eq!(covers_at(odd), [odd]);
        }
        let ids: Vec<String> = ["1", "2", "3", "4"].map(|digit| digit.repeat(40)).into();
        let collage = format!("https://mosaic.scdn.co/640/{}", ids.concat());
        assert_eq!(covers_at(&collage), ids);
    }

    #[test]
    fn a_refused_search_says_why() {
        let refusal =
            br#"{"errors":[{"message":"PersistedQueryNotFound"}],"data":{"searchV2":null}}"#;
        let error = read(refusal).unwrap_err().to_string();
        assert!(error.contains("PersistedQueryNotFound"), "{error}");
        for broken in ["", "{}", "[]", r#"{"data":null}"#, "<html>"] {
            assert!(read(broken.as_bytes()).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn a_search_text_cannot_leave_its_place() {
        let text = "\"}, \\ \u{1F431} æøå";
        assert_eq!(request(text, 4)["variables"]["searchTerm"], text);
    }
}
