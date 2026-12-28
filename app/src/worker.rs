//! Everything slow, away from the window's thread: network, disk and player.

use std::{
    collections::HashMap,
    ffi::c_void,
    fmt, fs,
    io::Cursor,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use eframe::egui::{self, ColorImage};
use image::{DynamicImage, ImageReader, Limits, imageops::FilterType};
use tokio::{
    runtime,
    sync::{
        Mutex, Semaphore,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        watch,
    },
    time::timeout,
};

use crate::{
    autostart,
    covers::glow_of,
    crossfade::Crossfade,
    discord::{self, Listening},
    installation::Installation,
    lyrics::Lyrics,
    media_keys::MediaKeys,
    model::{Account, Album, Artist, Found, LIKED_SONGS, LibraryItem, Playlist, Show, Track},
    player::{self, LastTime, Playback, UpNext},
    quality::Quality,
    queue::Options,
    rootlist::{FolderChange, PLAYLIST, SpotifyFolder},
    soloist::{self, Wanted},
    sound::{self, Device},
    spotify::{Place, Spotify, is_album, is_artist, is_show},
    store::{Store, write_whole},
    tone::Tone,
    updates::{CHECKED_EVERY, Installed, Notes, Updates},
};

pub const PLAYLISTS: &str = "playlists";
pub const ALBUMS: &str = "albums";
pub const ARTISTS: &str = "artists";
pub const SHOWS: &str = "shows";
/// By playlist, the revision its saved songs are from.
const REVISIONS: &str = "playlist-revisions";
/// The folder Soloist is in.
const SOLOIST: &str = "soloist";
const COVER_DOWNLOADS: usize = 8;
/// The width of Spotify's large covers.
const LARGEST_COVER: u32 = 300;
/// Sharp enough, and 3 MB at most.
const WIDEST_BANNER: u32 = 1280;
/// It is stretched over the page, which only smooths it.
const GLOW_SIZE: u32 = 64;
const GLOW_BLUR: f32 = 3.0;
const LONGEST_CHANGE: Duration = Duration::from_secs(20);
/// Enough for a picture of 4000 points each way.
const MOST_MEMORY_FOR_A_PICTURE: u64 = 64 * 1024 * 1024;

pub enum Request {
    Playlists,
    Albums,
    /// Those the user follows.
    Artists,
    /// The podcasts the user follows.
    Shows,
    List(String),
    /// Every song of an artist.
    SongsBy(String),
    Search {
        list: String,
        query: String,
    },
    Cover(String),
    /// A picture for an artist's page.
    Banner(String),
    /// Of an artist who is only known by name.
    Portrait(String),
    /// The words of a song.
    Lyrics(String),
    /// The account, and the version of Soloist.
    About,
    SoundDevices,
    Crossfade,
    SetCrossfade(Crossfade),
    /// The notes of the releases after `after`, or only of the one that runs.
    /// A failure is only told when the user asked.
    WhatsNew {
        after: Option<String>,
        is_asked_for: bool,
    },
    /// What there is to show of these songs, which are only known by their
    /// rating.
    RatedSongs(Vec<String>),
    /// What the followed artists released last.
    NewReleases,
    /// The one Soloist streams in.
    Quality,
    /// How fast podcasts play.
    Speed,
    SetSpeed(f32),
    /// Where the account can play.
    Devices,
    /// Moves what plays to this device.
    PlayOn(String),
    SetQuality(Quality),
    /// Whether the computer is to open Riddim.
    OpenAtStartup(bool),
    CreatePlaylist {
        name: String,
        songs: Vec<String>,
    },
    DeletePlaylists(Vec<String>),
    /// After they were deleted.
    RestorePlaylists,
    ChangeFolder(FolderChange),
    /// Those the playlist has already are left out.
    AddSongs {
        playlist: String,
        songs: Vec<String>,
    },
    RemoveSongs {
        playlist: String,
        songs: Vec<String>,
    },
    /// After they were removed together.
    PutBack {
        playlist: String,
        songs: Vec<Track>,
    },
    /// Puts the song among the liked songs, or takes it away.
    Like {
        song: Track,
        liked: bool,
    },
    /// Puts an album or a podcast in the library, or takes it away.
    Save {
        item: LibraryItem,
        saved: bool,
    },
}

pub enum Event {
    Playlists(Vec<Playlist>),
    SpotifyFolders(Vec<SpotifyFolder>),
    /// Whether or not it worked.
    FolderChangeIsOver,
    Albums(Vec<Album>),
    /// One that was opened without being saved.
    Album(Album),
    Artists(Vec<Artist>),
    Shows(Vec<Show>),
    /// One that was opened without being followed.
    Show(Show),
    Tracks {
        list: String,
        tracks: Vec<Track>,
    },
    SongsBy {
        artist: String,
        songs: Vec<Track>,
    },
    /// A playlist that already has the song it was to get.
    Refused(String),
    /// A playlist that got a song.
    TookSong(String),
    /// What goes with the songs in `list`.
    Found {
        list: String,
        found: Found,
    },
    Cover {
        id: String,
        image: ColorImage,
    },
    Lyrics {
        song: String,
        lyrics: Result<Option<Lyrics>>,
    },
    Account(Account),
    /// The picture for an artist's page.
    Banner {
        artist: String,
        picture: String,
    },
    /// An artist, with the portrait that was asked for.
    Portrait(Artist),
    SoloistVersion(String),
    /// Whether Soloist has one.
    ApiKey(bool),
    SoundDevices(Vec<Device>),
    Crossfade(Crossfade),
    Quality(Quality),
    /// It could not be loaded, and may be asked for again.
    CoverFailed(String),
    /// `None` when Spotify did not tell.
    Devices(Option<Vec<crate::devices::Device>>),
    Speed(f32),
    RatedSongs(Vec<Track>),
    /// Newest first.
    NewReleases(Vec<Album>),
    /// Newest first. None when the releases tell nothing.
    WhatsNew(Vec<Notes>),
    Playback(Playback),
    UpNext(UpNext),
    /// The song asked for, before it plays, and the list it is from.
    Chosen {
        track: Track,
        list: Option<String>,
    },
    PlayerProblem(Option<String>),
    /// Whether the equalizer may not hear the song that plays.
    EqualizerIsDeaf(bool),
    LibraryProblem(Option<String>),
    /// This newer Riddim runs from the next start on.
    Updated(Installed),
}

#[derive(Clone)]
pub struct Events {
    sender: Sender<Event>,
    window: egui::Context,
}

impl Events {
    #[cfg(all(test, unix))]
    pub fn to(sender: Sender<Event>) -> Self {
        Self {
            sender,
            window: egui::Context::default(),
        }
    }

    pub fn send(&self, event: Event) {
        // The window only stops listening when the app closes.
        let _ = self.sender.send(event);
        self.window.request_repaint();
    }
}

/// The window's side of the worker. Dropping it stops the worker and Soloist.
pub struct Worker {
    pub requests: UnboundedSender<Request>,
    pub player: UnboundedSender<player::Command>,
    /// Changing it restarts Soloist.
    pub soloist: watch::Sender<Wanted>,
    /// Changing it is heard at once.
    pub tone: watch::Sender<Tone>,
    /// What Discord shows.
    pub discord: watch::Sender<Option<Listening>>,
    pub events: std::sync::mpsc::Receiver<Event>,
}

impl Worker {
    /// `window_handle` is what Windows ties the media keys to.
    pub fn start(
        store: Store,
        window: egui::Context,
        window_handle: Option<*mut c_void>,
        options: Options,
        volume: Option<u8>,
        wanted: Wanted,
        tone: Tone,
    ) -> Result<(Self, JoinHandle<()>)> {
        let (sender, events) = channel();
        let sender = Events { sender, window };
        let (requests, request_receiver) = unbounded_channel();
        let (player, player_receiver) = unbounded_channel();
        let (soloist, wanted) = watch::channel(wanted);
        let (tone, tones) = watch::channel(tone);
        let (discord, listening) = watch::channel(None);
        let media_keys = match MediaKeys::attach(window_handle, &player) {
            Ok(media_keys) => Some(media_keys),
            Err(error) => {
                log::warn!("{error:#}");
                None
            }
        };
        let spotify = Spotify::new(store.root())?;
        let last_time = LastTime {
            store: store.clone(),
            options,
            volume,
        };
        let runtime = runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .enable_all()
            .build()?;

        let thread = thread::Builder::new()
            .name("worker".into())
            .spawn(move || {
                runtime.block_on(async {
                    tokio::spawn(keep_updated(store.root().to_owned(), sender.clone()));
                    tokio::spawn(discord::keep_told(listening));
                    let playing = player::run(
                        Installation::new(store.root().join(SOLOIST)),
                        player_receiver,
                        sender.clone(),
                        last_time,
                        media_keys,
                        wanted,
                        tones,
                    );
                    let library = Library {
                        store: store.clone(),
                        spotify,
                        events: sender.clone(),
                        cover_downloads: Semaphore::new(COVER_DOWNLOADS),
                        playlist_changes: Mutex::new(()),
                        last_removal: Mutex::new(Vec::new()),
                        last_deleted: Mutex::new(Vec::new()),
                        playlist_reads: Mutex::new(()),
                        revisions: Mutex::new(()),
                        liked_songs: Mutex::new(()),
                        likes_under_way: AtomicUsize::new(0),
                        library: Mutex::new(()),
                        saves_under_way: AtomicUsize::new(0),
                    };
                    tokio::join!(playing, serve(Arc::new(library), request_receiver));
                });
                // Soloist has stopped by now; nothing else is worth waiting for.
                runtime.shutdown_background();
            })?;
        Ok((
            Self {
                requests,
                player,
                soloist,
                tone,
                discord,
                events,
            },
            thread,
        ))
    }
}

async fn keep_updated(data: PathBuf, events: Events) {
    let updates = match Updates::new(&data) {
        Ok(Some(updates)) => updates,
        Ok(None) => return,
        Err(error) => return log::warn!("no updates: {error:#}"),
    };
    if let Err(error) = updates.clean_up().await {
        log::warn!("after the last update: {error:#}");
    }
    loop {
        match updates.install_newer(env!("CARGO_PKG_VERSION")).await {
            Ok(Some(installed)) => {
                log::info!("Riddim {} is ready", installed.version);
                events.send(Event::Updated(installed));
                return;
            }
            Ok(None) => {}
            Err(error) => log::warn!("updating: {error:#}"),
        }
        tokio::time::sleep(CHECKED_EVERY).await;
    }
}

async fn serve(library: Arc<Library>, mut requests: UnboundedReceiver<Request>) {
    // One after the other, as a new folder is named and filled later.
    let (folder_changes, mut changes) = unbounded_channel();
    let changed_library = library.clone();
    tokio::spawn(async move {
        while let Some(change) = changes.recv().await {
            changed_library.answer(change).await;
        }
    });
    while let Some(request) = requests.recv().await {
        if matches!(request, Request::ChangeFolder(_)) {
            let _ = folder_changes.send(request);
            continue;
        }
        let library = library.clone();
        tokio::spawn(async move { library.answer(request).await });
    }
}

/// All the user is told of an error. The rest is for the log.
#[derive(Debug)]
struct Failed(&'static str);

impl fmt::Display for Failed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} Please try again in a moment.", self.0)
    }
}

