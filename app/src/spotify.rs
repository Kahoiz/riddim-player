//! The library, searches and playlist changes over a librespot session, without
//! the Web API.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use futures_util::{StreamExt, TryStreamExt, stream};
use http::{
    HeaderMap, HeaderValue, Method, Request,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE},
};
use librespot_core::{
    FileId, Session, SessionConfig, SpotifyId, authentication::Credentials, cache::Cache,
    error::ErrorKind,
};
use librespot_oauth::OAuthClientBuilder;
use librespot_protocol::{
    extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery},
    extension_kind::ExtensionKind,
    metadata::{self, image::Size},
    playlist4_external::{
        CreateListReply, Delta, Item, ListChanges, ListUpdateRequest, Op, SelectedListContent,
        op::Kind,
    },
};
use prost::Message as _;
use protobuf::{EnumOrUnknown, Message as _};
use tokio::{sync::Mutex, time::timeout};

use crate::{
    banner,
    crossfade::Crossfade,
    lyrics::Lyrics,
    model::{
        Account, Album, Artist, Found, LIKED_SONGS, Links, List, Playlist, Release, ReleaseDate,
        Show, Track,
    },
    playback_settings::DeviceDescriptor,
    quality::Quality,
    rootlist::{FolderChange, PLAYLIST, SpotifyFolder, folders_in},
    search,
};

/// Of a song in a playlist, or of a playlist among those of the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    uri: String,
    index: usize,
    /// In milliseconds since 1970, if Spotify knows.
    added_at: Option<i64>,
}

/// The songs of a playlist as Spotify has them.
pub struct PlaylistSongs {
    /// Another one after every change of the playlist.
    pub revision: Vec<u8>,
    pub songs: Vec<String>,
}

/// Of each artist's albums and of their singles, when looking for new releases.
const NEWEST_OF_AN_ARTIST: usize = 3;
const MOST_NEW_RELEASES: usize = 60;
mod connect;

const PLAYBACK_SETTINGS: &str =
    "/playback-settings/spotify.playbacksettings.PlaybackSettingsService";
const REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
const COLLECTION_CONTENT_TYPE: &str = "application/vnd.collection-v2.spotify.proto";
/// Holds both the liked songs and the saved albums.
const SAVED_SET: &str = "collection";
const FOLLOWED_ARTISTS_SET: &str = "artist";
const FOLLOWED_SHOWS_SET: &str = "show";
const SAVED_PAGE_SIZE: i32 = 300;
const LIST_PAGE_SIZE: usize = 500;
const PAGES_AT_ONCE: usize = 4;
/// Enough to find four albums among, unless one fills the start.
const SONGS_PER_COLLAGE: usize = 40;
const COVERS_PER_COLLAGE: usize = 4;
const DETAILS_PER_REQUEST: usize = 300;
/// How many artists, albums and playlists a search shows.
pub const FOUND_OF_EACH: usize = 4;
/// After this, a search does with what can be found out from the songs.
const LONGEST_SEARCH: Duration = Duration::from_secs(3);