/// Those of `added` that are not among `songs`, each once, in their order.
fn missing_from(songs: &[String], added: &[String]) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    for song in added {
        if !songs.contains(song) && !missing.contains(song) {
            missing.push(song.clone());
        }
    }
    missing
}

/// What it takes to undo it.
struct Removal {
    playlist: String,
    song: String,
    places: Vec<Place>,
    /// In the saved list.
    index: usize,
}

struct Library {
    store: Store,
    spotify: Spotify,
    events: Events,
    cover_downloads: Semaphore,
    /// One at a time, as each builds on the playlist as it is.
    playlist_changes: Mutex<()>,
    /// Of the songs that were removed together last, in that order.
    last_removal: Mutex<Vec<Removal>>,
    /// Where the playlists that were deleted last had been.
    last_deleted: Mutex<Vec<Place>>,
    /// One at a time, so that the newest answer is shown last.
    playlist_reads: Mutex<()>,
    /// Held to add one to the saved ones.
    revisions: Mutex<()>,
    /// Held to read or change them, so that neither misses the other.
    liked_songs: Mutex<()>,
    likes_under_way: AtomicUsize,
    /// Held while the saved albums and podcasts are read or changed.
    library: Mutex<()>,
    saves_under_way: AtomicUsize,
}

impl Library {
    async fn answer(&self, request: Request) {
        let result = match &request {
            Request::Cover(id) => {
                // A missing cover only leaves its placeholder.
                match self.cover(id, decode).await {
                    Ok(image) => self.show_cover(id, image),
                    Err(error) => {
                        log::warn!("cover {id}: {error:#}");
                        self.events.send(Event::CoverFailed(id.clone()));
                    }
                }
                return;
            }
            Request::Banner(id) => {
                match self.cover(id, decode_banner).await {
                    Ok(Banner { picture, glow }) => {
                        self.show_cover(&glow_of(id), glow);
                        self.show_cover(id, picture);
                    }
                    Err(error) => {
                        log::warn!("banner {id}: {error:#}");
                        self.events.send(Event::CoverFailed(id.clone()));
                    }
                }
                return;
            }
            Request::Portrait(artist) => {
                match self.spotify.portrayed(artist).await {
                    Ok(artist) => self.events.send(Event::Portrait(artist)),
                    Err(error) => log::warn!("portrait of {artist}: {error:#}"),
                }
                return;
            }
            Request::Lyrics(song) => {
                self.events.send(Event::Lyrics {
                    song: song.clone(),
                    lyrics: self.spotify.lyrics(song).await,
                });
                return;
            }
            Request::SoundDevices => {
                // Without them there is still the device of the system.
                match self.sound_devices().await {
                    Ok(devices) => self.events.send(Event::SoundDevices(devices)),
                    Err(error) => log::warn!("{error:#}"),
                }
                return;
            }
            Request::Crossfade => {
                self.crossfade().await;
                return;
            }
            Request::Quality => {
                self.quality().await;
                return;
            }
            Request::RatedSongs(songs) => {
                // Without them the modules show the songs that are known.
                match self.spotify.tracks(songs).await {
                    Ok(known) => {
                        let known = known.into_values().collect();
                        self.events.send(Event::RatedSongs(known));
                    }
                    Err(error) => log::warn!("rated songs: {error:#}"),
                }
                return;
            }
            Request::WhatsNew {
                after,
                is_asked_for: false,
            } => {
                if let Err(error) = self.whats_new(after.as_deref()).await {
                    log::warn!("{error:#}");
                }
                return;
            }
            Request::OpenAtStartup(is_wanted) => {
                if let Err(error) = autostart::set(*is_wanted) {
                    log::error!("startup: {error:#}");
                    let problem = format!("Open at startup was not changed: {error:#}");
                    self.events.send(Event::LibraryProblem(Some(problem)));
                }
                return;
            }
            Request::Playlists => self.playlists().await,
            Request::About => self.about().await,
            Request::Albums => self.albums().await,
            Request::Artists => self.artists().await,
            Request::Shows => self.shows().await,
            Request::List(uri) if is_artist(uri) => self.artist(uri).await,
            Request::List(uri) if is_album(uri) => self.album(uri).await,
            Request::List(uri) if is_show(uri) => self.podcast(uri).await,
            Request::List(uri) if uri == LIKED_SONGS => {
                let _turn = self.liked_songs.lock().await;
                self.list(uri).await
            }
            Request::List(uri) => self.list(uri).await,
            Request::SongsBy(artist) => self.songs_by(artist).await,
            Request::Search { list, query } => self.search(list, query).await,
            Request::CreatePlaylist { name, songs } => self.create_playlist(name, songs).await,
            Request::DeletePlaylists(playlists) => self.delete_playlists(playlists).await,
            Request::RestorePlaylists => self.restore_playlists().await,
            Request::ChangeFolder(change) => self.change_folder(change).await,
            Request::AddSongs { playlist, songs } => self.add_songs(playlist, songs).await,
            Request::RemoveSongs { playlist, songs } => self.remove_songs(playlist, songs).await,
            Request::PutBack { playlist, songs } => self.put_back(playlist, songs).await,
            Request::SetCrossfade(crossfade) => self.set_crossfade(*crossfade).await,
            Request::SetQuality(quality) => self.set_quality(*quality).await,
            Request::NewReleases => self.new_releases().await,
            Request::Devices => self.devices().await,
            Request::Speed => self.speed().await,
            Request::SetSpeed(speed) => self.set_speed(*speed).await,
            Request::PlayOn(device) => self.play_on(device).await,
            Request::WhatsNew { after, .. } => self.whats_new(after.as_deref()).await,
            Request::Like { song, liked } => self.like(song, *liked).await,
            Request::Save { item, saved } => self.save(item, *saved).await,
        };
        let problem = result.err().map(|error| {
            log::error!("library: {error:#}");
            match error.downcast_ref::<Failed>() {
                Some(failed) => failed.to_string(),
                None => format!("{error:#}"),
            }
        });
        self.events.send(Event::LibraryProblem(problem));
    }

    async fn playlists(&self) -> Result<()> {
        if self.spotify.needs_sign_in() {
            self.events.send(Event::LibraryProblem(Some(
                "Finish signing in to Spotify in your browser.".into(),
            )));
        }
        let _turn = self.playlist_reads.lock().await;
        let (mut playlists, folders) = self.spotify.playlists().await?;
        self.events.send(Event::SpotifyFolders(folders));
        let saved: Vec<Playlist> = self.store.read(PLAYLISTS).unwrap_or_default();
        let changed = reuse_covers(&mut playlists, &saved);
        self.events.send(Event::Playlists(playlists.clone()));
        if !changed.is_empty() {
            let mut collages = self.spotify.collages(&changed).await?;
            for playlist in &mut playlists {
                if let Some(covers) = collages.remove(&playlist.uri) {
                    playlist.covers = covers;
                }
            }
            self.events.send(Event::Playlists(playlists.clone()));
        }
        self.store.write(PLAYLISTS, &playlists)
    }

    async fn albums(&self) -> Result<()> {
        let _turn = self.library.lock().await;
        let uris = self.spotify.saved_albums().await?;
        let mut details = self.spotify.albums(&uris).await?;
        let albums: Vec<Album> = uris.iter().filter_map(|uri| details.remove(uri)).collect();
        self.store.write(ALBUMS, &albums)?;
        self.events.send(Event::Albums(albums));
        Ok(())
    }