// librespot 0.8 ships collection2v2.proto but does not compile it.
#[derive(Clone, PartialEq, prost::Message)]
struct PageRequest {
    #[prost(string, tag = "1")]
    username: String,
    #[prost(string, tag = "2")]
    set: String,
    #[prost(string, tag = "3")]
    pagination_token: String,
    #[prost(int32, tag = "4")]
    limit: i32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct CollectionItem {
    #[prost(string, tag = "1")]
    uri: String,
    #[prost(int64, tag = "2")]
    added_at: i64,
    #[prost(bool, tag = "3")]
    is_removed: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
struct PageResponse {
    #[prost(message, repeated, tag = "1")]
    items: Vec<CollectionItem>,
    #[prost(string, tag = "2")]
    next_page_token: String,
}

#[derive(Clone, PartialEq, prost::Message)]
struct WriteRequest {
    #[prost(string, tag = "1")]
    username: String,
    #[prost(string, tag = "2")]
    set: String,
    #[prost(message, repeated, tag = "3")]
    items: Vec<CollectionItem>,
    /// Another one for every change.
    #[prost(string, tag = "4")]
    client_update_id: String,
}

pub struct Spotify {
    cache: Cache,
    session: Mutex<Option<Session>>,
    connection: connect::Connection,
}

impl Spotify {
    pub fn new(directory: &Path) -> Result<Self> {
        let cache = Cache::new(Some(directory), None, None, None)?;
        Ok(Self {
            cache,
            session: Mutex::new(None),
            connection: connect::Connection::default(),
        })
    }

    pub fn needs_sign_in(&self) -> bool {
        self.cache.credentials().is_none()
    }

    /// The live session. Connects, or reconnects after a drop, when needed.
    async fn session(&self) -> Result<Session> {
        let mut current = self.session.lock().await;
        if let Some(session) = current.as_ref().filter(|session| !session.is_invalid()) {
            return Ok(session.clone());
        }
        let credentials = match self.cache.credentials() {
            Some(credentials) => credentials,
            None => sign_in().await?,
        };
        let session = Session::new(SessionConfig::default(), Some(self.cache.clone()));
        session
            .connect(credentials, true)
            .await
            .context("connecting to Spotify")?;
        *current = Some(session.clone());
        Ok(session)
    }

    pub async fn account(&self) -> Result<Account> {
        let session = self.session().await?;
        let username = session.username();
        let profile = session
            .spclient()
            .get_user_profile(&username, Some(0), Some(0))
            .await;
        let name = match profile {
            Ok(profile) => display_name(&profile),
            Err(error) => {
                log::warn!("reading the profile: {error}");
                None
            }
        };
        // Spotify sends these by itself, soon after connecting.
        let plan = session.get_user_attribute("type");
        let country = Some(session.country()).filter(|country| !country.is_empty());
        Ok(Account {
            name: name.unwrap_or_else(|| username.clone()),
            username,
            plan: plan.map(|plan| capitalized(&plan)),
            country,
        })
    }

    /// With the folders of Spotify's own apps.
    pub async fn playlists(&self) -> Result<(Vec<Playlist>, Vec<SpotifyFolder>)> {
        let session = self.session().await?;
        let mut playlists = Vec::new();
        let mut uris = Vec::new();
        loop {
            let body = session
                .spclient()
                .get_rootlist(uris.len(), Some(LIST_PAGE_SIZE))
                .await
                .context("reading your playlists")?;
            let page = SelectedListContent::parse_from_bytes(&body)?;
            playlists.extend(playlists_in(&page));
            let items = &page.contents.items;
            uris.extend(items.iter().map(|item| item.uri().to_owned()));
            if items.is_empty() || uris.len() >= page.length() as usize {
                return Ok((playlists, folders_in(&uris)));
            }
        }
    }

    pub async fn songs(&self, list: &str) -> Result<Vec<String>> {
        if list == LIKED_SONGS {
            return self.saved(SAVED_SET, is_track).await;
        }
        if is_artist(list) {
            return popular_songs(&self.artist(list).await?);
        }
        if is_show(list) {
            return episodes_of(&self.show(list).await?);
        }
        if !is_album(list) {
            return self.playlist_songs(list).await;
        }
        let uris = [list.to_owned()];
        let details = self.details(&uris, ExtensionKind::ALBUM_V4).await?;
        let album = details
            .get(list)
            .with_context(|| format!("Spotify has no details for {list}"))?;
        album_songs(album)
    }

    /// Covers for playlists that have no picture of their own.
    pub async fn collages(&self, playlists: &[String]) -> Result<HashMap<String, Vec<String>>> {
        let mut songs = HashMap::new();
        for playlist in playlists {
            let endpoint = playlist_endpoint(playlist)?;
            let mut start = self.playlist_page(&endpoint, 0, SONGS_PER_COLLAGE).await?;
            songs.insert(playlist.clone(), songs_among(take_items(&mut start)));
        }
        let mut all: Vec<String> = songs.values().flatten().cloned().collect();
        keep_first(&mut all);
        let tracks = self.tracks(&all).await?;
        Ok(songs
            .into_iter()
            .map(|(playlist, songs)| {
                let songs = songs.iter().filter_map(|uri| tracks.get(uri));
                (playlist, collage(songs))
            })
            .collect())
    }

    pub async fn saved_albums(&self) -> Result<Vec<String>> {
        self.saved(SAVED_SET, is_album).await
    }

    pub async fn followed_shows(&self) -> Result<Vec<String>> {
        self.saved(FOLLOWED_SHOWS_SET, is_show).await
    }

    pub async fn followed_artists(&self) -> Result<Vec<String>> {
        self.saved(FOLLOWED_ARTISTS_SET, is_artist).await
    }

    async fn show(&self, uri: &str) -> Result<metadata::Show> {
        let uris = [uri.to_owned()];
        let mut details = self.details(&uris, ExtensionKind::SHOW_V4).await?;
        details
            .remove(uri)
            .with_context(|| format!("Spotify has no details for {uri}"))
    }

    pub async fn shows(&self, uris: &[String]) -> Result<HashMap<String, Show>> {
        let details = self.details(uris, ExtensionKind::SHOW_V4).await?;
        Ok(details
            .into_iter()
            .map(|(uri, details)| (uri.clone(), show(uri, &details)))
            .collect())
    }

    async fn artist(&self, uri: &str) -> Result<metadata::Artist> {
        let uris = [uri.to_owned()];
        let mut details = self.details(&uris, ExtensionKind::ARTIST_V4).await?;
        details
            .remove(uri)
            .with_context(|| format!("Spotify has no details for {uri}"))
    }

    pub async fn portrayed(&self, uri: &str) -> Result<Artist> {
        let details = self.artist(uri).await?;
        Ok(artist(uri.to_owned(), &details))
    }

    pub async fn artists(&self, uris: &[String]) -> Result<HashMap<String, Artist>> {
        let details = self.details(uris, ExtensionKind::ARTIST_V4).await?;
        Ok(details
            .into_iter()
            .map(|(uri, details)| (uri.clone(), artist(uri, &details)))
            .collect())
    }

    /// Albums first, then singles.
    pub async fn albums_by(&self, artist: &str) -> Result<Vec<Album>> {
        let uris = releases(&self.artist(artist).await?)?;
        let mut albums = self.albums(&uris).await?;
        Ok(uris.iter().filter_map(|uri| albums.remove(uri)).collect())
    }

    /// What these artists released last, newest first: albums, EPs and singles.
    pub async fn new_releases(&self, artists: &[String]) -> Result<Vec<Album>> {
        let artists: HashMap<String, metadata::Artist> =
            self.details(artists, ExtensionKind::ARTIST_V4).await?;
        let mut uris = Vec::new();
        for artist in artists.values() {
            uris.extend(newest_releases(artist)?);
        }
        uris.sort();
        uris.dedup();
        let albums = self.albums(&uris).await?;
        Ok(newest_first(albums.into_values().collect()))
    }

    /// The popular ones first, then those of each release.
    pub async fn songs_by(&self, artist: &str) -> Result<Vec<Track>> {
        let artist = self.artist(artist).await?;
        let mut uris = popular_songs(&artist)?;
        let releases = releases(&artist)?;
        let albums = self.details(&releases, ExtensionKind::ALBUM_V4).await?;
        for album in releases.iter().filter_map(|uri| albums.get(uri)) {
            uris.extend(album_songs(album)?);
        }
        keep_first(&mut uris);
        let mut details = self.details(&uris, ExtensionKind::TRACK_V4).await?;
        let songs = uris.iter().filter_map(|uri| details.remove_entry(uri));
        Ok(each_recording(songs)
            .map(|(uri, details)| track(uri, &details))
            .collect())
    }

    /// When only the songs can be found, the artists and albums are those the
    /// songs are from.
    pub async fn search(&self, query: &str) -> Result<(Vec<Track>, Found)> {
        let (songs, found) = tokio::join!(
            self.songs_named(query),
            timeout(LONGEST_SEARCH, self.found_named(query)),
        );
        let songs = songs?;
        let found = match found.context("it took too long").flatten() {
            Ok(found) => found,
            Err(error) => {
                log::warn!("searching for more than songs: {error:#}");
                Found {
                    artists: self.artists_of(&songs).await?,
                    albums: albums_of(&songs)?,
                    ..Found::default()
                }
            }
        };
        let tracks = songs
            .into_iter()
            .map(|(uri, details)| track(uri, &details))
            .collect();
        Ok((tracks, found))
    }

    async fn artists_of(&self, songs: &[(String, metadata::Track)]) -> Result<Vec<Artist>> {
        let mut artists = Vec::new();
        for artist in songs.iter().flat_map(|(_, song)| &song.artist) {
            artists.push((uri_of("artist", artist.gid())?, artist));
        }
        let artists = most_frequent(artists);
        let uris: Vec<String> = artists.iter().map(|(uri, _)| uri.clone()).collect();
        let details: HashMap<String, metadata::Artist> =
            self.details(&uris, ExtensionKind::ARTIST_V4).await?;
        Ok(artists
            .into_iter()
            .map(|(uri, artist)| Artist {
                name: artist.name().to_owned(),
                cover: details.get(&uri).and_then(portrait),
                uri,
            })
            .collect())
    }

    async fn songs_named(&self, query: &str) -> Result<Vec<(String, metadata::Track)>> {
        let uris = self.search_songs(query).await?;
        let mut details: HashMap<String, metadata::Track> =
            self.details(&uris, ExtensionKind::TRACK_V4).await?;
        Ok(uris
            .into_iter()
            .filter_map(|uri| details.remove_entry(&uri))
            .collect())
    }

    async fn found_named(&self, query: &str) -> Result<Found> {
        let request = search::request(query, FOUND_OF_EACH);
        search::read(&self.ask_as_app(&request).await?)
    }

    /// A picture for the top of the artist's page. A portrait will do.
    pub async fn banner(&self, artist: &str) -> Result<Option<String>> {
        let answer = self.ask_as_app(&banner::request(artist)).await;
        match answer.and_then(|answer| banner::read(&answer)) {
            Ok(Some(banner)) => return Ok(Some(banner)),
            Ok(None) => {}
            Err(error) => log::warn!("{artist} has no banner: {error:#}"),
        }
        Ok(large_portrait(&self.artist(artist).await?))
    }

    /// With a query that Spotify has stored for its own apps.
    async fn ask_as_app(&self, query: &serde_json::Value) -> Result<Vec<u8>> {
        let session = self.session().await?;
        let body = serde_json::to_vec(query)?;
        post(&session, search::ADDRESS, "application/json", body).await
    }

    pub async fn crossfade(&self) -> Result<Crossfade> {
        let session = self.session().await?;
        let request = Crossfade::request(session.device_id(), &session.client_id());
        let answer = playback_settings(&session, "GetSettings", request).await;
        Crossfade::read(&answer.context("asking for the crossfade")?)
    }

    /// For everything that plays with this account.
    pub async fn set_crossfade(&self, crossfade: Crossfade) -> Result<()> {
        let session = self.session().await?;
        let change = crossfade.change();
        let answer = playback_settings(&session, "WriteUserSettingValue", change).await;
        answer.context("changing the crossfade")?;
        Ok(())
    }

    /// Of the device Spotify knows by `device_id`.
    /// `this` is Riddim's own player, if it has one that Spotify knows.
    pub async fn devices(&self, this: Option<&str>) -> Result<Vec<crate::devices::Device>> {
        connect::devices(&self.session().await?, &self.connection, this).await
    }

    pub async fn play_on(&self, device: &str) -> Result<()> {
        connect::play_on(&self.session().await?, device).await
    }

    /// Of podcasts.
    pub async fn speed(&self) -> Result<f32> {
        let session = self.session().await?;
        let request = crate::speed::request();
        let answer = playback_settings(&session, "GetAllStoredContentValues", request).await;
        crate::speed::read(&answer.context("asking for the speed")?)
    }

    pub async fn set_speed(&self, speed: f32) -> Result<()> {
        let session = self.session().await?;
        let change = crate::speed::change(speed);
        let answer = playback_settings(&session, "WriteContentValue", change).await;
        answer.context("changing the speed")?;
        Ok(())
    }

    pub async fn quality(&self, device_id: &str) -> Result<Quality> {
        let session = self.session().await?;
        let device = DeviceDescriptor::new(device_id, &session.client_id());
        let request = Quality::request(device);
        let answer = playback_settings(&session, "GetSettings", request).await;
        Quality::read(&answer.context("asking for the quality")?)
    }

    pub async fn set_quality(&self, device_id: &str, quality: Quality) -> Result<()> {
        let session = self.session().await?;
        let device = DeviceDescriptor::new(device_id, &session.client_id());
        let change = quality.change(device);
        let answer = playback_settings(&session, "WriteDeviceValue", change).await;
        answer.context("changing the quality")?;
        Ok(())
    }

    async fn search_songs(&self, query: &str) -> Result<Vec<String>> {
        let session = self.session().await?;
        let context = session
            .spclient()
            .get_context(&search_uri(query))
            .await
            .with_context(|| format!("searching for {query:?}"))?;
        let mut songs: Vec<String> = context
            .pages
            .into_iter()
            .flat_map(|page| page.tracks)
            .filter_map(|track| track.uri)
            .filter(|uri| is_track(uri))
            .collect();
        keep_first(&mut songs);
        Ok(songs)
    }

    /// Newest first.
    async fn saved(&self, set: &str, wanted: fn(&str) -> bool) -> Result<Vec<String>> {
        let session = self.session().await?;
        let mut items = Vec::new();
        let mut pagination_token = String::new();
        loop {
            let request = PageRequest {
                username: session.username(),
                set: set.into(),
                pagination_token,
                limit: SAVED_PAGE_SIZE,
            };
            let body = session
                .spclient()
                .request(
                    &Method::POST,
                    "/collection/v2/paging",
                    Some(collection_headers()),
                    Some(&request.encode_to_vec()),
                )
                .await
                .context("reading your saved music")?;
            let page = PageResponse::decode(body)?;
            items.extend(page.items.into_iter().filter(|item| wanted(&item.uri)));
            if page.next_page_token.is_empty() {
                break;
            }
            pagination_token = page.next_page_token;
        }
        items.sort_by_key(|item| std::cmp::Reverse(item.added_at));
        Ok(items.into_iter().map(|item| item.uri).collect())
    }

    /// A song, an album or a podcast.
    pub async fn set_saved(&self, uri: &str, saved: bool) -> Result<()> {
        let session = self.session().await?;
        let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH)?;
        let request = WriteRequest {
            username: session.username(),
            set: set_with(uri).into(),
            items: vec![CollectionItem {
                uri: uri.to_owned(),
                added_at: since_1970.as_secs().try_into()?,
                is_removed: !saved,
            }],
            client_update_id: format!("{:016x}", fastrand::u64(..)),
        };
        session
            .spclient()
            .request(
                &Method::POST,
                "/collection/v2/write",
                Some(collection_headers()),
                Some(&request.encode_to_vec()),
            )
            .await
            .context("changing what you saved")?;
        Ok(())
    }

    async fn playlist_songs(&self, uri: &str) -> Result<Vec<String>> {
        Ok(songs_among(self.playlist_items(uri).await?))
    }

    /// `None` while the playlist is as it was at the `known` revision, which
    /// takes one request to find out, however long it is.
    pub async fn playlist_songs_since(
        &self,
        uri: &str,
        known: Option<&[u8]>,
    ) -> Result<Option<PlaylistSongs>> {
        let endpoint = playlist_endpoint(uri)?;
        let start = self.playlist_page(&endpoint, 0, LIST_PAGE_SIZE).await?;
        if known == Some(start.revision()) {
            return Ok(None);
        }
        let revision = start.revision().to_vec();
        let items = self.with_rest_of_playlist(&endpoint, start).await?;
        Ok(Some(PlaylistSongs {
            revision,
            songs: songs_among(items),
        }))
    }

    async fn playlist_items(&self, uri: &str) -> Result<Vec<Item>> {
        let endpoint = playlist_endpoint(uri)?;
        let start = self.playlist_page(&endpoint, 0, LIST_PAGE_SIZE).await?;
        self.with_rest_of_playlist(&endpoint, start).await
    }

    async fn playlist_page(
        &self,
        endpoint: &str,
        from: usize,
        length: usize,
    ) -> Result<SelectedListContent> {
        let session = self.session().await?;
        let page = format!("{endpoint}?from={from}&length={length}");
        let body = session
            .spclient()
            .request(&Method::GET, &page, None, None)
            .await
            .context("reading the playlist")?;
        Ok(SelectedListContent::parse_from_bytes(&body)?)
    }

    /// The first page tells how long the playlist is, so the others are asked
    /// for a few at a time.
    async fn with_rest_of_playlist(
        &self,
        endpoint: &str,
        mut start: SelectedListContent,
    ) -> Result<Vec<Item>> {
        let length = start.length() as usize;
        let mut items = take_items(&mut start);
        // As many as Spotify gave, which may be fewer than were asked for.
        let page_size = items.len();
        if page_size == 0 {
            return Ok(items);
        }
        let pages = stream::iter((page_size..length).step_by(page_size))
            .map(|from| self.playlist_page(endpoint, from, page_size))
            .buffered(PAGES_AT_ONCE);
        let pages: Vec<SelectedListContent> = pages.try_collect().await?;
        for mut page in pages {
            items.extend(take_items(&mut page));
        }
        Ok(items)
    }

    /// Puts a new playlist, with `songs` in it, first among the user's own.
    pub async fn create_playlist(&self, name: &str, songs: &[String]) -> Result<()> {
        let session = self.session().await?;
        let mut request = ListUpdateRequest::new();
        let attributes = request.attributes.mut_or_insert_default();
        attributes.set_name(name.to_owned());
        let body = session
            .spclient()
            .request_with_protobuf(&Method::POST, "/playlist/v2/playlist", None, &request)
            .await
            .context("creating the playlist")?;
        let created = CreateListReply::parse_from_bytes(&body)?;

        // Spotify demands a name above, but does not use it.
        let mut changes = vec![rename(name)];
        if !songs.is_empty() {
            changes.push(add_last(songs));
        }
        let endpoint = playlist_endpoint(created.uri())?;
        self.change(&endpoint, created.revision(), changes)
            .await
            .context("naming the new playlist")?;

        // Last, so that a playlist that failed halfway is never listed.
        self.change_playlists(|_| vec![add_first(created.uri())])
            .await
            .context("adding the new playlist to your playlists")
    }

    /// Spotify's own apps delete a playlist the same way: it still exists, but is
    /// no longer among those of the user. Gives where they were.
    pub async fn delete_playlists(&self, playlists: &[String]) -> Result<Vec<Place>> {
        let (items, _) = self.all_playlist_items().await?;
        let places = places_of(playlists, &items);
        self.change_playlists(|_| playlists.iter().map(|uri| remove(uri)).collect())
            .await
            .context("deleting playlists")?;
        Ok(places)
    }

    pub async fn restore_playlists(&self, places: &[Place]) -> Result<()> {
        self.change_playlists(|length| put_back(places, length))
            .await
            .context("putting playlists back")
    }

    /// Everything in one change of the list as it was just read.
    pub async fn change_folders(&self, change: &FolderChange) -> Result<()> {
        let (items, revision) = self.all_playlist_items().await?;
        let mut list: Vec<String> = items.iter().map(|item| item.uri().to_owned()).collect();
        let moved = change.apply(&mut list);
        if moved.is_empty() {
            return Ok(());
        }
        let endpoint = self.playlists_endpoint().await?;
        self.change(&endpoint, &revision, rearrange(&items, &list, &moved))
            .await
            .context("changing a folder")
    }

    async fn playlists_endpoint(&self) -> Result<String> {
        let username = self.session().await?.username();
        Ok(format!("/playlist/v2/user/{username}/rootlist"))
    }

    /// With the marks of the folders, which count for the places. Also gives the
    /// revision they are from.
    async fn all_playlist_items(&self) -> Result<(Vec<Item>, Vec<u8>)> {
        let session = self.session().await?;
        let mut items = Vec::new();
        let mut revision = None;
        loop {
            let body = session
                .spclient()
                .get_rootlist(items.len(), Some(LIST_PAGE_SIZE))
                .await
                .context("reading your playlists")?;
            let mut page = SelectedListContent::parse_from_bytes(&body)?;
            let is_same = *revision.get_or_insert(page.revision().to_vec()) == page.revision();
            ensure!(is_same, "the playlists changed while they were read");
            let added = std::mem::take(&mut page.contents.mut_or_insert_default().items);
            let is_last = added.is_empty();
            items.extend(added);
            if is_last || items.len() >= page.length() as usize {
                return Ok((items, page.revision().to_vec()));
            }
        }
    }

    /// `changes` gets the length of the list of playlists.
    async fn change_playlists(&self, changes: impl FnOnce(usize) -> Vec<Op>) -> Result<()> {
        let session = self.session().await?;
        let body = session.spclient().get_rootlist(0, Some(1)).await?;
        let list = SelectedListContent::parse_from_bytes(&body)?;
        let endpoint = self.playlists_endpoint().await?;
        let changes = changes(list.length() as usize);
        self.change(&endpoint, list.revision(), changes).await
    }

    /// At its end, in this order.
    pub async fn add_songs(&self, playlist: &str, songs: &[String]) -> Result<()> {
        self.change_playlist(playlist, |_| vec![add_last(songs)])
            .await
            .context("adding the songs to the playlist")
    }

    /// Every copy of each, in one change however many they are. Gives where
    /// each was once those before it were gone.
    pub async fn remove_songs(&self, playlist: &str, songs: &[String]) -> Result<Vec<Vec<Place>>> {
        let places = places_one_by_one(songs, self.playlist_items(playlist).await?);
        // Spotify refuses the whole change for one song that is not there.
        let there = songs
            .iter()
            .zip(&places)
            .filter(|(_, places)| !places.is_empty());
        let changes: Vec<Op> = there.map(|(song, _)| remove(song)).collect();
        if !changes.is_empty() {
            self.change_playlist(playlist, |_| changes)
                .await
                .context("removing the songs from the playlist")?;
        }
        Ok(places)
    }

    /// In one change. The song that was removed last is first.
    pub async fn put_back(&self, playlist: &str, songs: &[Vec<Place>]) -> Result<()> {
        self.change_playlist(playlist, |length| put_all_back(songs, length))
            .await
            .context("putting the songs back in the playlist")
    }

    /// `changes` gets the length of the playlist.
    async fn change_playlist(
        &self,
        uri: &str,
        changes: impl FnOnce(usize) -> Vec<Op>,
    ) -> Result<()> {
        let session = self.session().await?;
        let endpoint = playlist_endpoint(uri)?;
        let body = session
            .spclient()
            .request(
                &Method::GET,
                &format!("{endpoint}?from=0&length=1"),
                None,
                None,
            )
            .await?;
        let playlist = SelectedListContent::parse_from_bytes(&body)?;
        let changes = changes(playlist.length() as usize);
        self.change(&endpoint, playlist.revision(), changes).await
    }

    async fn change(&self, endpoint: &str, revision: &[u8], ops: Vec<Op>) -> Result<()> {
        let session = self.session().await?;
        let changes = ListChanges {
            base_revision: Some(revision.to_vec()),
            deltas: vec![Delta {
                ops,
                ..Default::default()
            }],
            ..Default::default()
        };
        session
            .spclient()
            .request_with_protobuf(
                &Method::POST,
                &format!("{endpoint}/changes"),
                None,
                &changes,
            )
            .await?;
        Ok(())
    }

    /// Songs, or episodes.
    pub async fn tracks(&self, uris: &[String]) -> Result<HashMap<String, Track>> {
        let (episodes, songs): (Vec<_>, Vec<_>) =
            uris.iter().cloned().partition(|uri| is_episode(uri));
        let songs = self.details(&songs, ExtensionKind::TRACK_V4).await?;
        let episodes = self.details(&episodes, ExtensionKind::EPISODE_V4).await?;
        let songs = songs
            .into_iter()
            .map(|(uri, details)| (uri.clone(), track(uri, &details)));
        let episodes = episodes
            .into_iter()
            .map(|(uri, details)| (uri.clone(), episode(uri, &details)));
        Ok(songs.chain(episodes).collect())
    }

    pub async fn albums(&self, uris: &[String]) -> Result<HashMap<String, Album>> {
        let details = self.details(uris, ExtensionKind::ALBUM_V4).await?;
        Ok(details
            .into_iter()
            .map(|(uri, details)| (uri.clone(), album(uri, &details)))
            .collect())
    }

    /// What Spotify knows of `uris`, many to a request.
    async fn details<M: protobuf::Message>(
        &self,
        uris: &[String],
        kind: ExtensionKind,
    ) -> Result<HashMap<String, M>> {
        let session = self.session().await?;
        let mut details = HashMap::with_capacity(uris.len());
        for chunk in uris.chunks(DETAILS_PER_REQUEST) {
            let response = session
                .spclient()
                .get_extended_metadata(details_request(chunk, kind))
                .await
                .context("reading song details")?;
            for data in response
                .extended_metadata
                .into_iter()
                .flat_map(|array| array.extension_data)
            {
                let Some(payload) = data.extension_data.into_option() else {
                    log::warn!("Spotify has no details for {}", data.entity_uri);
                    continue;
                };
                details.insert(data.entity_uri, M::parse_from_bytes(&payload.value)?);
            }
        }
        Ok(details)
    }

    /// None if Spotify has none for the song.
    pub async fn lyrics(&self, song: &str) -> Result<Option<Lyrics>> {
        let Some(id) = song.strip_prefix("spotify:track:") else {
            return Ok(None);
        };
        let id = SpotifyId::from_base62(id)?;
        let session = self.session().await?;
        match session.spclient().get_lyrics(&id).await {
            Ok(answer) => Lyrics::read(&answer),
            Err(error) if error.kind == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn cover(&self, id: &str) -> Result<Vec<u8>> {
        let session = self.session().await?;
        let file = file_id(id).with_context(|| format!("{id} is not a cover id"))?;
        let image = session.spclient().get_image(&file).await?;
        Ok(image.to_vec())
    }

    /// Asks without telling who the user is.
    pub async fn picture(&self, url: &str) -> Result<Vec<u8>> {
        let session = self.session().await?;
        let image = session.spclient().request_url(url).await?;
        Ok(image.to_vec())
    }
}

async fn playback_settings(session: &Session, method: &str, body: Vec<u8>) -> Result<Vec<u8>> {
    let server = session.spclient().base_url().await?;
    let address = format!("{server}{PLAYBACK_SETTINGS}/{method}");
    post(session, &address, "application/x-protobuf", body).await
}

/// Without what librespot adds to an address, which not every service takes.
async fn post(
    session: &Session,
    address: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Result<Vec<u8>> {
    let token = session.login5().auth_token().await?;
    let request = Request::post(address)
        .header(AUTHORIZATION, format!("Bearer {}", token.access_token))
        .header("client-token", session.spclient().client_token().await?)
        .header(CONTENT_TYPE, content_type)
        .body(body.into())?;
    let answer = session.http_client().request_body(request).await?;
    Ok(answer.to_vec())
}

async fn sign_in() -> Result<Credentials> {
    let client_id = SessionConfig::default().client_id;
    let token = OAuthClientBuilder::new(&client_id, REDIRECT_URI, vec!["streaming"])
        .open_in_browser()
        .with_custom_message("Signed in. You can close this tab.")
        .build()?
        .get_access_token_async()
        .await
        .context("signing in to Spotify")?;
    Ok(Credentials::with_access_token(token.access_token))
}

fn playlists_in(page: &SelectedListContent) -> Vec<Playlist> {
    page.contents
        .items
        .iter()
        .zip(&page.contents.meta_items)
        .filter(|(item, _)| item.uri().starts_with(PLAYLIST))
        .map(|(item, details)| Playlist {
            uri: item.uri().to_owned(),
            name: details.attributes.name().to_owned(),
            covers: Vec::from_iter(details.attributes.picture.as_deref().map(hex)),
            revision: hex(details.revision()),
            editable: details.capabilities.can_edit_items(),
            owner: None,
        })
        .filter(|playlist| !playlist.name.is_empty())
        .collect()
}

fn take_items(page: &mut SelectedListContent) -> Vec<Item> {
    std::mem::take(&mut page.contents.mut_or_insert_default().items)
}

/// A playlist can hold episodes and files of the user too.
fn songs_among(items: Vec<Item>) -> Vec<String> {
    let uris = items.into_iter().map(|mut item| item.take_uri());
    uris.filter(|uri| is_track(uri)).collect()
}

fn playlist_endpoint(uri: &str) -> Result<String> {
    let id = uri.rsplit(':').next().unwrap_or(uri);
    SpotifyId::from_base62(id).with_context(|| format!("{uri} is not a playlist"))?;
    Ok(format!("/playlist/v2/playlist/{id}"))
}

fn rename(name: &str) -> Op {
    let mut op = Op::new();
    op.set_kind(Kind::UPDATE_LIST_ATTRIBUTES);
    let update = op.update_list_attributes.mut_or_insert_default();
    let attributes = update.new_attributes.mut_or_insert_default();
    let values = attributes.values.mut_or_insert_default();
    values.set_name(name.to_owned());
    op
}

fn add_last(songs: &[String]) -> Op {
    let mut op = Op::new();
    op.set_kind(Kind::ADD);
    let add = op.add.mut_or_insert_default();
    add.set_add_last(true);
    add.items = songs.iter().map(|song| new_item(song)).collect();
    op
}

fn add_first(playlist: &str) -> Op {
    let mut op = Op::new();
    op.set_kind(Kind::ADD);
    let add = op.add.mut_or_insert_default();
    add.set_add_first(true);
    add.items = vec![new_item(playlist)];
    op
}

/// In order.
fn places_of(uris: &[String], items: &[Item]) -> Vec<Place> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| uris.iter().any(|uri| uri == item.uri()))
        .map(|(index, item)| Place {
            uri: item.uri().to_owned(),
            index,
            added_at: item.attributes.timestamp,
        })
        .collect()
}

/// As if they were removed one after the other, so that they can be put back
/// one after the other, the last first.
fn places_one_by_one(songs: &[String], mut items: Vec<Item>) -> Vec<Vec<Place>> {
    let one = |song: &String| {
        let places = places_of(std::slice::from_ref(song), &items);
        if !places.is_empty() {
            items.retain(|item| item.uri() != song);
        }
        places
    };
    songs.iter().map(one).collect()
}

/// The list is longer by each song that is back.
fn put_all_back(songs: &[Vec<Place>], length: usize) -> Vec<Op> {
    let mut back = 0;
    let mut changes = Vec::new();
    for places in songs {
        changes.extend(put_back(places, length + back));
        back += places.len();
    }
    changes
}

/// `length` is that of the list now, which may have changed meanwhile.
fn put_back(places: &[Place], length: usize) -> Vec<Op> {
    let put_back = |(earlier, place): (usize, &Place)| {
        let index = place.index.min(length + earlier);
        let mut op = Op::new();
        op.set_kind(Kind::ADD);
        let add = op.add.mut_or_insert_default();
        add.set_from_index(i32::try_from(index).unwrap_or(i32::MAX));
        let mut item = new_item(&place.uri);
        if let Some(added_at) = place.added_at {
            item.attributes
                .mut_or_insert_default()
                .set_timestamp(added_at);
        }
        add.items = vec![item];
        op
    };
    places.iter().enumerate().map(put_back).collect()
}

/// Makes `list` of `items`, by taking out what is `moved` and putting it where it
/// is to be.
fn rearrange(items: &[Item], list: &[String], moved: &[String]) -> Vec<Op> {
    let known = places_of(moved, items);
    let added_at = |uri: &String| known.iter().find(|place| place.uri == *uri)?.added_at;
    let places: Vec<Place> = list
        .iter()
        .enumerate()
        .filter(|(_, uri)| moved.contains(uri))
        .map(|(index, uri)| Place {
            uri: uri.clone(),
            index,
            added_at: added_at(uri),
        })
        .collect();
    let removed = known.iter().map(|place| remove(&place.uri));
    removed
        .chain(put_back(&places, list.len() - places.len()))
        .collect()
}

fn remove(uri: &str) -> Op {
    let mut op = Op::new();
    op.set_kind(Kind::REM);
    let remove = op.rem.mut_or_insert_default();
    remove.set_items_as_key(true);
    remove.items = vec![item(uri)];
    op
}

fn item(uri: &str) -> Item {
    let mut item = Item::new();
    item.set_uri(uri.to_owned());
    item
}

/// With the time, which Spotify's own apps show as "Date added".
fn new_item(uri: &str) -> Item {
    let mut item = item(uri);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let now = i64::try_from(now.as_millis()).unwrap_or_default();
    item.attributes.mut_or_insert_default().set_timestamp(now);
    item
}

fn details_request(uris: &[String], kind: ExtensionKind) -> BatchedEntityRequest {
    BatchedEntityRequest {
        entity_request: uris
            .iter()
            .map(|uri| EntityRequest {
                entity_uri: uri.clone(),
                query: vec![ExtensionQuery {
                    extension_kind: EnumOrUnknown::new(kind),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn track(uri: String, details: &metadata::Track) -> Track {
    Track {
        uri,
        title: details.name().to_owned(),
        artists: names(&details.artist),
        album: details.album.name().to_owned(),
        duration_ms: details.duration().try_into().unwrap_or_default(),
        cover: cover(&details.album, Size::SMALL),
        links: Some(links(details)),
    }
}

fn episode(uri: String, details: &metadata::Episode) -> Track {
    let show = List {
        uri: uri_of("show", details.show.gid()).unwrap_or_default(),
        name: details.show.name().to_owned(),
    };
    let published = &details.publish_time;
    let published = ReleaseDate::new(published.year(), published.month(), published.day());
    let published = List {
        // It leads nowhere.
        uri: String::new(),
        name: published.map_or_else(String::new, |date| date.to_string()),
    };
    Track {
        uri,
        title: details.name().to_owned(),
        artists: show.name.clone(),
        album: published.name.clone(),
        duration_ms: details.duration().try_into().unwrap_or_default(),
        cover: image(&details.cover_image.image, Size::SMALL),
        links: Some(Links {
            artists: vec![show],
            album: published,
        }),
    }
}

fn show(uri: String, details: &metadata::Show) -> Show {
    let images = &details.cover_image.image;
    Show {
        uri,
        name: details.name().to_owned(),
        publisher: details.publisher().to_owned(),
        cover: image(images, Size::SMALL),
        large_cover: image(images, Size::DEFAULT),
    }
}

/// The newest first, as Spotify has them.
fn episodes_of(show: &metadata::Show) -> Result<Vec<String>> {
    let episodes = show.episode.iter();
    episodes
        .map(|episode| uri_of("episode", episode.gid()))
        .collect()
}

fn links(song: &metadata::Track) -> Links {
    let list = |kind, id, name: &str| List {
        uri: uri_of(kind, id).unwrap_or_default(),
        name: name.to_owned(),
    };
    Links {
        artists: song
            .artist
            .iter()
            .map(|artist| list("artist", artist.gid(), artist.name()))
            .collect(),
        album: list("album", song.album.gid(), song.album.name()),
    }
}

fn album(uri: String, details: &metadata::Album) -> Album {
    Album {
        uri,
        name: details.name().to_owned(),
        artists: names(&details.artist),
        cover: cover(details, Size::SMALL),
        large_cover: cover(details, Size::DEFAULT),
        release: release(details),
        released: ReleaseDate::new(
            details.date.year(),
            details.date.month(),
            details.date.day(),
        ),
        is_one_song: details
            .disc
            .iter()
            .map(|disc| disc.track.len())
            .sum::<usize>()
            == 1,
    }
}

fn release(album: &metadata::Album) -> Release {
    match album.type_() {
        metadata::album::Type::EP => Release::Ep,
        metadata::album::Type::SINGLE => Release::Single,
        _ => Release::Album,
    }
}

fn album_songs(album: &metadata::Album) -> Result<Vec<String>> {
    album
        .disc
        .iter()
        .flat_map(|disc| &disc.track)
        .map(|track| uri_of("track", track.gid()))
        .collect()
}

fn popular_songs(artist: &metadata::Artist) -> Result<Vec<String>> {
    let mut songs = artist
        .top_track
        .iter()
        .flat_map(|country| &country.track)
        .map(|track| uri_of("track", track.gid()))
        .collect::<Result<Vec<String>>>()?;
    keep_first(&mut songs);
    Ok(songs)
}

/// A group holds the editions of one album. The first is the main one.
fn releases(artist: &metadata::Artist) -> Result<Vec<String>> {
    artist
        .album_group
        .iter()
        .chain(&artist.single_group)
        .filter_map(|group| group.album.first())
        .map(|album| uri_of("album", album.gid()))
        .collect()
}

/// The first few albums and the first few singles: Spotify lists the newest
/// first, so those that came out last are among them.
fn newest_releases(artist: &metadata::Artist) -> Result<Vec<String>> {
    let albums = artist.album_group.iter().take(NEWEST_OF_AN_ARTIST);
    let singles = artist.single_group.iter().take(NEWEST_OF_AN_ARTIST);
    albums
        .chain(singles)
        .filter_map(|group| group.album.first())
        .map(|album| uri_of("album", album.gid()))
        .collect()
}

/// Those without a day of release are left out, as they are old. Of the same
/// day, in the order of their names.
fn newest_first(mut albums: Vec<Album>) -> Vec<Album> {
    albums.retain(|album| matches!(album.released, Some(ReleaseDate::Day(..))));
    albums.sort_by(|one, other| {
        let newer = other.released.cmp(&one.released);
        newer.then_with(|| one.name.cmp(&other.name))
    });
    albums.truncate(MOST_NEW_RELEASES);
    albums
}

/// A single is often on an album too, as another song to Spotify.
fn each_recording(
    songs: impl Iterator<Item = (String, metadata::Track)>,
) -> impl Iterator<Item = (String, metadata::Track)> {
    let mut seen = HashSet::new();
    songs.filter(move |(_, song)| {
        let mut ids = song.external_id.iter();
        let recording = ids.find(|id| id.type_() == "isrc");
        recording.is_none_or(|recording| seen.insert(recording.id().to_owned()))
    })
}

fn albums_of(songs: &[(String, metadata::Track)]) -> Result<Vec<Album>> {
    let mut albums = Vec::new();
    for (_, song) in songs {
        albums.push((uri_of("album", song.album.gid())?, &song.album));
    }
    Ok(most_frequent(albums)
        .into_iter()
        .map(|(uri, details)| album(uri, details))
        .collect())
}

/// Those found most often, each once. As found when it is a tie.
fn most_frequent<T>(found: Vec<(String, T)>) -> Vec<(String, T)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut each = Vec::new();
    for (uri, details) in found {
        let count = counts.entry(uri.clone()).or_default();
        *count += 1;
        if *count == 1 {
            each.push((uri, details));
        }
    }
    each.sort_by_key(|(uri, _)| std::cmp::Reverse(counts[uri]));
    each.truncate(FOUND_OF_EACH);
    each
}

fn uri_of(kind: &str, id: &[u8]) -> Result<String> {
    let id = SpotifyId::from_raw(id)?.to_base62()?;
    Ok(format!("spotify:{kind}:{id}"))
}

fn names(artists: &[metadata::Artist]) -> String {
    let names: Vec<&str> = artists.iter().map(|artist| artist.name()).collect();
    names.join(", ")
}

/// Covers of the first four albums, or of the first when there are fewer.
fn collage<'a>(songs: impl Iterator<Item = &'a Track>) -> Vec<String> {
    let mut covers: Vec<String> = songs.filter_map(|song| song.cover.clone()).collect();
    keep_first(&mut covers);
    let wanted = if covers.len() < COVERS_PER_COLLAGE {
        1
    } else {
        COVERS_PER_COLLAGE
    };
    covers.truncate(wanted);
    covers
}

fn keep_first(songs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    songs.retain(|song| seen.insert(song.clone()));
}

fn search_uri(query: &str) -> String {
    let encoded: String = form_urlencoded::byte_serialize(query.as_bytes()).collect();
    format!("spotify:search:{encoded}")
}

fn cover(album: &metadata::Album, size: Size) -> Option<String> {
    image(album.cover_group.image.iter().chain(&album.cover), size)
}

/// The one in `size`, or in any other when there is none.
fn image<'a, Images>(images: Images, size: Size) -> Option<String>
where
    Images: IntoIterator<Item = &'a metadata::Image, IntoIter: Clone>,
{
    let images = images.into_iter();
    let image = images
        .clone()
        .find(|image| image.size() == size)
        .or_else(|| images.clone().next())?;
    Some(hex(image.file_id()))
}

fn large_portrait(artist: &metadata::Artist) -> Option<String> {
    let images = artist.portrait_group.image.iter();
    let image = images.max_by_key(|image| image.width())?;
    Some(hex(image.file_id()))
}

fn artist(uri: String, details: &metadata::Artist) -> Artist {
    Artist {
        uri,
        name: details.name().to_owned(),
        cover: portrait(details),
    }
}

fn portrait(artist: &metadata::Artist) -> Option<String> {
    image(&artist.portrait_group.image, Size::SMALL)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn file_id(hex: &str) -> Option<FileId> {
    let digits = hex.as_bytes();
    if digits.len() != 40 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let bytes: Option<Vec<u8>> = digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    Some(FileId::from_raw(&bytes?))
}

fn is_track(uri: &str) -> bool {
    uri.starts_with("spotify:track:")
}

pub fn is_album(uri: &str) -> bool {
    uri.starts_with("spotify:album:")
}

fn set_with(uri: &str) -> &'static str {
    if is_show(uri) {
        FOLLOWED_SHOWS_SET
    } else if is_artist(uri) {
        FOLLOWED_ARTISTS_SET
    } else {
        SAVED_SET
    }
}

pub fn is_show(uri: &str) -> bool {
    uri.starts_with("spotify:show:")
}

pub fn is_episode(uri: &str) -> bool {
    uri.starts_with("spotify:episode:")
}

pub fn is_artist(uri: &str) -> bool {
    uri.starts_with("spotify:artist:")
}

fn collection_headers() -> HeaderMap {
    let content_type = HeaderValue::from_static(COLLECTION_CONTENT_TYPE);
    HeaderMap::from_iter([(CONTENT_TYPE, content_type.clone()), (ACCEPT, content_type)])
}

/// `None` for those who never chose one.
fn display_name(profile: &[u8]) -> Option<String> {
    let profile: serde_json::Value = serde_json::from_slice(profile)
        .inspect_err(|error| log::warn!("reading the profile: {error}"))
        .ok()?;
    let name = profile["name"].as_str()?;
    (!name.is_empty()).then(|| name.to_owned())
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().map(|letter| letter.to_uppercase());
    first.into_iter().flatten().chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_releases_are_those_with_a_day_the_latest_first() {
        let album = |name: &str, released: Option<ReleaseDate>| Album {
            uri: format!("spotify:album:{name}"),
            name: name.to_owned(),
            released,
            ..Album::default()
        };
        let day = |year, month, day| Some(ReleaseDate::Day(year, month, day));
        let albums = vec![
            album("old", day(1999, 12, 31)),
            album("b today", day(2026, 12, 28)),
            album("only a year", Some(ReleaseDate::Year(2027))),
            album("last month", day(2026, 11, 30)),
            album("only a month", Some(ReleaseDate::Month(2027, 1))),
            album("a today", day(2026, 12, 28)),
            album("undated", None),
            album("this month", day(2026, 12, 1)),
        ];
        let names = |albums: Vec<Album>| -> Vec<String> {
            albums.into_iter().map(|album| album.name).collect()
        };
        assert_eq!(
            names(newest_first(albums)),
            ["a today", "b today", "this month", "last month", "old"]
        );
        assert!(newest_first(Vec::new()).is_empty());

        let many = (1..=28).flat_map(|date| (1..=12).map(move |month| (month, date)));
        let many: Vec<Album> = many
            .map(|(month, date)| album(&format!("{month}-{date}"), day(2026, month, date)))
            .collect();
        let newest = newest_first(many);
        assert_eq!(newest.len(), MOST_NEW_RELEASES);
        assert_eq!(newest[0].name, "12-28");
        assert_eq!(newest[MOST_NEW_RELEASES - 1].name, "10-25");
    }

    #[test]
    fn the_first_few_albums_and_singles_of_an_artist_are_looked_at() {
        let group = |ids: &[u8]| {
            let mut group = metadata::AlbumGroup::new();
            for id in ids {
                let mut album = metadata::Album::new();
                album.set_gid(vec![*id; 16]);
                group.album.push(album);
            }
            group
        };
        let uri = |id: u8| uri_of("album", &[id; 16]).unwrap();
        let mut artist = metadata::Artist::new();
        artist.album_group = vec![
            group(&[1, 91]),
            group(&[2]),
            group(&[]),
            group(&[4]),
            group(&[5]),
        ];
        artist.single_group = vec![group(&[6]), group(&[7])];
        assert_eq!(
            newest_releases(&artist).unwrap(),
            [uri(1), uri(2), uri(6), uri(7)],
            "the first edition of each, and a group without one is skipped"
        );
        assert!(
            newest_releases(&metadata::Artist::new())
                .unwrap()
                .is_empty()
        );

        let mut odd = metadata::Album::new();
        odd.set_gid(vec![1, 2, 3]);
        let mut odd_group = metadata::AlbumGroup::new();
        odd_group.album.push(odd);
        artist.single_group.insert(0, odd_group);
        assert!(newest_releases(&artist).is_err(), "not an id of Spotify");
    }

    #[test]
    fn only_the_songs_of_a_page_are_taken_and_in_their_order() {
        let item = |uri: &str| {
            let mut item = Item::new();
            item.set_uri(uri.to_owned());
            item
        };
        let mut page = SelectedListContent::new();
        page.contents.mut_or_insert_default().items = vec![
            item("spotify:track:b"),
            item("spotify:episode:e"),
            item("spotify:local:Artist:Album:Title:200"),
            item("spotify:track:a"),
            item(""),
        ];
        let songs = songs_among(take_items(&mut page));
        assert_eq!(songs, ["spotify:track:b", "spotify:track:a"]);
        assert!(take_items(&mut page).is_empty());
        assert!(take_items(&mut SelectedListContent::new()).is_empty());
    }

    #[test]
    fn a_change_of_a_folder_makes_the_list_that_is_wanted() {
        let uri = |id: &str| format!("{PLAYLIST}{id}");
        let list = [
            uri("a"),
            "spotify:start-group:1:Rock".into(),
            uri("b"),
            uri("c"),
            "spotify:end-group:1".into(),
            uri("d"),
        ];
        let mut items: Vec<Item> = list.iter().map(|uri| item(uri)).collect();
        items[0].attributes.mut_or_insert_default().set_timestamp(5);
        for change in [
            FolderChange::Place {
                playlists: vec![uri("d"), uri("a")],
                id: "1".into(),
                before: Some(uri("c")),
            },
            FolderChange::Rename {
                id: "1".into(),
                name: "Jazz".into(),
            },
            FolderChange::Create {
                id: "2".into(),
                name: "New".into(),
                playlists: vec![uri("a"), uri("c")],
            },
            FolderChange::Remove { id: "1".into() },
        ] {
            let mut wanted = list.to_vec();
            let moved = change.apply(&mut wanted);
            let mut made = items.clone();
            for op in rearrange(&items, &wanted, &moved) {
                if op.kind() == Kind::REM {
                    assert!(op.rem.items_as_key());
                    made.retain(|item| item.uri() != op.rem.items[0].uri());
                } else {
                    let at = usize::try_from(op.add.from_index()).unwrap();
                    made.insert(at, op.add.items[0].clone());
                }
            }
            let uris: Vec<&str> = made.iter().map(Item::uri).collect();
            assert_eq!(uris, wanted, "{change:?}");
            let first = made.iter().find(|item| item.uri() == uri("a")).unwrap();
            assert_eq!(first.attributes.timestamp(), 5, "keeps its date");
        }
    }

    #[test]
    fn cover_ids_survive_the_round_trip() {
        let id = "ab67616d00004851b33d46dfa2635a47eebf63b2";
        assert_eq!(file_id(id).unwrap().to_base16().unwrap(), id);
    }

    #[test]
    fn anything_but_a_cover_id_is_refused() {
        for id in [
            "",
            "ab",
            "../../../../etc/passwd",
            &"g".repeat(40),
            &"é".repeat(20),
        ] {
            assert!(file_id(id).is_none(), "{id}");
        }
    }

    #[test]
    fn several_removed_songs_go_back_where_they_were_in_one_change() {
        let whole = ["a", "b", "c", "a", "d", "e"];
        let items: Vec<Item> = whole.into_iter().map(item).collect();
        // One that is not there, and one that is named twice.
        let removed = ["a", "x", "d", "a", "b"].map(str::to_owned);

        let places = places_one_by_one(&removed, items);

        let counts: Vec<usize> = places.iter().map(Vec::len).collect();
        assert_eq!(counts, [2, 0, 1, 0, 1], "every copy, once");
        let mut left: Vec<String> = ["c", "e"].map(str::to_owned).to_vec();
        let last_first: Vec<Vec<Place>> = places.into_iter().rev().collect();
        for op in put_all_back(&last_first, left.len()) {
            let at = usize::try_from(op.add.from_index()).unwrap();
            left.insert(at, op.add.items[0].uri().to_owned());
        }
        assert_eq!(left, whole);
        assert!(put_all_back(&[], 3).is_empty());
    }

    #[test]
    fn a_removed_song_goes_back_where_it_was_and_keeps_its_date() {
        let added = |uri: &str, added_at| {
            let mut item = item(uri);
            item.attributes
                .mut_or_insert_default()
                .set_timestamp(added_at);
            item
        };
        let items = [added("a", 1), added("b", 2), added("c", 3), added("b", 4)];
        let b = ["b".to_owned()];
        let places = places_of(&b, &items);
        assert_eq!(places_of(&["x".to_owned()], &items), []);

        let put_in = |length: usize| -> Vec<(i32, i64)> {
            put_back(&places, length)
                .iter()
                .map(|op| {
                    let [item] = &op.add.items[..] else {
                        panic!("one at a time");
                    };
                    assert_eq!((op.kind(), item.uri()), (Kind::ADD, "b"));
                    (op.add.from_index(), item.attributes.timestamp())
                })
                .collect()
        };
        assert_eq!(put_in(2), [(1, 2), (3, 4)]);
        assert_eq!(put_in(0), [(0, 2), (1, 4)], "others are gone too");

        let both = places_of(&["c".to_owned(), "a".to_owned()], &items);
        let order: Vec<String> = put_back(&both, 2)
            .iter()
            .map(|op| format!("{}{}", op.add.items[0].uri(), op.add.from_index()))
            .collect();
        assert_eq!(order, ["a0", "c2"], "each goes in front of the next");

        let undated = places_of(&["a".to_owned()], &[item("a")]);
        let op = &put_back(&undated, 0)[0];
        assert!(op.add.items[0].attributes.timestamp() > 0, "it is new");
    }

    #[test]
    fn a_profile_need_not_have_a_name() {
        let named = display_name(br#"{"uri": "spotify:user:x", "name": "Ella"}"#);
        assert_eq!(named.as_deref(), Some("Ella"));
        for profile in [r#"{"name": ""}"#, r#"{"name": null}"#, "{}", "<html>"] {
            assert_eq!(display_name(profile.as_bytes()), None, "{profile}");
        }
        assert_eq!(capitalized("premium"), "Premium");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn a_search_cannot_leave_the_query() {
        assert_eq!(search_uri("never gonna"), "spotify:search:never+gonna");
        assert_eq!(
            search_uri("a:b/../c?d&e%"),
            "spotify:search:a%3Ab%2F..%2Fc%3Fd%26e%25"
        );
        assert_eq!(search_uri("blå 東"), "spotify:search:bl%C3%A5+%E6%9D%B1");
    }

    #[test]
    fn an_albums_songs_keep_their_order_across_discs() {
        let disc = |ids: &[u8]| metadata::Disc {
            track: ids
                .iter()
                .map(|id| metadata::Track {
                    gid: Some(vec![*id; 16]),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut album = metadata::Album {
            disc: vec![disc(&[3, 1]), disc(&[2])],
            ..Default::default()
        };
        let songs = album_songs(&album).unwrap();
        let expected = [3, 1, 2].map(|id| {
            let id = SpotifyId::from_raw(&[id; 16]).unwrap().to_base62().unwrap();
            format!("spotify:track:{id}")
        });
        assert_eq!(songs, expected);

        album.disc[0].track[0].gid = None;
        assert!(album_songs(&album).is_err());
    }

    #[test]
    fn repeated_songs_are_listed_once() {
        let mut songs = ["a", "b", "a", "c", "b"].map(String::from).to_vec();
        keep_first(&mut songs);
        assert_eq!(songs, ["a", "b", "c"]);
    }

    #[test]
    fn a_search_shows_the_artists_and_albums_with_most_songs_first() {
        let found = ["a", "b", "c", "b", "d", "e", "e", "b"].map(|uri| (uri.to_owned(), ()));
        let uris: Vec<String> = most_frequent(found.to_vec())
            .into_iter()
            .map(|(uri, ())| uri)
            .collect();
        assert_eq!(uris, ["b", "e", "a", "c"]);
    }

    #[test]
    fn an_album_tells_what_kind_of_release_it_is_and_when_it_came_out() {
        use metadata::album::Type;
        for (kind, expected) in [
            (Some(Type::ALBUM), Release::Album),
            (Some(Type::EP), Release::Ep),
            (Some(Type::SINGLE), Release::Single),
            (Some(Type::COMPILATION), Release::Album),
            (None, Release::Album),
        ] {
            let details = metadata::Album {
                type_: kind.map(EnumOrUnknown::new),
                ..Default::default()
            };
            let album = album("album".into(), &details);
            assert_eq!((album.release, album.released), (expected, None));
        }
        let mut details = metadata::Album::new();
        for (year, month, day, expected) in [
            (1971, None, None, "1971"),
            (1971, Some(6), None, "June 1971"),
            (1971, Some(6), Some(22), "22 June 1971"),
            (1971, Some(0), Some(0), "1971"),
            (1971, Some(13), Some(1), "1971"),
            (1971, Some(12), Some(32), "December 1971"),
            (1971, Some(-1), Some(300), "1971"),
        ] {
            details.date = Some(metadata::Date {
                year: Some(year),
                month,
                day,
                ..Default::default()
            })
            .into();
            let released = album("album".into(), &details).released;
            assert_eq!(released.unwrap().to_string(), expected);
        }
        for songs in 0..4 {
            details.disc = vec![metadata::Disc::new(), metadata::Disc::new()];
            for song in 0..songs {
                details.disc[song % 2].track.push(metadata::Track::new());
            }
            let album = album("album".into(), &details);
            assert_eq!(album.is_one_song, songs == 1, "{songs} songs");
        }
    }

    #[test]
    fn the_largest_portrait_stands_in_for_a_banner() {
        let image = |id: u8, width: i32| metadata::Image {
            file_id: Some(vec![id; 20]),
            width: Some(width),
            ..Default::default()
        };
        let mut artist = metadata::Artist::new();
        assert_eq!(large_portrait(&artist), None);
        artist.portrait_group.mut_or_insert_default().image =
            vec![image(1, 160), image(2, 640), image(3, 320)];
        assert_eq!(large_portrait(&artist), Some("02".repeat(20)));
    }

    #[test]
    fn an_artist_has_one_edition_of_each_album_and_then_the_singles() {
        let album = |id: u8| metadata::Album {
            gid: Some(vec![id; 16]),
            ..Default::default()
        };
        let group = |ids: &[u8]| metadata::AlbumGroup {
            album: ids.iter().map(|id| album(*id)).collect(),
            ..Default::default()
        };
        let artist = metadata::Artist {
            album_group: vec![group(&[1, 2]), group(&[]), group(&[3])],
            single_group: vec![group(&[4])],
            ..Default::default()
        };
        let expected = [1, 3, 4].map(|id| uri_of("album", &[id; 16]).unwrap());
        assert_eq!(releases(&artist).unwrap(), expected);
    }

    #[test]
    fn a_recording_counts_once_however_many_releases_it_is_on() {
        let song = |uri: &str, ids: &[(&str, &str)]| {
            let external_id = ids.iter().map(|(kind, id)| metadata::ExternalId {
                type_: Some((*kind).into()),
                id: Some((*id).into()),
                ..Default::default()
            });
            let details = metadata::Track {
                external_id: external_id.collect(),
                ..Default::default()
            };
            (uri.to_owned(), details)
        };
        let songs = [
            song("single", &[("isrc", "one")]),
            song("on the album", &[("upc", "x"), ("isrc", "one")]),
            song("another", &[("upc", "x"), ("isrc", "two")]),
            song("unknown", &[]),
            song("unknown too", &[]),
        ];
        let kept: Vec<String> = each_recording(songs.into_iter())
            .map(|(uri, _)| uri)
            .collect();
        assert_eq!(kept, ["single", "another", "unknown", "unknown too"]);
    }

    #[test]
    fn what_is_saved_goes_where_spotify_keeps_its_kind() {
        assert_eq!(set_with("spotify:artist:x"), "artist");
        assert_eq!(set_with("spotify:show:x"), "show");
        assert_eq!(set_with("spotify:album:x"), "collection");
        assert_eq!(set_with("spotify:track:x"), "collection");
    }

    #[test]
    fn only_a_playlist_id_gets_into_the_address() {
        let uri = "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M";
        let endpoint = playlist_endpoint(uri).unwrap();
        assert_eq!(endpoint, "/playlist/v2/playlist/37i9dQZF1DXcBWIGoYBM5M");
        assert!(playlist_endpoint("spotify:playlist:../../user").is_err());
    }

    #[test]
    fn a_collage_has_four_different_covers_or_one() {
        let songs = |covers: &[&str]| -> Vec<Track> {
            covers
                .iter()
                .map(|cover| Track {
                    cover: (!cover.is_empty()).then(|| (*cover).to_owned()),
                    ..Track::default()
                })
                .collect()
        };
        let four = songs(&["a", "a", "", "b", "c", "b", "d", "e"]);
        assert_eq!(collage(four.iter()), ["a", "b", "c", "d"]);
        assert_eq!(collage(songs(&["a", "b", "c"]).iter()), ["a"]);
        assert!(collage(songs(&["", ""]).iter()).is_empty());
    }

    #[test]
    fn a_song_leads_to_each_artist_and_the_album_it_is_on() {
        let artist = |id: u8, name: &str| metadata::Artist {
            gid: (id > 0).then(|| vec![id; 16]),
            name: Some(name.into()),
            ..Default::default()
        };
        let details = metadata::Track {
            artist: vec![artist(1, "Crosby, Stills & Nash"), artist(0, "Unknown")],
            album: Some(metadata::Album {
                gid: Some(vec![2; 16]),
                name: Some("Blue".into()),
                ..Default::default()
            })
            .into(),
            ..Default::default()
        };
        let links = track("spotify:track:x".into(), &details).links.unwrap();
        let names: Vec<&str> = links.artists.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["Crosby, Stills & Nash", "Unknown"]);
        assert!(is_artist(&links.artists[0].uri));
        assert_eq!(links.artists[1].uri, "");
        assert!(is_album(&links.album.uri));
        assert_eq!(links.album.name, "Blue");
    }

    #[test]
    fn missing_song_details_become_empty_fields() {
        let track = track("spotify:track:x".into(), &metadata::Track::new());
        assert_eq!(track.title, "");
        assert_eq!(track.duration_ms, 0);
        assert_eq!(track.cover, None);
    }
}