    async fn artists(&self) -> Result<()> {
        let _turn = self.library.lock().await;
        let uris = self.spotify.followed_artists().await?;
        let mut details = self.spotify.artists(&uris).await?;
        let artists: Vec<Artist> = uris.iter().filter_map(|uri| details.remove(uri)).collect();
        self.store.write(ARTISTS, &artists)?;
        self.events.send(Event::Artists(artists));
        Ok(())
    }

    async fn shows(&self) -> Result<()> {
        let _turn = self.library.lock().await;
        let uris = self.spotify.followed_shows().await?;
        let mut details = self.spotify.shows(&uris).await?;
        let shows: Vec<Show> = uris.iter().filter_map(|uri| details.remove(uri)).collect();
        self.store.write(SHOWS, &shows)?;
        self.events.send(Event::Shows(shows));
        Ok(())
    }

    /// The window knows those the user follows already.
    async fn podcast(&self, uri: &str) -> Result<()> {
        self.list(uri).await?;
        let followed: Vec<Show> = self.store.read(SHOWS).unwrap_or_default();
        if followed.iter().any(|show| show.uri == uri) {
            return Ok(());
        }
        let mut details = self.spotify.shows(&[uri.to_owned()]).await?;
        if let Some(show) = details.remove(uri) {
            self.events.send(Event::Show(show));
        }
        Ok(())
    }

    async fn search(&self, list: &str, query: &str) -> Result<()> {
        let (tracks, found) = self.spotify.search(query).await?;
        self.show_found(list, found);
        self.show(list, tracks);
        Ok(())
    }

    async fn about(&self) -> Result<()> {
        match soloist::version(&self.store.root().join(SOLOIST)).await {
            Ok(version) => self.events.send(Event::SoloistVersion(version)),
            Err(error) => log::warn!("{error:#}"),
        }
        let account = self.spotify.account().await?;
        self.events.send(Event::Account(account));
        Ok(())
    }

    async fn crossfade(&self) {
        // It cannot be chosen until it is known.
        match self.spotify.crossfade().await {
            Ok(crossfade) => self.events.send(Event::Crossfade(crossfade)),
            Err(error) => log::warn!("{error:#}"),
        }
    }

    async fn set_crossfade(&self, crossfade: Crossfade) -> Result<()> {
        let result = self.spotify.set_crossfade(crossfade).await;
        if result.is_err() {
            // The window shows the new one already.
            self.crossfade().await;
        }
        result.context(Failed("Crossfade was not changed."))
    }

    async fn whats_new(&self, after: Option<&str>) -> Result<()> {
        let notes = self.notes(after).await;
        let notes = notes.context(Failed("What is new could not be read."))?;
        self.events.send(Event::WhatsNew(notes));
        Ok(())
    }

    async fn notes(&self, after: Option<&str>) -> Result<Vec<Notes>> {
        // A Riddim that is not released has none.
        let Some(updates) = Updates::new(self.store.root())? else {
            return Ok(Vec::new());
        };
        updates.notes(after, env!("CARGO_PKG_VERSION")).await
    }

    async fn new_releases(&self) -> Result<()> {
        let albums = async {
            let artists = self.spotify.followed_artists().await?;
            self.spotify.new_releases(&artists).await
        };
        let failed = Failed("The new releases could not be read.");
        self.events
            .send(Event::NewReleases(albums.await.context(failed)?));
        Ok(())
    }

    async fn speed(&self) -> Result<()> {
        let speed = self.spotify.speed().await;
        let failed = Failed("Couldn't find out how fast podcasts play");
        self.events.send(Event::Speed(speed.context(failed)?));
        Ok(())
    }

    async fn set_speed(&self, speed: f32) -> Result<()> {
        let changed = self.spotify.set_speed(speed).await;
        if changed.is_err()
            // The window shows the one that was chosen.
            && let Err(error) = self.speed().await
        {
            log::warn!("{error:#}");
        }
        changed.context(Failed("Couldn't change the speed"))
    }

    async fn devices(&self) -> Result<()> {
        // Without a Soloist that has run, no device is this computer.
        let this = soloist::device_id(&self.store.root().join(SOLOIST)).await;
        let devices = self.spotify.devices(this.ok().as_deref()).await;
        let devices = devices.context(Failed("Couldn't find your devices"));
        self.events
            .send(Event::Devices(devices.as_ref().ok().cloned()));
        devices.map(|_| ())
    }

    async fn play_on(&self, device: &str) -> Result<()> {
        let moved = self.spotify.play_on(device).await;
        moved.context(Failed("Couldn't play on that device"))
    }

    async fn quality(&self) {
        // It cannot be chosen until it is known.
        match self.read_quality().await {
            Ok(quality) => self.events.send(Event::Quality(quality)),
            Err(error) => log::warn!("{error:#}"),
        }
    }

    async fn read_quality(&self) -> Result<Quality> {
        let soloist = soloist::device_id(&self.store.root().join(SOLOIST)).await?;
        self.spotify.quality(&soloist).await
    }

    async fn set_quality(&self, quality: Quality) -> Result<()> {
        let result = self.write_quality(quality).await;
        if result.is_err() {
            // The window shows the new one already.
            self.quality().await;
        }
        result.context(Failed("Quality was not changed."))
    }

    async fn write_quality(&self, quality: Quality) -> Result<()> {
        let soloist = soloist::device_id(&self.store.root().join(SOLOIST)).await?;
        self.spotify.set_quality(&soloist, quality).await
    }

    async fn sound_devices(&self) -> Result<Vec<Device>> {
        tokio::task::spawn_blocking(sound::devices).await?
    }

    /// The window knows the large cover of saved albums already.
    async fn album(&self, uri: &str) -> Result<()> {
        self.list(uri).await?;
        let saved: Vec<Album> = self.store.read(ALBUMS).unwrap_or_default();
        if saved.iter().any(|album| album.uri == uri) {
            return Ok(());
        }
        let mut details = self.spotify.albums(&[uri.to_owned()]).await?;
        if let Some(album) = details.remove(uri) {
            self.events.send(Event::Album(album));
        }
        Ok(())
    }

    async fn artist(&self, uri: &str) -> Result<()> {
        let music = async {
            self.list(uri).await?;
            let found = Found {
                albums: self.spotify.albums_by(uri).await?,
                ..Found::default()
            };
            self.show_found(uri, found);
            Ok(())
        };
        let (music, banner) = tokio::join!(music, self.spotify.banner(uri));
        match banner {
            Ok(Some(picture)) => self.events.send(Event::Banner {
                artist: uri.to_owned(),
                picture,
            }),
            Ok(None) => {}
            // The page does without it.
            Err(error) => log::warn!("the banner of {uri}: {error:#}"),
        }
        music
    }

    async fn songs_by(&self, artist: &str) -> Result<()> {
        let songs = self.spotify.songs_by(artist).await?;
        self.events.send(Event::SongsBy {
            artist: artist.to_owned(),
            songs,
        });
        Ok(())
    }

    /// Waits for earlier changes, but not for ever.
    async fn change<T>(&self, change: impl Future<Output = Result<T>>) -> Result<T> {
        in_turn(&self.playlist_changes, change).await
    }

    /// The window shows it as done already. Once no more changes are under way,
    /// it is told how they went.
    async fn save(&self, item: &LibraryItem, saved: bool) -> Result<()> {
        self.saves_under_way.fetch_add(1, Ordering::Relaxed);
        let change = async {
            match item {
                LibraryItem::Album(album) => {
                    self.spotify.set_saved(&album.uri, saved).await?;
                    let albums = self.store.read(ALBUMS).unwrap_or_default();
                    let albums = with_saved(albums, album, saved, |album| &album.uri);
                    self.store.write(ALBUMS, &albums)
                }
                LibraryItem::Artist(artist) => {
                    self.spotify.set_saved(&artist.uri, saved).await?;
                    let artists = self.store.read(ARTISTS).unwrap_or_default();
                    let artists = with_saved(artists, artist, saved, |artist| &artist.uri);
                    self.store.write(ARTISTS, &artists)
                }
                LibraryItem::Show(show) => {
                    self.spotify.set_saved(&show.uri, saved).await?;
                    let shows = self.store.read(SHOWS).unwrap_or_default();
                    let shows = with_saved(shows, show, saved, |show| &show.uri);
                    self.store.write(SHOWS, &shows)
                }
            }
        };
        let result = in_turn(&self.library, change).await;
        if self.saves_under_way.fetch_sub(1, Ordering::Relaxed) == 1 {
            let albums = self.store.read(ALBUMS).unwrap_or_default();
            self.events.send(Event::Albums(albums));
            let artists = self.store.read(ARTISTS).unwrap_or_default();
            self.events.send(Event::Artists(artists));
            let shows = self.store.read(SHOWS).unwrap_or_default();
            self.events.send(Event::Shows(shows));
        }
        result.context(Failed(if saved {
            "It was not saved."
        } else {
            "It was not removed."
        }))
    }

    async fn like(&self, song: &Track, liked: bool) -> Result<()> {
        self.likes_under_way.fetch_add(1, Ordering::Relaxed);
        let change = async {
            self.spotify.set_saved(&song.uri, liked).await?;
            let saved = self.store.read(LIKED_SONGS).unwrap_or_default();
            let songs = with_like(saved, song, liked);
            self.store.write(LIKED_SONGS, &songs)
        };
        let result = in_turn(&self.liked_songs, change).await;
        if self.likes_under_way.fetch_sub(1, Ordering::Relaxed) == 1 {
            let songs = self.store.read(LIKED_SONGS).unwrap_or_default();
            self.show(LIKED_SONGS, songs);
        }
        result.context(Failed(if liked {
            "The song was not added to your liked songs."
        } else {
            "The song is still in your liked songs."
        }))
    }

    async fn create_playlist(&self, name: &str, songs: &[String]) -> Result<()> {
        self.change(self.spotify.create_playlist(name, songs))
            .await
            .context(Failed("The playlist was not created."))?;
        self.playlists().await
    }

    /// Refuses a song the playlist already has.
    async fn delete_playlists(&self, playlists: &[String]) -> Result<()> {
        let delete = async {
            // If it fails, there is nothing to put back.
            let mut last = self.last_deleted.lock().await;
            last.clear();
            *last = self.spotify.delete_playlists(playlists).await?;
            Ok(())
        };
        if let Err(error) = self.change(delete).await {
            self.show_saved_playlists();
            return Err(error.context(Failed("Nothing was deleted.")));
        }
        self.playlists().await
    }

    async fn restore_playlists(&self) -> Result<()> {
        let restore = async {
            let places = std::mem::take(&mut *self.last_deleted.lock().await);
            if places.is_empty() {
                return Ok(());
            }
            self.spotify.restore_playlists(&places).await
        };
        if let Err(error) = self.change(restore).await {
            self.show_saved_playlists();
            return Err(error.context(Failed("The playlists were not put back.")));
        }
        self.playlists().await
    }

    async fn change_folder(&self, change: &FolderChange) -> Result<()> {
        // What was read before it must not be shown after it.
        let _turn = self.playlist_reads.lock().await;
        let result = self.change(self.spotify.change_folders(change)).await;
        self.events.send(Event::FolderChangeIsOver);
        result.context(Failed("The folder was not changed in Spotify."))
    }

    fn show_saved_playlists(&self) {
        if let Some(saved) = self.store.read(PLAYLISTS) {
            self.events.send(Event::Playlists(saved));
        }
    }

    async fn add_songs(&self, playlist: &str, added: &[String]) -> Result<()> {
        let (is_added, songs) = self
            .change(self.add_missing(playlist, added))
            .await
            .context(Failed("Nothing was added to the playlist."))?;
        let told = if is_added {
            Event::TookSong(playlist.to_owned())
        } else {
            Event::Refused(playlist.to_owned())
        };
        self.events.send(told);
        // The window looks in the saved copy before the next song is added.
        let saved = self.store.read(playlist).unwrap_or_default();
        self.show_with_details(playlist, saved, songs).await?;
        if !is_added {
            return Ok(());
        }
        self.playlists().await
    }

    /// False when the playlist already has all of them. Asks Spotify, as the
    /// saved copy may be old. Gives the songs that are in it afterwards.
    async fn add_missing(&self, playlist: &str, added: &[String]) -> Result<(bool, Vec<String>)> {
        let mut songs = self.spotify.songs(playlist).await?;
        let missing = missing_from(&songs, added);
        if missing.is_empty() {
            return Ok((false, songs));
        }
        self.spotify.add_songs(playlist, &missing).await?;
        songs.extend(missing);
        Ok((true, songs))
    }

    /// The window has taken the songs away already. Those that are still in
    /// the playlist come back if this fails.
    async fn remove_songs(&self, playlist: &str, songs: &[String]) -> Result<()> {
        let remove = async {
            let mut removed = self.last_removal.lock().await;
            removed.clear();
            // One change and one saved list, however many songs they are.
            let places = self.spotify.remove_songs(playlist, songs).await?;
            let mut saved: Vec<Track> = self.store.read(playlist).unwrap_or_default();
            for (song, places) in songs.iter().zip(places) {
                let index = saved.iter().position(|track| track.uri == *song);
                removed.push(Removal {
                    playlist: playlist.to_owned(),
                    song: song.clone(),
                    places,
                    index: index.unwrap_or(saved.len()),
                });
                saved.retain(|track| track.uri != *song);
            }
            self.store.write(playlist, &saved)
        };
        if let Err(error) = self.change(remove).await {
            self.show_saved(playlist);
            return Err(error.context(Failed("Not everything was removed from the playlist.")));
        }
        self.playlists().await
    }

    /// The window shows them already. They go away again if this fails. The
    /// one removed last goes back first, so that each finds its place.
    async fn put_back(&self, playlist: &str, songs: &[Track]) -> Result<()> {
        let put_back = async {
            let mut removed = self.last_removal.lock().await;
            let mut back = Vec::new();
            while let Some(removal) = removed.pop() {
                let song = songs.iter().find(|song| song.uri == removal.song);
                // It was not removed after all, or from another playlist.
                if let Some(song) = song.filter(|_| removal.playlist == playlist) {
                    back.push((song, removal));
                }
            }
            if back.is_empty() {
                return Ok(());
            }
            // One change and one saved list, however many songs they are.
            let places: Vec<Vec<Place>> = back
                .iter_mut()
                .map(|(_, removal)| std::mem::take(&mut removal.places))
                .collect();
            self.spotify.put_back(playlist, &places).await?;
            let mut saved: Vec<Track> = self.store.read(playlist).unwrap_or_default();
            for (song, removal) in back {
                saved.insert(removal.index.min(saved.len()), song.clone());
            }
            self.store.write(playlist, &saved)
        };
        let result = self.change(put_back).await;
        self.show_saved(playlist);
        result.context(Failed("Not everything was put back in the playlist."))?;
        self.playlists().await
    }

    fn show_saved(&self, list: &str) {
        self.show(list, self.store.read(list).unwrap_or_default());
    }

    /// Shows the saved list at once, then what Spotify has now.
    async fn list(&self, uri: &str) -> Result<()> {
        let saved: Option<Vec<Track>> = self.store.read(uri);
        let is_whole = saved
            .as_ref()
            .is_some_and(|saved| saved.iter().all(|track| track.links.is_some()));
        let saved = saved.unwrap_or_default();
        if !saved.is_empty() {
            self.show(uri, saved.clone());
        }
        if !uri.starts_with(PLAYLIST) {
            let songs = self.spotify.songs(uri).await?;
            return self.show_with_details(uri, saved, songs).await;
        }

        let started = Instant::now();
        let known = self.synced_revision(uri).filter(|_| is_whole);
        let read = self.spotify.playlist_songs_since(uri, known.as_deref());
        let Some(playlist) = read.await? else {
            log::info!("{uri} is unchanged, found out in {:?}", started.elapsed());
            if saved.is_empty() {
                // The window waits for an answer.
                self.show(uri, saved);
            }
            return Ok(());
        };
        let count = playlist.songs.len();
        log::info!("{uri}: {count} songs read in {:?}", started.elapsed());
        self.show_with_details(uri, saved, playlist.songs).await?;
        self.remember_revision(uri, playlist.revision).await
    }

    /// The revision of the playlist that its saved songs are from.
    fn synced_revision(&self, playlist: &str) -> Option<Vec<u8>> {
        let mut revisions: HashMap<String, Vec<u8>> = self.store.read(REVISIONS)?;
        revisions.remove(playlist)
    }

    async fn remember_revision(&self, playlist: &str, revision: Vec<u8>) -> Result<()> {
        let _turn = self.revisions.lock().await;
        let mut revisions: HashMap<String, Vec<u8>> =
            self.store.read(REVISIONS).unwrap_or_default();
        revisions.insert(playlist.to_owned(), revision);
        self.store.write(REVISIONS, &revisions)
    }

    /// Saves and shows `songs`, which Spotify says are in the list now. Details
    /// are only asked for where `saved` has none.
    async fn show_with_details(
        &self,
        uri: &str,
        saved: Vec<Track>,
        songs: Vec<String>,
    ) -> Result<()> {
        let is_same = songs.iter().eq(saved.iter().map(|track| &track.uri));
        if is_same && saved.iter().all(|track| track.links.is_some()) {
            if saved.is_empty() {
                // The window waits for an answer.
                self.show(uri, saved);
            }
            return Ok(());
        }
        let mut known: HashMap<String, Track> = saved
            .into_iter()
            .map(|track| (track.uri.clone(), track))
            .collect();
        let unknown: Vec<String> = songs
            .iter()
            .filter(|uri| known.get(*uri).is_none_or(|track| track.links.is_none()))
            .cloned()
            .collect();
        known.extend(self.spotify.tracks(&unknown).await?);

        let tracks: Vec<Track> = songs
            .iter()
            .filter_map(|uri| known.get(uri).cloned())
            .collect();
        self.store.write(uri, &tracks)?;
        self.show(uri, tracks);
        Ok(())
    }

    fn show(&self, list: &str, tracks: Vec<Track>) {
        self.events.send(Event::Tracks {
            list: list.to_owned(),
            tracks,
        });
    }

    fn show_found(&self, list: &str, found: Found) {
        self.events.send(Event::Found {
            list: list.to_owned(),
            found,
        });
    }

    async fn cover<Image: Send + 'static>(
        &self,
        id: &str,
        decode: fn(&[u8]) -> Result<Image>,
    ) -> Result<Image> {
        let _download = self.cover_downloads.acquire().await?;
        if id.starts_with("https://") {
            // Only search results have these, so they are not kept on disk.
            let bytes = self.spotify.picture(id).await?;
            return tokio::task::spawn_blocking(move || decode(&bytes)).await?;
        }
        let path = self.store.cover_path(id)?;
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(_) => {
                let bytes = self.spotify.cover(id).await?;
                write_whole(&path, &bytes)?;
                bytes
            }
        };
        let decoded = tokio::task::spawn_blocking(move || decode(&bytes)).await?;
        decoded.inspect_err(|_| {
            // Damaged on disk: the next request downloads it again.
            let _ = fs::remove_file(&path);
        })
    }

    fn show_cover(&self, id: &str, image: ColorImage) {
        self.events.send(Event::Cover {
            id: id.to_owned(),
            image,
        });
    }
}

/// Waits for others to be done, but not for ever.
async fn in_turn<T>(turns: &Mutex<()>, change: impl Future<Output = Result<T>>) -> Result<T> {
    let in_turn = async {
        let _turn = turns.lock().await;
        change.await
    };
    timeout(LONGEST_CHANGE, in_turn)
        .await
        .context("Spotify did not answer in time")?
}

/// The newest come first.
pub fn with_like(songs: Vec<Track>, song: &Track, liked: bool) -> Vec<Track> {
    with_saved(songs, song, liked, |song| &song.uri)
}

/// The newest first.
pub fn with_saved<Item: Clone>(
    mut items: Vec<Item>,
    item: &Item,
    saved: bool,
    uri: fn(&Item) -> &str,
) -> Vec<Item> {
    items.retain(|known| uri(known) != uri(item));
    if saved {
        items.insert(0, item.clone());
    }
    items
}

/// Gives playlists without a picture the covers they had. Returns those whose
/// songs have changed since.
fn reuse_covers(playlists: &mut [Playlist], saved: &[Playlist]) -> Vec<String> {
    let mut changed = Vec::new();
    for playlist in playlists
        .iter_mut()
        .filter(|playlist| playlist.covers.is_empty())
    {
        let before = saved.iter().find(|saved| saved.uri == playlist.uri);
        if let Some(before) = before {
            playlist.covers.clone_from(&before.covers);
        }
        if before.is_none_or(|before| before.revision != playlist.revision) {
            changed.push(playlist.uri.clone());
        }
    }
    changed
}

struct Banner {
    picture: ColorImage,
    /// Small and blurred, for around the picture.
    glow: ColorImage,
}

/// Pictures come from the network: one that claims to be huge is refused
/// instead of filling the memory.
fn picture(bytes: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY_FOR_A_PICTURE);
    reader.limits(limits);
    Ok(reader.decode()?)
}

fn decode_banner(bytes: &[u8]) -> Result<Banner> {
    let mut image = picture(bytes).context("decoding a banner")?;
    if image.width() > WIDEST_BANNER {
        image = image.resize(WIDEST_BANNER, WIDEST_BANNER, FilterType::Triangle);
    }
    let glow = image.resize(GLOW_SIZE, GLOW_SIZE, FilterType::Triangle);
    Ok(Banner {
        glow: texture(glow.blur(GLOW_BLUR)),
        picture: texture(image),
    })
}

/// Always a square, cut from the middle: portraits come in any shape, and music
/// videos have a wide picture instead of a cover, many times as large.
pub fn decode(bytes: &[u8]) -> Result<ColorImage> {
    let mut image = picture(bytes).context("decoding a cover")?;
    let side = image.width().min(image.height()).min(LARGEST_COVER);
    if (image.width(), image.height()) != (side, side) {
        image = image.resize_to_fill(side, side, FilterType::Triangle);
    }
    Ok(texture(image))
}

fn texture(image: DynamicImage) -> ColorImage {
    let image = image.into_rgb8();
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgb(size, image.as_raw())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn only_changed_playlists_without_a_picture_need_a_new_collage() {
        let playlist = |uri: &str, cover: &str, revision: &str| Playlist {
            uri: uri.into(),
            covers: Vec::from_iter((!cover.is_empty()).then(|| cover.to_owned())),
            revision: revision.into(),
            ..Playlist::default()
        };
        let saved = [
            playlist("same", "old", "1"),
            playlist("edited", "old", "1"),
            playlist("picture", "old", "1"),
        ];
        let mut playlists = [
            playlist("same", "", "1"),
            playlist("edited", "", "2"),
            playlist("picture", "own", "2"),
            playlist("new", "", "1"),
        ];
        assert_eq!(reuse_covers(&mut playlists, &saved), ["edited", "new"]);
        let covers = playlists.map(|playlist| playlist.covers.concat());
        assert_eq!(covers, ["old", "old", "own", ""]);
    }

    #[test]
    fn a_liked_song_is_there_once_and_first() {
        let song = |uri: &str| Track {
            uri: uri.into(),
            ..Track::default()
        };
        let after = |songs: &[&str], changed: &str, liked| -> String {
            let songs = songs.iter().map(|uri| song(uri)).collect();
            let songs = with_like(songs, &song(changed), liked);
            songs.into_iter().map(|song| song.uri).collect()
        };
        assert_eq!(after(&["a", "b"], "c", true), "cab");
        assert_eq!(after(&["a", "b"], "b", true), "ba");
        assert_eq!(after(&["a", "b"], "a", false), "b");
        assert_eq!(after(&["a"], "x", false), "a");
        assert_eq!(after(&[], "x", true), "x");
    }

    #[test]
    fn every_cover_is_a_square_that_is_cut_and_not_squeezed() {
        let png = |width, height| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(width, height)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            bytes.into_inner()
        };
        let size = |bytes: &[u8]| {
            let image = decode(bytes).unwrap();
            (image.width(), image.height())
        };
        assert_eq!(size(&png(1280, 720)), (300, 300));
        assert_eq!(size(&png(64, 64)), (64, 64));
        assert_eq!(size(&png(160, 107)), (107, 107));
        assert_eq!(size(&png(107, 160)), (107, 107));
        assert_eq!(size(&png(200, 900)), (200, 200));

        // A white band on the left and right, which the cut takes away.
        let wide = image::RgbImage::from_fn(200, 100, |x, _| {
            image::Rgb(if (50..150).contains(&x) {
                [0; 3]
            } else {
                [255; 3]
            })
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        wide.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let cut = decode(bytes.get_ref()).unwrap();
        assert!(
            cut.pixels()
                .iter()
                .all(|pixel| *pixel == egui::Color32::BLACK)
        );
    }

    #[test]
    fn a_banner_keeps_its_shape() {
        let size = |width: u32, height: u32| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            DynamicImage::new_rgb8(width, height)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            let banner = decode_banner(bytes.get_ref()).unwrap();
            assert!(banner.glow.resolution().iter().all(|side| *side <= 64));
            banner.picture.resolution()
        };
        assert_eq!(size(2560, 1000), [1280, 500]);
        assert_eq!(size(640, 640), [640, 640]);
        assert!(decode_banner(b"no picture").is_err());
    }

    #[test]
    fn only_the_songs_a_playlist_lacks_are_added_and_each_once() {
        let songs =
            |uris: &[&str]| -> Vec<String> { uris.iter().map(|uri| (*uri).to_owned()).collect() };
        let in_it = songs(&["a", "b"]);
        let missing = |added: &[&str]| missing_from(&in_it, &songs(added));
        assert_eq!(missing(&["c", "a", "d", "c", "b"]), ["c", "d"]);
        assert!(missing(&["a", "b", "a"]).is_empty());
        assert!(missing(&[]).is_empty());
        assert_eq!(
            missing(&["", "A", " a"]),
            ["", "A", " a"],
            "only the same URI"
        );
        assert_eq!(missing_from(&[], &songs(&["x", "x"])), ["x"]);
    }

    #[test]
    fn the_user_is_spared_the_details_of_a_failed_change() {
        let error = anyhow::anyhow!("400 Bad Request").context(Failed("It was not added."));
        let told = error.downcast_ref::<Failed>().unwrap().to_string();
        assert_eq!(told, "It was not added. Please try again in a moment.");
        assert!(format!("{error:#}").ends_with("400 Bad Request"));
    }

    #[test]
    fn closing_ends_the_worker_even_if_soloist_cannot_start() {
        let root = std::env::temp_dir().join(format!("riddim-shutdown-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        // A folder cannot be started. If it were missing, it would be downloaded.
        fs::create_dir_all(root.join(SOLOIST).join(soloist::EXECUTABLE)).unwrap();
        let (worker, thread) = Worker::start(
            store,
            egui::Context::default(),
            None,
            Options::default(),
            None,
            Wanted::default(),
            Tone::default(),
        )
        .unwrap();
        let problem = worker.events.recv_timeout(Duration::from_secs(10));
        assert!(matches!(problem, Ok(Event::PlayerProblem(Some(_)))));

        drop(worker);

        let deadline = Instant::now() + Duration::from_secs(10);
        while !thread.is_finished() {
            assert!(Instant::now() < deadline, "the worker is still running");
            thread::sleep(Duration::from_millis(20));
        }
        fs::remove_dir_all(root).unwrap();
    }
}
