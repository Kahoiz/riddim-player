//! The window. Every click changes the screen in the same frame; the worker
//! catches up behind it.

mod arrival;
mod artist_page;
mod columns;
mod drawer;
mod finding;
mod first_click;
mod flyout;
mod header;
mod heart;
mod history;
mod home_page;
mod in_tray;
mod leaving;
mod list_page;
mod lyrics_page;
#[cfg(target_os = "macos")]
mod menu_bar;
mod options_page;
mod phantom;
mod queue_page;
mod record_size;
mod resizing;
mod restart_banner;
mod side_panel;
mod song_ahead;
mod title_bar;
mod undo;
mod whats_new;

use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, FontData, FontFamily, FontId, Id, Key, Layout,
    Rect, Role, ScrollArea, Sense, TextStyle, TextureHandle, TextureId, Ui, UiBuilder, Vec2,
    WidgetInfo,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
    pos2,
    scroll_area::ScrollBarVisibility,
    vec2,
};

use arrival::Arrival;
use artist_page::ArtistPages;
use columns::{Columns, NAMES_HEIGHT};
use drawer::Drawer;
use finding::Finding;
use first_click::{Awaited, FirstClick};
use flyout::Flyout;
use history::History;
use home_page::HomePage;
use in_tray::InTray;
use leaving::Leaving;
use lyrics_page::LyricsPage;
use options_page::TypedKey;
use phantom::Phantom;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use restart_banner::Restart;
use serde::Deserialize;
use undo::Removed;

use crate::{
    add_to_home,
    collection::{Collection, DraggedSong, Opened},
    covers::{self, Covers},
    crossfade::Crossfade,
    devices::Listed,
    discord::{self, Listening},
    folder_page, found,
    home::{HOME, Home, Item, Kind, NEW_RELEASES, RATED, Rated, Recents},
    icons::{self, Icon},
    landing,
    liking::{self, Goal},
    links::{self, Pointed},
    mark,
    model::{Account, Album, Found, LIKED_SONGS, List, Playlist, Show, Track},
    motion::{self, Entrance, Way},
    play_button,
    player::{Clock, Command, Playback, UpNext},
    plays::{PLAYS, Plays},
    quality::Quality,
    queue::{Options, Repeat},
    ratings::{Rating, Ratings},
    search::{SEARCH, is_search},
    selection::{Pick, Selection},
    settings::Settings,
    sidebar, slider,
    soloist::Wanted,
    sound::{Device, Sound},
    speed,
    spotify::{is_artist, is_episode, is_show},
    stars,
    store::Store,
    updates::Notes,
    vinyl::{Held, Label, LabelPicture, Place, Vinyl, Wear},
    wheel::Wheel,
    widgets::{MENU_HEIGHT, paint_cover, paint_focus, paint_row, pressed, pressed_with_keys},
    window_size::SizeKeeper,
    worker::{About, Event, Request, Worker, with_like},
};
#[cfg(windows)]
use crate::{
    pictures::Colors,
    taskbar::{Button, Taskbar},
};

/// Where a song is told to be before it ends, at the latest.
const NEAR_THE_END: Duration = Duration::from_secs(30);
/// Where a song that begins again is first seen.
const AT_THE_START: Duration = Duration::from_secs(10);
const OPTIONS: &str = "playback-options";
const RATINGS: &str = "ratings";
const VOLUME: &str = "volume";
const PLAYER_HEIGHT: f32 = 76.0;
pub use title_bar::replace_title_bar;

pub const SMALLEST_WINDOW: Vec2 = vec2(820.0, 452.0);
const SONG_HEIGHT: f32 = 48.0;
const COMPACT_SONG_HEIGHT: f32 = 28.0;
const COVER_SIZE: f32 = 38.0;
const ROW_PADDING: f32 = 6.0;
const VINYL_SIZE: f32 = 62.0;
/// In the place of the small record.
const PLAYING_COVER_SIZE: f32 = 54.0;
/// Of the song that plays.
const NAMES_WIDTH: f32 = 190.0;
/// The part of the sidebar a large record may fill.
const RECORD_SHARE: f32 = 0.4;
const RECORD_GAP: f32 = 8.0;
const DIVIDER: Vec2 = vec2(17.0, 20.0);
const VOLUME_WIDTH: f32 = 90.0;
const TIME_SIZE: f32 = 12.0;
const TIME_HEIGHT: f32 = 24.0;
const QUALITY_SIZE: f32 = 11.0;
const CLOCK_REFRESH: Duration = Duration::from_millis(250);
/// How long the song just chosen stays on screen while Soloist catches up.
const CLICK_WINS_FOR: Duration = Duration::from_secs(4);
/// How long typing has to pause before a search starts.
const TYPING_PAUSE: Duration = Duration::from_millis(200);
/// How long a problem stays at least, once other requests work again.
const PROBLEM_IS_READ_IN: Duration = Duration::from_secs(6);
const SLOW_FRAME: Duration = Duration::from_millis(16);

pub struct App {
    worker: Option<Worker>,
    worker_thread: Option<JoinHandle<()>>,
    store: Store,
    started: Instant,
    drew_first_frame: bool,

    collection: Collection,
    home: Arc<Home>,
    recents: Arc<Recents>,
    rated: Arc<Rated>,
    plays: Plays,
    /// The song whose play was counted last, and where it was last seen.
    counted: Option<(String, Duration)>,
    /// The rated songs the worker was asked about since Riddim opened.
    rated_asked: HashSet<String>,
    /// When the worker last could not tell about them.
    rated_failed: Option<Instant>,
    /// What the followed artists released last, newest first.
    new_releases: Arc<Vec<Item>>,
    new_releases_asked: Option<Instant>,
    home_page: HomePage,
    phantom: Phantom,
    /// Playlists that have shaken before Spotify has answered.
    refused_early: HashSet<String>,
    page: Page,
    history: History,
    drawer: Drawer,
    page_turned: Instant,
    entrance: Entrance,
    arrival: Arrival,
    /// An artist's albums come after the songs.
    found_entrance: Option<Entrance>,
    artist_pages: ArtistPages,
    /// By album, for those opened without being saved.
    opened_albums: HashMap<String, Album>,
    /// By podcast, for those opened without being followed.
    opened_shows: HashMap<String, Show>,
    /// Playlists of others that a search has led to.
    found_playlists: HashMap<String, Playlist>,
    search: Search,
    finding: Finding,
    /// The buttons are beside it.
    name_ends_at: f32,
    tracks: Vec<Track>,
    /// The liked songs, wherever they are shown.
    liked: HashSet<String>,
    leaving: Vec<Leaving>,
    removed: Option<Removed>,
    found: Found,
    selected: Option<usize>,
    /// The songs on the page that are picked, as in a file manager.
    picked: Selection,
    /// The queued songs that are picked, by their ids: the same song can be
    /// queued twice.
    picked_in_queue: Selection,
    ratings: Ratings,

    playback: Option<Playback>,
    /// Of Riddim itself, once it is known.
    volume: Option<u8>,
    saved_volume: Option<u8>,
    up_next: UpNext,
    lyrics: LyricsPage,
    clicked: Option<(String, Instant)>,
    first_click: Option<FirstClick>,
    awaited: Option<Awaited>,
    seeking: Option<f32>,
    options: Options,
    settings: Settings,
    settings_are_unsaved: bool,
    /// What Soloist was started with.
    sound_in_use: Sound,
    equalizer_is_deaf: bool,
    sound_devices: Vec<Device>,
    /// None until Spotify has told.
    crossfade: Option<Crossfade>,
    /// None until Spotify has told.
    quality: Option<Quality>,
    /// How fast podcasts play, once Spotify has told.
    speed: Option<f32>,
    /// How the music that another device or app started is shuffled and
    /// repeated. Shown in place of `options` while Riddim follows it.
    followed_options: Option<Options>,
    /// Where the hearts of the picked songs on screen are, as of this frame.
    hearts_of_picked: HashMap<String, egui::Pos2>,
    /// The episode the speed was last asked for, to ask again with the next
    /// one if Spotify did not tell.
    asked_speed_for: Option<String>,
    /// Where the account can play, once Spotify has told.
    devices: crate::devices::Listed,
    devices_are_open: bool,
    /// The notes of the releases, while they are shown.
    whats_new: Option<Vec<Notes>>,
    in_tray: InTray,
    /// The panel of the tray icon, while it is open.
    flyout: Option<Flyout>,
    /// The colour the icon of the window has now.
    icon_color: Option<egui::Color32>,
    typed_key: TypedKey,
    /// To type another limit. The one before counts until then.
    song_cache_is_emptied: bool,
    /// What the smallest size of the window was last measured in.
    size_of_window: f32,
    size_keeper: SizeKeeper,
    account: Option<Account>,
    soloist_version: Option<String>,
    restart: Restart,
    #[cfg(windows)]
    taskbar: Option<Taskbar>,
    vinyl: Vinyl,
    /// Where the record lies while it is in the player.
    small_record: Rect,
    wheel: Wheel,
    covers: Covers,
    player_problem: Option<String>,
    library_problem: Option<Problem>,
}

/// What the large part of the window shows.
#[derive(Clone, PartialEq)]
enum Page {
    Home,
    Songs(List),
    Folder(String),
    Lyrics,
}

impl Page {
    fn shows(&self, list_uri: &str) -> bool {
        matches!(self, Self::Songs(list) if list.uri == list_uri)
    }
}

#[derive(Default)]
struct Search {
    text: String,
    due: Option<Instant>,
    /// Waiting for Spotify to answer.
    running: bool,
    /// What to go back to when the search box is emptied.
    before: Option<Page>,
}

/// Something of the library that went wrong, as the page tells it.
struct Problem {
    told: String,
    /// `None` when it was no request that failed.
    about: Option<About>,
    since: Instant,
    /// Another request has worked since.
    is_outlived: bool,
}

impl Problem {
    fn new(told: String, about: Option<About>) -> Self {
        Self {
            told,
            about,
            since: Instant::now(),
            is_outlived: false,
        }
    }
}

impl App {
    pub fn new(
        creation: &eframe::CreationContext<'_>,
        store: Store,
        started: Instant,
        starts_in_tray: bool,
    ) -> anyhow::Result<Self> {
        let context = &creation.egui_ctx;
        let settings = Settings::saved_in(&store);
        settings.apply(context);
        context.add_font(font());
        let options: Options = store.read(OPTIONS).unwrap_or_default();
        let volume = saved_volume(&store);
        let (worker, worker_thread) = Worker::start(
            store.clone(),
            context.clone(),
            window_handle(creation),
            options,
            volume,
            Wanted {
                sound: settings.sound.clone(),
                song_cache: settings.song_cache,
                new_key: None,
            },
            settings.tone,
        )?;
        let mut app = Self {
            worker: Some(worker),
            worker_thread: Some(worker_thread),
            started,
            drew_first_frame: false,
            collection: Collection::new(store.clone())?,
            home: Arc::new(saved_home(&store)?),
            recents: Arc::new(Recents::read(|name| store.read(name))),
            rated: Arc::new(Rated::new(store.read(RATED).unwrap_or_default())),
            plays: store.read(PLAYS).unwrap_or_default(),
            counted: None,
            rated_asked: HashSet::new(),
            rated_failed: None,
            new_releases: Arc::new(store.read(NEW_RELEASES).unwrap_or_default()),
            new_releases_asked: None,
            home_page: HomePage::default(),
            phantom: Phantom::default(),
            refused_early: HashSet::new(),
            page: Page::Songs(List::liked_songs()),
            history: History::default(),
            drawer: Drawer::default(),
            page_turned: Instant::now(),
            entrance: Entrance::new(Way::AtOnce),
            arrival: Arrival::default(),
            found_entrance: None,
            artist_pages: ArtistPages::default(),
            opened_albums: HashMap::new(),
            opened_shows: HashMap::new(),
            found_playlists: HashMap::new(),
            search: Search::default(),
            finding: Finding::default(),
            name_ends_at: 0.0,
            tracks: Vec::new(),
            liked: HashSet::new(),
            leaving: Vec::new(),
            removed: None,
            found: Found::default(),
            selected: None,
            picked: Selection::default(),
            picked_in_queue: Selection::default(),
            ratings: store.read_own(RATINGS)?.unwrap_or_default(),
            playback: None,
            volume,
            saved_volume: volume,
            up_next: UpNext::default(),
            lyrics: LyricsPage::default(),
            clicked: None,
            first_click: None,
            awaited: None,
            seeking: None,
            options,
            sound_in_use: settings.sound.clone(),
            equalizer_is_deaf: false,
            restart: Restart::new(settings.song_cache),
            sound_devices: Vec::new(),
            devices: crate::devices::Listed::Awaited,
            devices_are_open: false,
            speed: None,
            followed_options: None,
            hearts_of_picked: HashMap::new(),
            asked_speed_for: None,
            crossfade: None,
            quality: None,
            whats_new: None,
            icon_color: None,
            in_tray: InTray::nowhere(),
            flyout: None,
            typed_key: TypedKey::default(),
            song_cache_is_emptied: false,
            settings,
            settings_are_unsaved: false,
            size_of_window: 1.0,
            size_keeper: SizeKeeper::new(&store),
            account: None,
            soloist_version: None,
            #[cfg(windows)]
            taskbar: window_handle(creation).and_then(|window| attach_to_taskbar(window, context)),
            vinyl: Vinyl::default(),
            small_record: Rect::NOTHING,
            wheel: Wheel::new(),
            covers: Covers::default(),
            player_problem: None,
            library_problem: None,
            store,
        };
        app.request(Request::Playlists);
        app.request(Request::Albums);
        app.request(Request::Artists);
        app.request(Request::Shows);
        app.request(Request::Crossfade);
        app.ask_whats_new();
        app.go_to_tray(&creation.egui_ctx);
        if starts_in_tray {
            app.start_in_tray();
        }
        app.arrange_rated();
        app.ask_for_new_releases();
        if app.settings.opens_at_startup {
            // It may have been moved since.
            app.request(Request::OpenAtStartup(true));
        }
        app.start();
        Ok(app)
    }

    /// With what the user has put on the front page, if there is anything.
    fn start(&mut self) {
        let liked_songs = List::liked_songs();
        if self.home.modules.is_empty() {
            self.open(Page::Songs(liked_songs));
            return;
        }
        self.liked = uris_of(&self.saved_tracks(&liked_songs.uri));
        self.refresh(&liked_songs.uri, None);
        self.turn_to(Page::Home, Way::AtOnce);
    }

    /// A window with no worker behind it.
    #[cfg(any(test, feature = "smoothness-test"))]
    pub fn offline(store: Store, tracks: Vec<Track>, covers: Covers) -> anyhow::Result<Self> {
        let playback = tracks.first().map(|track| Playback {
            track: track.clone(),
            list: None,
            clock: Clock {
                playing: true,
                position: Duration::ZERO,
                at: Instant::now(),
                speed: 1.0,
            },
            volume: 50,
            is_here: true,
            quality: None,
            overlap: None,
        });
        let volume = saved_volume(&store);
        let settings = Settings::saved_in(&store);
        Ok(Self {
            worker: None,
            worker_thread: None,
            started: Instant::now(),
            drew_first_frame: false,
            collection: Collection::new(store.clone())?,
            home: Arc::new(saved_home(&store)?),
            recents: Arc::new(Recents::read(|name| store.read(name))),
            rated: Arc::new(Rated::new(store.read(RATED).unwrap_or_default())),
            plays: store.read(PLAYS).unwrap_or_default(),
            counted: None,
            rated_asked: HashSet::new(),
            rated_failed: None,
            new_releases: Arc::new(store.read(NEW_RELEASES).unwrap_or_default()),
            new_releases_asked: None,
            home_page: HomePage::default(),
            phantom: Phantom::default(),
            refused_early: HashSet::new(),
            page: Page::Songs(List::liked_songs()),
            history: History::default(),
            drawer: Drawer::default(),
            page_turned: Instant::now(),
            entrance: Entrance::new(Way::AtOnce),
            arrival: Arrival::default(),
            found_entrance: None,
            artist_pages: ArtistPages::default(),
            opened_albums: HashMap::new(),
            opened_shows: HashMap::new(),
            found_playlists: HashMap::new(),
            search: Search::default(),
            finding: Finding::default(),
            name_ends_at: 0.0,
            tracks,
            liked: HashSet::new(),
            leaving: Vec::new(),
            removed: None,
            found: Found::default(),
            selected: None,
            picked: Selection::default(),
            picked_in_queue: Selection::default(),
            ratings: store.read_own(RATINGS)?.unwrap_or_default(),
            playback,
            volume,
            saved_volume: volume,
            up_next: UpNext::default(),
            lyrics: LyricsPage::default(),
            clicked: None,
            first_click: None,
            awaited: None,
            seeking: None,
            options: store.read(OPTIONS).unwrap_or_default(),
            sound_in_use: settings.sound.clone(),
            equalizer_is_deaf: false,
            restart: Restart::new(settings.song_cache),
            sound_devices: Vec::new(),
            devices: crate::devices::Listed::Awaited,
            devices_are_open: false,
            speed: None,
            followed_options: None,
            hearts_of_picked: HashMap::new(),
            asked_speed_for: None,
            crossfade: None,
            quality: None,
            whats_new: None,
            icon_color: None,
            in_tray: InTray::nowhere(),
            flyout: None,
            typed_key: TypedKey::default(),
            song_cache_is_emptied: false,
            settings,
            settings_are_unsaved: false,
            size_of_window: 1.0,
            size_keeper: SizeKeeper::new(&store),
            account: None,
            soloist_version: None,
            #[cfg(windows)]
            taskbar: None,
            vinyl: Vinyl::default(),
            small_record: Rect::NOTHING,
            wheel: Wheel::new(),
            covers,
            player_problem: None,
            library_problem: None,
            store,
        })
    }

    fn request(&self, request: Request) {
        if let Some(worker) = &self.worker {
            // Fails only while the app closes.
            let _ = worker.requests.send(request);
        }
    }

    fn command(&self, command: Command) {
        if let Some(worker) = &self.worker {
            let _ = worker.player.send(command);
        }
    }

    /// Songs are only awaited in a list that was never seen before.
    fn arrival_in(&self, list: &str) -> Arrival {
        if self.tracks.is_empty() && self.store.read::<Vec<Track>>(list).is_none() {
            Arrival::Awaited
        } else {
            Arrival::WithPage
        }
    }

    /// `shown` spares the worker sending the saved copy that is on the page.
    fn refresh(&self, list: &str, shown: Option<Vec<String>>) {
        self.request(match list.strip_prefix(SEARCH) {
            Some(query) => Request::Search {
                list: list.to_owned(),
                query: query.to_owned(),
            },
            None => Request::List {
                uri: list.to_owned(),
                shown,
            },
        });
    }

    /// What to mark in the sidebar: the folder when that is a step back.
    fn current(&self) -> &str {
        match (self.history.step_back(), &self.page) {
            (Some(Page::Folder(folder)), _) | (_, Page::Folder(folder)) => folder,
            (_, Page::Songs(list)) => &list.uri,
            (_, Page::Home) => HOME,
            (_, Page::Lyrics) => "",
        }
    }

    fn saved_tracks(&self, list: &str) -> Vec<Track> {
        let mut tracks: Vec<Track> = self.store.read(list).unwrap_or_default();
        self.arrange(list, &mut tracks);
        tracks
    }

    /// With the songs in the order they are saved in, which is how the worker
    /// knows the copy it need not send.
    fn saved_tracks_and_order(&self, list: &str) -> (Vec<Track>, Vec<String>) {
        let mut tracks: Vec<Track> = self.store.read(list).unwrap_or_default();
        let order = tracks.iter().map(|track| track.uri.clone()).collect();
        self.arrange(list, &mut tracks);
        (tracks, order)
    }

    fn arrange(&self, list: &str, tracks: &mut [Track]) {
        if self.ratings.sorts(list) {
            self.ratings.sort(tracks);
        }
    }

    /// Keeps earlier results on screen until the new ones are here.
    fn search(&mut self) {
        self.search.due = None;
        let query = self.search.text.trim().to_owned();
        if query.is_empty() {
            if let Some(before) = self.search.before.clone() {
                self.open(before);
            }
            return;
        }
        let uri = format!("{SEARCH}{query}");
        if self.page.shows(&uri) {
            return;
        }
        self.refresh(&uri, None);
        let list = List {
            uri,
            name: format!("“{query}”"),
        };
        if self.search.before.is_none() {
            self.leave();
            self.history.is_step = false;
            self.search.before = Some(self.page.clone());
        }
        self.page = Page::Songs(list);
        self.first_click = None;
        self.selected = None;
        self.search.running = true;
        if self.tracks.is_empty() && self.found.is_empty() {
            self.entrance = Entrance::new(Way::AtOnce);
            self.arrival = Arrival::Awaited;
        }
    }

    fn play(&mut self, index: usize) {
        if let Page::Songs(list) = &self.page {
            self.play_songs(&list.uri.clone(), self.tracks.clone(), index);
        }
    }

    fn play_songs(&mut self, list: &str, songs: Vec<Track>, index: usize) {
        let Some(track) = songs.get(index).cloned() else {
            return;
        };
        self.awaited = None;
        let list = list.to_owned();
        self.show_at_once(track, Some(list.clone()));
        if is_artist(&list) {
            // Only the popular ones are here.
            self.request(Request::SongsBy(list.clone()));
        }
        self.command(Command::Play { list, songs, index });
    }

    fn show_at_once(&mut self, track: Track, list: Option<String>) {
        let now = Instant::now();
        self.clicked = Some((track.uri.clone(), now));
        self.playback = Some(Playback {
            track,
            list,
            clock: Clock {
                playing: true,
                position: Duration::ZERO,
                at: now,
                speed: 1.0,
            },
            volume: self.volume.unwrap_or(100),
            is_here: true,
            quality: None,
            overlap: None,
        });
        self.remember_played();
        self.count_play();
    }

    /// Not while the slider is dragged, which changes it many times a second.
    fn save_volume(&mut self, context: &egui::Context) {
        if self.volume == self.saved_volume || context.input(|input| input.pointer.any_down()) {
            return;
        }
        // Tried only once, as the next change tries again.
        self.saved_volume = self.volume;
        if let Err(error) = self.store.write(VOLUME, &self.volume) {
            log::error!("volume: {error:#}");
            self.tell_problem(format!("The volume was not saved: {error:#}"));
        }
    }

    /// The icon of the window, which its button in the taskbar shows too, takes
    /// the accent while Riddim runs. Once, and not all along a drag in the picker.
    fn wear_accent(&mut self, context: &egui::Context) {
        let accent = context.global_style().visuals.hyperlink_color;
        let is_held = context.input(|input| input.pointer.any_down());
        if self.icon_color == Some(accent) || is_held {
            return;
        }
        self.icon_color = Some(accent);
        let [red, green, blue, _] = accent.to_array();
        let icon = Arc::new(mark::icon([red, green, blue]));
        self.tray_wears([red, green, blue]);
        #[cfg(windows)]
        if let Some(taskbar) = &self.taskbar
            && let Err(error) = taskbar.wear([red, green, blue])
        {
            log::warn!("{error:#}");
        }
        context.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon)));
    }

    fn keep_window_size(&mut self, context: &egui::Context) {
        if let Err(error) = self.size_keeper.follow(context, &self.store) {
            log::error!("size of the window: {error:#}");
        }
    }

    fn position_of(&self, uri: &str) -> Option<usize> {
        self.tracks.iter().position(|track| track.uri == uri)
    }

    fn toggle(&mut self) {
        let Some(playback) = &mut self.playback else {
            self.play(self.selected.unwrap_or(0));
            return;
        };
        let playing = !playback.clock.playing;
        playback.clock = Clock {
            playing,
            position: playback.clock.now(),
            at: Instant::now(),
            speed: playback.clock.speed,
        };
        self.command(if playing {
            Command::Resume
        } else {
            Command::Pause
        });
    }

    #[cfg(windows)]
    fn taskbar_buttons(&mut self, context: &egui::Context) {
        let clicked = self.taskbar.as_ref().map(Taskbar::take_clicked);
        for button in clicked.unwrap_or_default() {
            match button {
                Button::Previous => self.command(Command::Previous),
                Button::Toggle => self.toggle(),
                Button::Next => self.command(Command::Next),
            }
        }
        if let Some(taskbar) = &self.taskbar {
            let playback = self.playback.as_ref();
            let is_playing = playback.is_some_and(|playback| playback.clock.playing);
            taskbar.show(is_playing, colors_of_buttons(context));
        }
    }

    fn receive(&mut self, context: &egui::Context) {
        let Some(worker) = &self.worker else {
            return;
        };
        let events: Vec<Event> = worker.events.try_iter().collect();
        for event in events {
            match event {
                Event::Playlists(playlists) => {
                    self.collection.set_playlists(playlists);
                    self.refresh_home();
                }
                Event::SpotifyFolders(folders) => {
                    let followed = self.collection.follow_folders(folders);
                    self.report_unsaved(followed.map(|()| None));
                }
                Event::FolderChangeIsOver => {
                    if self.collection.folder_change_is_over() {
                        self.request(Request::Playlists);
                    }
                }
                Event::Albums(albums) => self.collection.set_albums(albums),
                Event::Artists(artists) => self.collection.set_artists(artists),
                Event::Shows(shows) => self.collection.set_shows(shows),
                Event::Show(show) => {
                    self.opened_shows.insert(show.uri.clone(), show);
                }
                Event::Account(account) => self.account = Some(account),
                Event::SoloistVersion(version) => self.soloist_version = Some(version),
                Event::Updated(installed) => {
                    self.restart.installed = Some(installed);
                    self.restart.is_put_off = false;
                }
                Event::ApiKey(is_saved) => self.key_is_saved(is_saved),
                Event::SoundDevices(devices) => self.sound_devices = devices,
                Event::Crossfade(crossfade) => self.crossfade = Some(crossfade),
                Event::Quality(quality) => self.quality = Some(quality),
                Event::Devices(devices) => {
                    self.devices = match devices {
                        Some(devices) => Listed::Known(devices),
                        None => Listed::Failed,
                    }
                }
                Event::Speed(speed) => self.speed = Some(speed),
                Event::WhatsNew(notes) => self.hear_whats_new(notes),
                Event::RatedSongs(songs) => self.learn_rated(songs),
                Event::RatedSongsFailed(songs) => self.ask_for_rated_again(&songs),
                Event::NewReleases(albums) => self.hear_new_releases(&albums),
                Event::Album(album) => {
                    self.opened_albums.insert(album.uri.clone(), album);
                }
                Event::Tracks { list, mut tracks } => {
                    if self.learn_songs_for_home(&list, &tracks) {
                        continue;
                    }
                    if list == LIKED_SONGS {
                        self.liked = uris_of(&tracks);
                    }
                    self.arrange(&list, &mut tracks);
                    self.play_awaited(&list, &tracks);
                    if !self.page.shows(&list) {
                        continue;
                    }
                    self.search.running = false;
                    self.replace_tracks(tracks);
                    if matches!(self.arrival, Arrival::Awaited) {
                        self.arrival = Arrival::Later(Entrance::new(Way::AtOnce));
                    }
                }
                Event::SongsBy { artist, songs } => {
                    self.command(Command::Extend {
                        list: artist,
                        songs,
                    });
                }
                Event::Found { list, mut found } if self.page.shows(&list) => {
                    if let Some(query) = list.strip_prefix(SEARCH) {
                        found.playlists =
                            self.collection.with_own_playlists(query, found.playlists);
                    }
                    for playlist in &found.playlists {
                        self.found_playlists
                            .insert(playlist.uri.clone(), playlist.clone());
                    }
                    if self.found.is_empty() {
                        self.found_entrance = Some(Entrance::new(Way::AtOnce));
                    }
                    self.found = found;
                }
                Event::Found { list, found } => {
                    self.learn_lists_for_home(&list, &found);
                }
                Event::Banner { artist, picture } => {
                    self.artist_pages.set_banner(artist, picture);
                }
                Event::Portrait(artist) => self.show_portrait(&artist),
                Event::Refused(playlist) => {
                    if !self.refused_early.remove(&playlist) {
                        self.collection.refuse(playlist);
                    }
                }
                Event::TookSong(playlist) => {
                    self.refused_early.remove(&playlist);
                    self.collection.took_song(context, playlist);
                }
                Event::Cover { id, image } => self.covers.loaded(context, id, image),
                Event::CoverFailed(id) => self.covers.failed(&id, Instant::now()),
                Event::CoverSkipped(id) => self.covers.skipped(&id),
                Event::Lyrics { song, lyrics } => self.lyrics.learn(&song, lyrics),
                Event::Playback(playback) => self.hear(playback),
                Event::UpNext(up_next) => self.up_next = up_next,
                Event::FollowedOptions(options) => self.followed_options = Some(options),
                Event::Chosen { track, list } => self.show_at_once(track, list),
                Event::PlayerProblem(problem) => self.player_problem = problem,
                Event::EqualizerIsDeaf(is_deaf) => self.equalizer_is_deaf = is_deaf,
                Event::LibraryProblem {
                    about,
                    problem: Some(told),
                } => {
                    self.stop_waiting_for(about);
                    self.library_problem = Some(Problem::new(told, Some(about)));
                }
                Event::LibraryProblem {
                    about,
                    problem: None,
                } => self.library_worked(about),
            }
        }
        self.forget_outlived_problem(context);
    }

    /// Only what the request that failed was to bring.
    fn stop_waiting_for(&mut self, failed: About) {
        match failed {
            About::Search => self.search.running = false,
            About::Songs => self.awaited = None,
            About::Other(_) => return,
        }
        if matches!(self.arrival, Arrival::Awaited) {
            self.arrival = Arrival::WithPage;
        }
    }

    fn tell_problem(&mut self, told: String) {
        self.library_problem = Some(Problem::new(told, None));
    }

    /// A request of the same kind ends the problem at once. One of another kind
    /// tells nothing about it, but it must not stay for ever either.
    fn library_worked(&mut self, worked: About) {
        let Some(problem) = &mut self.library_problem else {
            return;
        };
        if problem.about == Some(worked) {
            self.library_problem = None;
            return;
        }
        problem.is_outlived = true;
    }

    /// Not at once, or a request that fails next to one that works would never
    /// be seen to fail.
    fn forget_outlived_problem(&mut self, context: &egui::Context) {
        let outlived = self.library_problem.as_ref();
        let Some(problem) = outlived.filter(|problem| problem.is_outlived) else {
            return;
        };
        match PROBLEM_IS_READ_IN.checked_sub(problem.since.elapsed()) {
            Some(left) => context.request_repaint_after(left),
            None => self.library_problem = None,
        }
    }

    fn replace_tracks(&mut self, tracks: Vec<Track>) {
        let selected = self
            .selected
            .and_then(|index| self.tracks.get(index))
            .map(|track| track.uri.clone());
        self.tracks = tracks;
        self.selected = selected.and_then(|uri| self.position_of(&uri));
    }

    fn hear(&mut self, mut playback: Playback) {
        if playback.is_here {
            self.volume = Some(playback.volume);
        }
        if let Some((uri, at)) = &self.clicked {
            if *uri != playback.track.uri && at.elapsed() < CLICK_WINS_FOR {
                return;
            }
            self.clicked = None;
        }
        // Soloist does not name covers the way the library does.
        if let Some(known) = self
            .tracks
            .iter()
            .find(|track| track.uri == playback.track.uri)
            .or(self
                .playback
                .as_ref()
                .map(|shown| &shown.track)
                .filter(|track| track.uri == playback.track.uri))
        {
            playback.track = known.as_played(playback.track);
        }
        self.playback = Some(playback);
        self.remember_played();
        self.count_play();
        self.tell_discord();
    }

    fn tell_discord(&self) {
        let Some(worker) = &self.worker else {
            return;
        };
        let shown = self.playback.as_ref();
        let shown = shown.filter(|_| self.settings.shows_in_discord);
        let listening = shown.and_then(|it| Listening::to(it, SystemTime::now()));
        discord::tell(&worker.discord, listening);
    }

    fn keys(&mut self, context: &egui::Context) {
        if context.text_edit_focused() {
            return;
        }
        let (space, enter, up, down) = context.input(|input| {
            (
                input.key_pressed(Key::Space),
                input.key_pressed(Key::Enter),
                input.key_pressed(Key::ArrowUp),
                input.key_pressed(Key::ArrowDown),
            )
        });
        // They press the button that Tab has led to.
        let is_button_focused = context.memory(|memory| memory.focused()).is_some();
        if space && !is_button_focused {
            self.toggle();
        }
        if !matches!(self.page, Page::Songs(_)) || self.drawer.is_open() {
            return;
        }
        if let (true, Some(index)) = (enter && !is_button_focused, self.selected) {
            self.play(index);
        }
        if up || down {
            self.artist_pages.fold();
            self.selected = self.song_beside_selected(down);
            self.picked.clear();
        }
        if context.input(|input| input.key_pressed(Key::Escape)) {
            self.picked.clear();
        }
    }

    /// The one below or above it, among those that are shown.
    fn song_beside_selected(&self, below: bool) -> Option<usize> {
        let found = self.found_songs();
        let count = found.as_ref().map_or(self.tracks.len(), Vec::len);
        let row = match (&found, self.selected) {
            (Some(found), Some(selected)) => found.iter().position(|index| *index == selected),
            (None, selected) => selected,
            (Some(_), None) => None,
        };
        let row = match (row, below) {
            (Some(row), true) => row + 1,
            (Some(row), false) => row.saturating_sub(1),
            (None, true) => 0,
            (None, false) => return None,
        };
        let row = row.min(count.checked_sub(1)?);
        Some(found.map_or(row, |found| found[row]))
    }

    fn sidebar(&mut self, ui: &mut Ui, openness: f32) {
        let way = self.record_way(ui.ctx());
        if way == 0.0 {
            self.lists(ui, openness);
            return;
        }
        let area = ui.available_rect_before_wrap();
        let size = area.width().min(area.height() * RECORD_SHARE);
        let above = area.with_max_y(area.bottom() - way * (size + RECORD_GAP));
        self.lists(
            &mut ui.new_child(UiBuilder::new().max_rect(above)),
            openness,
        );
        let center = pos2(area.center().x, area.bottom() - RECORD_GAP - size / 2.0);
        let large = Rect::from_center_size(center, Vec2::splat(size));
        if way < 1.0 {
            self.moving_record(ui, large, way);
        } else {
            self.record(ui, large);
            self.record_size_button(ui, large);
        }
    }

    /// With the cover of the song that plays.
    fn record(&mut self, ui: &Ui, area: Rect) {
        let is_large = area.width() > VINYL_SIZE;
        let ahead = self.song_ahead();
        // Its pictures take a while to come.
        let next_label = ahead
            .as_ref()
            .map(|ahead| self.label_for(ui, &ahead.next, is_large));
        let ahead = ahead.filter(|ahead| {
            let until_landed = ahead.until_landed;
            until_landed.is_some_and(|until| self.vinyl.change(ahead.change, until))
        });
        if ahead.is_none() {
            self.vinyl.end_change();
        }
        let next = ahead.as_ref().map(|ahead| ahead.next.clone());
        let on_record = next.or_else(|| self.playback.clone());
        let on_record = on_record.as_ref();
        let list = on_record.and_then(|playback| self.playlist_on_record(playback));
        let label = next_label.filter(|_| ahead.is_some()).unwrap_or_else(|| {
            on_record.map_or(Label::Picture(None), |playback| {
                self.label_for(ui, playback, is_large)
            })
        });
        let is_playing = on_record.is_some_and(|playback| playback.clock.playing);
        let look = match on_record {
            Some(playback) if self.settings.random_vinyl => {
                self.vinyl.random_look(&playback.track, list.as_deref())
            }
            _ => self.settings.vinyl,
        };
        let wear = on_record.map_or(Wear::default(), |playback| self.wear_of(&playback.track));
        self.vinyl.show(ui, area, (look, wear), label, is_playing);
        if self.settings.shows_pickup {
            // It is down just as the next song begins.
            let landing = self.next_song();
            let landing = landing.filter(|landing| landing.seconds <= motion::SWING);
            let (playback, progress) = match (&landing, &ahead) {
                (Some(landing), _) => (Some(&landing.next), Some(0.0)),
                (None, Some(_)) => (self.playback.as_ref(), None),
                (None, None) => (self.playback.as_ref(), Some(self.song_progress())),
            };
            let song = playback.map(|playback| playback.track.uri.as_str());
            // Not while it lands for the next song or waits beside the record.
            let follows_song = landing.is_none() && ahead.is_none();
            let length = self.playback.as_ref().map(Playback::duration);
            let length = length.filter(|length| follows_song && !length.is_zero());
            let held = self
                .vinyl
                .pickup
                .show(ui, area, song, progress, length.is_some());
            if let (Some(held), Some(length)) = (held, length) {
                self.seek_with_pickup(held, length);
            }
        }
    }

    /// From 0 to 1.
    fn song_progress(&self) -> f32 {
        self.playback.as_ref().map_or(0.0, |playback| {
            let position = playback.clock.now().as_secs_f32();
            let position = self.seeking.unwrap_or(position);
            position / playback.duration().as_secs_f32().max(1.0)
        })
    }

    /// If its picture is wanted and there is one.
    fn playlist_on_record(&self, playback: &Playback) -> Option<String> {
        let list = playback.list.as_ref()?;
        let playlist = self.known_playlist(list);
        let has_picture =
            list == LIKED_SONGS || playlist.is_some_and(|playlist| !playlist.covers.is_empty());
        let is_wanted = self.settings.label == LabelPicture::Playlist;
        (is_wanted && has_picture).then(|| list.clone())
    }

    fn label_for(&mut self, ui: &Ui, playback: &Playback, is_large: bool) -> Label {
        match self.playlist_on_record(playback).as_deref() {
            Some(LIKED_SONGS) => Label::Picture(Some(self.vinyl.heart(ui))),
            Some(list) => self.label_of_playlist(list, is_large),
            None => Label::Picture(self.cover_of(Some(playback), is_large)),
        }
    }

    fn label_of_playlist(&mut self, list: &str, is_large: bool) -> Label {
        let covers = self.known_playlist(list);
        let covers = covers.map_or_else(Vec::new, |playlist| playlist.covers.clone());
        match covers.as_slice() {
            [first, second, third, fourth] => Label::Collage(
                [first, second, third, fourth].map(|id| self.cover_in_size(id, is_large)),
            ),
            covers => {
                let id = covers.first();
                Label::Picture(id.and_then(|id| self.cover_in_size(id, is_large)))
            }
        }
    }

    fn cover_of(&mut self, playback: Option<&Playback>, is_large: bool) -> Option<TextureHandle> {
        let id = playback?.track.cover.as_deref()?;
        self.cover_in_size(id, is_large)
    }

    fn cover_in_size(&mut self, id: &str, is_large: bool) -> Option<TextureHandle> {
        let large = covers::large_version(id).filter(|_| is_large);
        // For the song that plays or the next one, so the worker never leaves
        // them out.
        let mut cover = |id: &str| {
            let texture = self.covers.get(id, |id, _| {
                if let Some(worker) = &self.worker {
                    let _ = worker.requests.send(Request::Cover(id.to_owned(), None));
                }
            });
            texture.cloned()
        };
        let shown = large.as_deref().and_then(&mut cover);
        // The small one fills in until the large one is here.
        shown.or_else(|| cover(id))
    }

    fn lists(&mut self, ui: &mut Ui, openness: f32) {
        let clicked = self.first_click.as_ref().map(|click| &click.list.uri);
        let current = clicked.map_or(self.current(), String::as_str).to_owned();
        let (covers, worker) = (&mut self.covers, &self.worker);
        let mut cover = |id: &str| cover(covers, worker, Some(id));
        let mut requests = Vec::new();
        let playing = self.playback.as_ref().and_then(|it| it.list.as_deref());
        let opened = sidebar::show(
            ui,
            &mut self.collection,
            &current,
            playing,
            openness,
            &mut cover,
            &mut |request| requests.push(request),
        );
        for request in requests {
            match request {
                Request::Like { songs, .. } => self.like_dropped(ui.ctx(), songs),
                Request::AddSongs { playlist, songs } => {
                    self.add_songs(ui.ctx(), playlist, songs);
                }
                request => self.request(request),
            }
        }
        for change in self.collection.take_folder_changes() {
            self.request(Request::ChangeFolder(change));
        }
        if let Some(opened) = self.report_unsaved(opened) {
            self.obey_click(ui.ctx(), opened, false);
        }
    }

    fn report_unsaved(&mut self, result: anyhow::Result<Option<Opened>>) -> Option<Opened> {
        result.unwrap_or_else(|error| {
            log::error!("folders: {error:#}");
            self.tell_problem(format!("Your folders were not saved: {error:#}"));
            None
        })
    }

    fn main_area(&mut self, ui: &mut Ui) {
        if matches!(self.page, Page::Lyrics) {
            self.color_from_cover(ui);
        }
        if matches!(self.page, Page::Songs(_)) && is_clicked_beside(ui, ui.max_rect()) {
            self.picked.clear();
            self.selected = None;
        }
        ui.add_space(6.0);
        self.hear_finding(ui);
        self.name_ends_at = header::show(self, ui);
        self.entrance.advance(ui.ctx());
        if let Some(entrance) = &mut self.found_entrance {
            entrance.advance(ui.ctx());
        }
        if let Arrival::Later(entrance) = &mut self.arrival {
            entrance.advance(ui.ctx());
        }
        let offset = vec2(self.entrance.page_offset(), 0.0);
        let area = ui.available_rect_before_wrap().translate(offset);
        let place = UiBuilder::new().scope_id(Id::unique("page")).max_rect(area);
        let ui = &mut ui.new_child(place);
        ui.multiply_opacity(self.entrance.page_opacity());
        match self.page.clone() {
            Page::Songs(list) => {
                self.songs_heading(ui, &list);
                self.problems(ui);
                self.songs(ui, &list);
            }
            Page::Home => self.home_page(ui),
            Page::Lyrics => self.lyrics_page(ui),
            Page::Folder(uri) => match self.collection.folder(&uri).cloned() {
                Some(folder) => {
                    header::name_row(ui, self.name_ends_at, |ui| header::name(ui, &folder.name));
                    self.problems(ui);
                    let (covers, worker) = (&mut self.covers, &self.worker);
                    let mut cover = |id: &str| cover(covers, worker, Some(id));
                    let opened = folder_page::show(ui, &mut self.collection, &folder, &mut cover);
                    if let Some(opened) = self.report_unsaved(opened) {
                        self.obey_click(ui.ctx(), opened, true);
                    }
                }
                // It was removed.
                None => self.turn_to(Page::Songs(List::liked_songs()), Way::AtOnce),
            },
        }
    }

    fn songs_heading(&mut self, ui: &mut Ui, list: &List) {
        if is_artist(&list.uri) || is_search(&list.uri) {
            header::name_row(ui, self.name_ends_at, |ui| self.name_of_list(ui, list));
            return;
        }
        self.list_heading(ui, list);
    }

    fn name_of_list(&mut self, ui: &mut Ui, list: &List) {
        if self.history.step_back().is_some() && icons::button(ui, Icon::Back, 12.0, "Back") {
            self.go_back();
            return;
        }
        if is_artist(&list.uri) {
            ui.multiply_opacity(self.artist_pages.heading_opacity());
        }
        header::name(ui, &list.name);
        let is_known = !matches!(self.arrival, Arrival::Awaited) || self.search.running;
        if is_search(&list.uri) && is_known {
            ui.weak(self.summary());
        }
    }

    fn sort_by_rating(&mut self, list: &str, sorted: bool) {
        self.ratings.set_sorted(list, sorted);
        self.save_ratings();
        self.replace_tracks(self.saved_tracks(list));
    }

    /// Leaves the song where it is, even in a sorted list, so that it does not
    /// jump away from the pointer.
    fn rate(&mut self, song: &str, rating: Option<Rating>) {
        self.ratings.rate(song, rating);
        self.save_ratings();
        let known = self.tracks.iter().find(|track| track.uri == song);
        self.learn_rated(known.cloned().into_iter().collect());
    }

    /// Saved once, however many they are.
    fn rate_several(&mut self, songs: Vec<Track>, rating: Option<Rating>) {
        for song in &songs {
            self.ratings.rate(&song.uri, rating);
        }
        self.save_ratings();
        self.learn_rated(songs);
    }

    fn save_ratings(&mut self) {
        if let Err(error) = self.store.write(RATINGS, &self.ratings) {
            log::error!("ratings: {error:#}");
            self.tell_problem(format!("Your ratings were not saved: {error:#}"));
        }
    }

    fn problems(&self, ui: &mut Ui) {
        let library_problem = self.library_problem.as_ref();
        let library_problem = library_problem.map(|problem| &problem.told);
        for problem in [self.player_problem.as_ref(), library_problem]
            .into_iter()
            .flatten()
        {
            ui.colored_label(ui.visuals().warn_fg_color, problem);
        }
        ui.add_space(4.0);
    }

    fn summary(&self) -> String {
        if self.search.running {
            "Searching…".into()
        } else if self.search.before.is_some() && self.tracks.is_empty() {
            "No songs found".into()
        } else if matches!(&self.page, Page::Songs(list) if is_show(&list.uri)) {
            count(self.tracks.len(), "episode")
        } else {
            count(self.tracks.len(), "song")
        }
    }

    fn songs(&mut self, ui: &mut Ui, list: &List) {
        // An artist's albums come later, and must not move the songs.
        let is_plain_list = self.found.is_empty() && !is_artist(&list.uri);
        let is_awaited = matches!(self.arrival, Arrival::Awaited);
        if is_plain_list && (is_awaited || !self.tracks.is_empty()) {
            self.column_names(ui, list, "Songs");
        }
        let mut grey_area = ui.available_rect_before_wrap();
        if is_artist(&list.uri) {
            self.unfold_banner(ui, list);
            grey_area.min.y += self.artist_pages.banner_height()
                + NAMES_HEIGHT
                + 2.0 * ui.spacing().item_spacing.y;
        }
        self.grey_rows(ui, grey_area);
        let scroll = ScrollArea::vertical().id_salt(&list.uri).auto_shrink(false);
        let height = self.song_height();
        let click = if is_plain_list {
            // After the names of the columns, where it is typed and the songs are sorted.
            let found = self.found_songs();
            let found = found.as_deref();
            let count = found.map_or(self.tracks.len(), <[usize]>::len);
            if found.is_some() && count == 0 {
                ui.add_space(ROW_PADDING);
                ui.horizontal(|ui| {
                    ui.add_space(ROW_PADDING);
                    ui.weak("Nothing found");
                });
            }
            let rows = scroll.show_rows(ui, height, count, |ui, rows| {
                self.song_rows(ui, list, rows, found)
            });
            rows.inner
        } else {
            let bar = if self.artist_pages.is_folded() {
                ScrollBarVisibility::VisibleWhenNeeded
            } else {
                ScrollBarVisibility::AlwaysHidden
            };
            let scroll = scroll.scroll_bar_visibility(bar);
            let page = scroll.show(ui, |ui| self.songs_and_found(ui, list));
            self.artist_pages
                .set_scrolled(page.state.clamped_offset().y);
            page.inner
        };
        if let Some((index, click)) = click {
            self.obey(ui.ctx(), list, index, click);
        }
    }

    /// These lists are short, so every row is laid out.
    fn songs_and_found(&mut self, ui: &mut Ui, list: &List) -> Option<(usize, SongClick)> {
        let is_artist = is_artist(&list.uri);
        let mut opened = None;
        if is_artist {
            self.banner(ui, list);
        } else {
            opened = self.show_found(ui);
            ui.add_space(8.0);
        }
        let mut click = None;
        if !self.tracks.is_empty() {
            let name = if is_artist { "Popular songs" } else { "Songs" };
            self.column_names(ui, list, name);
            let found = self.found_songs();
            let count = found.as_ref().map_or(self.tracks.len(), Vec::len);
            click = self.song_rows(ui, list, 0..count, found.as_deref());
        }
        if is_artist {
            ui.add_space(8.0);
            opened = self.releases(ui, list);
        }
        if let Some(opened) = opened {
            self.obey_click(ui.ctx(), opened, true);
            return None;
        }
        click
    }

    fn show_found(&mut self, ui: &mut Ui) -> Option<Opened> {
        if self.found.is_empty() {
            return None;
        }
        let entrance = self.found_entrance.as_ref();
        let opacity = entrance.map_or(1.0, Entrance::progress);
        let (covers, worker) = (&mut self.covers, &self.worker);
        let mut cover = |id: &str| cover(covers, worker, Some(id));
        let shown = ui.scope(|ui| {
            ui.multiply_opacity(opacity);
            found::show(ui, &self.found, &mut cover)
        });
        shown.inner
    }

    fn song_height(&self) -> f32 {
        song_height(self.settings.compact)
    }

    /// The click that turned the page may be the first half of a double click.
    fn is_page_new(&self, ui: &Ui) -> bool {
        let longest = ui.options(|options| options.input_options.max_double_click_delay);
        self.page_turned.elapsed().as_secs_f64() < longest
    }

    fn song_rows(
        &mut self,
        ui: &mut Ui,
        list: &List,
        rows: Range<usize>,
        found: Option<&[usize]>,
    ) -> Option<(usize, SongClick)> {
        self.advance_leaving(ui.ctx(), &list.uri);
        let mut clicked = None;
        let is_page_new = self.is_page_new(ui);
        let playing = self
            .playback
            .as_ref()
            .map(|playback| playback.track.uri.as_str());
        let is_compact = self.settings.compact;
        ui.multiply_opacity(self.songs_opacity());
        let count = found.map_or(self.tracks.len(), <[usize]>::len);
        let index_of = |row: usize| found.map_or(row, |found| found[row]);
        // Songs that are not shown may have been between two rows.
        let after = |row: usize| row.checked_sub(1).map_or(0, |above| index_of(above) + 1);
        let is_last_shown = rows.end == count;
        if self.collection.has_several_picked() {
            // Only one kind is picked at a time.
            self.picked.clear();
        }
        self.hearts_of_picked.clear();
        let mut gaps = Vec::new();
        let mut picking = None;
        for row in rows {
            let index = index_of(row);
            gaps.extend(self.leave_gaps(ui, after(row)..=index));
            let track = &self.tracks[index];
            let look = RowLook {
                selected: self.selected == Some(index) || self.picked.contains(&track.uri),
                playing: playing == Some(track.uri.as_str()),
                rating: self.ratings.get(&track.uri),
                is_liked: self.liked.contains(&track.uri),
                is_compact,
                can_be_played: true,
                is_among_picked: self.picked.len() > 1 && self.picked.contains(&track.uri),
            };
            let cover = if is_compact {
                None
            } else {
                cover(&mut self.covers, &self.worker, track.cover.as_deref())
            };
            let song_row = song_row(ui, track, cover, look, &list.uri);
            let is_among_several = self.picked.len() > 1 && self.picked.contains(&track.uri);
            if let Some(pick) = pick_by(ui, &song_row, is_among_several) {
                picking = Some((index, pick));
            }
            let SongRow {
                response,
                mut click,
                is_on_button,
                heart,
                ..
            } = song_row;
            if is_among_several {
                self.hearts_of_picked.insert(track.uri.clone(), heart);
            }
            if response.drag_started() {
                let picked = if is_among_several {
                    self.picked_songs()
                } else {
                    Vec::new()
                };
                response.dnd_set_drag_payload(DraggedSong {
                    song: track.clone(),
                    queued: Vec::new(),
                    picked,
                });
            }
            if response.double_clicked() && !is_on_button && !is_page_new {
                click = Some(SongClick::Play);
            }
            response.context_menu(|ui| {
                let playlists = self.collection.editable_playlists();
                let follows = self.up_next.follows;
                click = song_menu(ui, track, &playlists, &list.uri, look.is_liked, follows)
                    .or(click.take());
            });
            clicked = click.map(|click| (index, click)).or(clicked);
        }
        if is_last_shown {
            gaps.extend(self.leave_gaps(ui, after(count)..=self.tracks.len()));
        }
        for (which, area) in gaps {
            self.leaving_row(ui, which, area);
        }
        if let Some((index, pick)) = picking {
            self.pick_song(index, pick, found);
        }
        clicked
    }

    /// Ctrl adds a song or takes it out, and Shift takes all up to it.
    fn pick_song(&mut self, index: usize, pick: Pick, found: Option<&[usize]>) {
        let Some(uri) = self.tracks.get(index).map(|track| track.uri.clone()) else {
            return;
        };
        let uri_at = |index: &usize| self.tracks.get(*index).map(|track| track.uri.clone());
        let shown: Vec<String> = match found {
            Some(found) => found.iter().filter_map(uri_at).collect(),
            None => self.tracks.iter().map(|track| track.uri.clone()).collect(),
        };
        self.picked.pick(&uri, pick, &shown);
        self.selected = Some(index);
        self.collection.drop_picked();
        self.picked_in_queue.clear();
    }

    /// In the order they are shown.
    fn picked_songs(&self) -> Vec<Track> {
        let picked = self
            .tracks
            .iter()
            .filter(|track| self.picked.contains(&track.uri));
        picked.cloned().collect()
    }

    /// What is chosen for one of several picked songs is done to all of them.
    fn obey_for_several(
        &mut self,
        context: &egui::Context,
        list: &List,
        songs: Vec<Track>,
        click: SongClick,
    ) {
        match click {
            SongClick::Remove => self.remove(context, list, songs),
            click => self.obey_about_several(context, songs, click),
        }
    }

    /// As `obey_about`, for several songs wherever they are shown.
    fn obey_about_several(&mut self, context: &egui::Context, songs: Vec<Track>, click: SongClick) {
        let uris = |songs: Vec<Track>| songs.into_iter().map(|song| song.uri).collect();
        match click {
            SongClick::AddTo(playlist) => self.add_songs(context, playlist, uris(songs)),
            SongClick::AddToNew => {
                if let Err(error) = self.collection.start_playlist(uris(songs)) {
                    log::error!("sidebar: {error:#}");
                }
            }
            // Each goes to the front, so the first one goes last.
            SongClick::PlayNext => {
                for song in songs.into_iter().rev() {
                    self.command(Command::PlayNext(song));
                }
            }
            SongClick::Rate(rating) => self.rate_several(songs, rating),
            SongClick::Like(liked) => {
                // Songs that leave the page with it are no longer there to pick.
                if !liked && self.page.shows(LIKED_SONGS) {
                    self.picked.clear();
                }
                self.like(context, songs, liked);
            }
            SongClick::AddToQueue => {
                for song in songs {
                    self.obey_about(context, song, SongClick::AddToQueue);
                }
            }
            SongClick::Play | SongClick::Open(_) | SongClick::Remove => {}
        }
    }

    fn obey(&mut self, context: &egui::Context, list: &List, index: usize, click: SongClick) {
        let Some(track) = self.tracks.get(index).cloned() else {
            return;
        };
        let is_for_one = matches!(click, SongClick::Play | SongClick::Open(_));
        let several = self.picked_songs();
        let is_among_them = several.iter().any(|picked| picked.uri == track.uri);
        if several.len() > 1 && is_among_them && !is_for_one {
            return self.obey_for_several(context, list, several, click);
        }
        match click {
            SongClick::Play => self.play(index),
            SongClick::Remove => self.remove(context, list, vec![track]),
            click => self.obey_about(context, track, click),
        }
    }

    /// One request for all of them, so that the worker saves them together.
    fn like(&mut self, context: &egui::Context, songs: Vec<Track>, liked: bool) {
        if liked {
            self.send_hearts(context, &songs);
        }
        for song in &songs {
            if !liked && self.page.shows(LIKED_SONGS) {
                self.slide_away(context, LIKED_SONGS, song);
            }
            self.show_like(song, liked);
        }
        self.ask_to_like(songs, liked);
    }

    /// From the pointer for one song. For several, from each of them that
    /// is on screen.
    fn send_hearts(&self, context: &egui::Context, songs: &[Track]) {
        if let [_] = songs {
            return liking::send_heart(context, Goal::LikedSongs);
        }
        let place = |song: &Track| self.hearts_of_picked.get(&song.uri).copied();
        let from: Vec<egui::Pos2> = songs.iter().filter_map(place).collect();
        liking::send_hearts(context, Goal::LikedSongs, &from);
    }

    fn ask_to_like(&self, songs: Vec<Track>, liked: bool) {
        if !songs.is_empty() {
            self.request(Request::Like { songs, liked });
        }
    }

    /// Shown at once. The worker tells when Spotify does not agree.
    fn show_like(&mut self, song: &Track, liked: bool) {
        if liked {
            self.liked.insert(song.uri.clone());
        } else {
            self.liked.remove(&song.uri);
        }
        if self.page.shows(LIKED_SONGS) {
            let mut songs = with_like(std::mem::take(&mut self.tracks), song, liked);
            self.arrange(LIKED_SONGS, &mut songs);
            self.tracks = songs;
            self.selected = None;
        }
    }

    /// Shakes for a song that is there already, as playlists do.
    fn like_dropped(&mut self, context: &egui::Context, songs: Vec<Track>) {
        let mut new = Vec::new();
        for song in songs {
            if self.liked.contains(&song.uri) {
                // It does not go there.
                landing::take(context);
                self.collection.refuse(LIKED_SONGS.to_owned());
                continue;
            }
            liking::land_heart(context);
            self.show_like(&song, true);
            new.push(song);
        }
        self.ask_to_like(new, true);
    }

    /// The saved copy tells at once whether the playlist has the song. Spotify
    /// is asked all the same, as that copy may be old.
    fn add_songs(&mut self, context: &egui::Context, playlist: String, songs: Vec<String>) {
        let saved: Vec<SavedSong> = self.store.read(&playlist).unwrap_or_default();
        let has = |song: &String| saved.iter().any(|known| known.uri == *song);
        if songs.iter().all(has) {
            // It does not go there.
            landing::take(context);
            self.collection.refuse(playlist.clone());
            self.refused_early.insert(playlist.clone());
        } else {
            self.refused_early.remove(&playlist);
        }
        self.request(Request::AddSongs { playlist, songs });
    }

    /// `list` has just been read into the page.
    fn learn_liked(&mut self, list: &str) {
        if list == LIKED_SONGS {
            self.liked = uris_of(&self.tracks);
        }
    }

    /// What a click on a song does wherever the song is shown.
    fn obey_about(&mut self, context: &egui::Context, track: Track, click: SongClick) {
        let song = track.uri.clone();
        match click {
            SongClick::Open(list) => self.open_from_here(Page::Songs(list)),
            SongClick::Rate(rating) => self.rate(&song, rating),
            SongClick::Like(liked) => self.like(context, vec![track], liked),
            SongClick::AddTo(playlist) => self.add_songs(context, playlist, vec![song]),
            SongClick::AddToNew => {
                if let Err(error) = self.collection.start_playlist(vec![song]) {
                    log::error!("sidebar: {error:#}");
                }
            }
            SongClick::PlayNext => self.command(Command::PlayNext(track)),
            SongClick::AddToQueue => self.command(Command::AddToQueue {
                song: track,
                before: None,
            }),
            SongClick::Play | SongClick::Remove => {}
        }
    }

    fn player(&mut self, ui: &mut Ui) {
        let Some(playback) = self.playback.clone() else {
            if self.record_place() != Place::Off {
                ui.horizontal_centered(|ui| self.small_picture(ui));
            }
            return;
        };
        if playback.clock.playing {
            ui.ctx().request_repaint_after(CLOCK_REFRESH);
        }
        ui.horizontal_centered(|ui| {
            self.now_playing(ui, &playback);
            self.buttons(ui, playback.clock.playing);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.volume_slider(ui, playback.volume);
                self.devices_button(ui, playback.is_here);
                if is_episode(&playback.track.uri) {
                    self.speed_button(ui, &playback.track.uri);
                }
                self.seek_slider(ui, &playback);
            });
        });
    }

    /// The record, or only the cover, beside the name of the song.
    fn small_picture(&mut self, ui: &mut Ui) {
        let way = self.record_way(ui.ctx());
        if way > 0.0 {
            self.leave_room_for_record(ui, way);
            return;
        }
        let (area, _) = ui.allocate_exact_size(Vec2::splat(VINYL_SIZE), Sense::hover());
        if self.record_place() == Place::Player {
            self.record(ui, area);
            self.record_size_button(ui, area);
            return;
        }
        // The small one is too coarse for this size.
        let playing = self.playback.clone();
        let shown = self.cover_of(playing.as_ref(), true);
        let area = Rect::from_center_size(area.center(), Vec2::splat(PLAYING_COVER_SIZE));
        paint_cover(ui, shown.map(|cover| cover.id()), area);
    }

    fn now_playing(&mut self, ui: &mut Ui, playback: &Playback) {
        let track = &playback.track;
        self.small_picture(ui);
        let (area, _) = ui.allocate_exact_size(vec2(NAMES_WIDTH, VINYL_SIZE), Sense::hover());
        let text = area.shrink2(vec2(0.0, 5.0));
        let (title, artists) = text.split_top_bottom_at_fraction(0.5);
        let shown = match &self.page {
            Page::Songs(list) => list.uri.as_str(),
            Page::Home | Page::Folder(_) | Page::Lyrics => "",
        };
        let id = Id::unique("now playing");
        let title = links::title(ui, id, title, track, shown);
        let artist = links::artists(ui, id, artists, links::ARTISTS_SIZE, track, shown);
        let pointed = title.or(artist);
        if let Some(Pointed { leads_to, response }) = pointed
            && response.clicked()
        {
            self.open_from_here(Page::Songs(leads_to));
        }
    }

    fn buttons(&mut self, ui: &mut Ui, playing: bool) {
        let options = self.shown_options();
        let shuffle = options.shuffle;
        let name = if shuffle {
            "Shuffle: on"
        } else {
            "Shuffle: off"
        };
        if icons::toggle(ui, Icon::Shuffle, 16.0, name, shuffle) {
            self.choose_options(Options {
                shuffle: !shuffle,
                ..options
            });
            self.command(Command::Shuffle(!shuffle));
        }
        if icons::button(ui, Icon::Previous, 16.0, "Previous") {
            self.command(Command::Previous);
        }
        let (icon, name) = if playing {
            (Icon::Pause, "Pause")
        } else {
            (Icon::Play, "Play")
        };
        if icons::main_button(ui, icon, name) {
            self.toggle();
        }
        if icons::button(ui, Icon::Next, 16.0, "Next") {
            self.command(Command::Next);
        }
        let repeat = options.repeat;
        let (icon, name, after) = match repeat {
            Repeat::Off => (Icon::Repeat, "Repeat: off", Repeat::All),
            Repeat::All => (Icon::Repeat, "Repeat: all", Repeat::One),
            Repeat::One => (Icon::RepeatOne, "Repeat: one", Repeat::Off),
        };
        if icons::toggle(ui, icon, 16.0, name, repeat != Repeat::Off) {
            // Shuffle may have been switched in this same frame.
            let options = self.shown_options();
            self.choose_options(Options {
                repeat: after,
                ..options
            });
            self.command(Command::Repeat(after));
        }
    }

    /// Those of the music that plays: Riddim's own, or what Soloist tells of
    /// music that another device or app started.
    fn shown_options(&self) -> Options {
        let followed = self.followed_options.filter(|_| self.up_next.follows);
        followed.unwrap_or(self.options)
    }

    /// Shown at once. Only Riddim's own are kept for the next time.
    fn choose_options(&mut self, options: Options) {
        if self.up_next.follows {
            self.followed_options = Some(options);
            return;
        }
        self.options = options;
        self.save_options();
    }

    fn save_options(&mut self) {
        if let Err(error) = self.store.write(OPTIONS, &self.options) {
            log::error!("options: {error:#}");
            self.tell_problem(format!("Shuffle and repeat were not saved: {error:#}"));
        }
    }

    fn seek_slider(&mut self, ui: &mut Ui, playback: &Playback) {
        let duration = Duration::from_millis(playback.track.duration_ms);
        let position = playback.clock.now().min(duration);
        let mut seconds = self.seeking.unwrap_or(position.as_secs_f32());
        let shown = Duration::from_secs_f32(seconds);
        // As wide as they can get, so that the timeline stays where it is.
        let widest = ui.painter().layout_no_wrap(
            time_left(duration, Duration::ZERO),
            FontId::proportional(TIME_SIZE),
            ui.visuals().text_color(),
        );
        let time_width = widest.size().x;
        self.length_or_time_left(ui, time_width, duration, shown);
        let width = ui.available_width() - time_width - ui.spacing().item_spacing.x;
        let end = duration.as_secs_f32().max(1.0);
        let slider = slider::show(ui, width.max(60.0), &mut seconds, 0.0..=end);
        let (area, _) = ui.allocate_exact_size(vec2(time_width, TIME_HEIGHT), Sense::hover());
        ui.painter().text(
            area.right_center(),
            Align2::RIGHT_CENTER,
            time(shown),
            FontId::proportional(TIME_SIZE),
            ui.visuals().weak_text_color(),
        );
        if let Some(quality) = &playback.quality {
            let below = pos2(slider.rect.center().x, slider.rect.bottom() + 4.0);
            let color = ui.visuals().weak_text_color();
            let font = FontId::proportional(QUALITY_SIZE);
            ui.painter()
                .text(below, Align2::CENTER_TOP, quality, font, color);
        }
        if slider.dragged() || slider.changed() {
            self.seeking = Some(seconds);
        }
        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
            self.seeking = None;
            self.seek(Duration::from_secs_f32(seconds));
        }
    }

    /// What its plays have done to the record of `song`, if that is to show.
    fn wear_of(&self, song: &Track) -> Wear {
        if !self.settings.shows_wear {
            return Wear::default();
        }
        let mut seed = DefaultHasher::new();
        song.uri.hash(&mut seed);
        Wear {
            amount: self.plays.wear(&song.uri),
            seed: seed.finish(),
        }
    }

    /// Once for each time a song begins, however often that is told. A song
    /// that repeats begins again when it is back at its start after its end.
    fn count_play(&mut self) {
        let playing = self
            .playback
            .as_ref()
            .filter(|it| it.clock.playing && it.is_here);
        let Some(playback) = playing else {
            return;
        };
        let (song, position) = (playback.track.uri.clone(), playback.clock.now());
        let near_end = playback.duration().saturating_sub(NEAR_THE_END);
        let was_at = self.counted.replace((song.clone(), position));
        let begins = match was_at {
            Some((counted, _)) if counted != song => true,
            Some((_, was_at)) => {
                !near_end.is_zero() && was_at >= near_end && position < AT_THE_START
            }
            None => true,
        };
        if !begins {
            return;
        }
        self.plays.add(&song);
        if let Err(error) = self.store.write(PLAYS, &self.plays) {
            log::error!("play counts: {error:#}");
        }
    }

    /// The time shown follows the pickup, and the song once it is let go.
    fn seek_with_pickup(&mut self, held: Held, length: Duration) {
        match held {
            Held::Over(share) => self.seeking = Some(share * length.as_secs_f32()),
            Held::LetGo(share) => {
                self.seeking = None;
                self.seek(length.mul_f32(share));
            }
        }
    }

    fn seek(&mut self, position: Duration) {
        if let Some(shown) = &mut self.playback {
            shown.clock.position = position;
            shown.clock.at = Instant::now();
        }
        self.command(Command::Seek(position));
    }

    /// A click changes one into the other.
    fn length_or_time_left(
        &mut self,
        ui: &mut Ui,
        width: f32,
        duration: Duration,
        position: Duration,
    ) {
        let (text, name) = if self.settings.shows_time_left {
            (time_left(duration, position), "Show the length")
        } else {
            (time(duration), "Show the time left")
        };
        let size = vec2(width, TIME_HEIGHT);
        let (area, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        let color = if response.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let font = FontId::proportional(TIME_SIZE);
        ui.painter()
            .text(area.left_center(), Align2::LEFT_CENTER, text, font, color);
        paint_focus(ui, &response);
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(name);
        if pressed(ui, &response) {
            self.settings.shows_time_left = !self.settings.shows_time_left;
            self.save_settings();
        }
    }

    /// Only for podcasts: songs always play as they are.
    fn speed_button(&mut self, ui: &mut Ui, episode: &str) {
        if self.speed.is_none() && self.asked_speed_for.as_deref() != Some(episode) {
            self.asked_speed_for = Some(episode.to_owned());
            self.request(Request::Speed);
        }
        // It cannot be chosen until it is known.
        let Some(speed) = self.speed else {
            return;
        };
        let button = ui.button(speed::name(speed)).on_hover_text("Speed");
        let mut chosen = None;
        egui::Popup::menu(&button).show(|ui| {
            for choice in speed::CHOICES {
                if ui
                    .selectable_label(choice == speed, speed::name(choice))
                    .clicked()
                {
                    chosen = Some(choice);
                }
            }
        });
        if let Some(choice) = chosen.filter(|choice| *choice != speed) {
            self.choose_speed(choice, speed);
        }
    }

    fn choose_speed(&mut self, speed: f32, before: f32) {
        self.speed = Some(speed);
        self.request(Request::SetSpeed { speed, before });
    }

    /// Lit while another device plays.
    fn devices_button(&mut self, ui: &mut Ui, is_here: bool) {
        let button = icons::toggle_response(ui, Icon::Devices, 16.0, "Devices", !is_here);
        let mut chosen = None;
        let shown = egui::Popup::menu(&button).show(|ui| match &self.devices {
            Listed::Awaited => {
                ui.weak("Looking for devices…");
            }
            Listed::Failed => {
                ui.weak("Couldn't find your devices");
            }
            Listed::Known(devices) if devices.is_empty() => {
                ui.weak("No devices found");
            }
            Listed::Known(devices) => {
                for device in devices {
                    ui.horizontal(|ui| {
                        let (picture, _) =
                            ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        let color = if device.plays {
                            crate::widgets::accent(ui)
                        } else {
                            ui.visuals().text_color()
                        };
                        icons::paint(ui.painter(), device_icon(device), picture, 14.0, color);
                        let name = device.shown_name();
                        if ui.selectable_label(device.plays, name).clicked() {
                            chosen = Some(device.id.clone());
                        }
                    });
                }
            }
        });
        // They are asked for each time the list opens, as they come and go.
        let is_open = shown.is_some();
        if is_open && !self.devices_are_open {
            self.devices = Listed::Awaited;
            self.request(Request::Devices);
        }
        self.devices_are_open = is_open;
        if let Some(device) = chosen {
            self.request(Request::PlayOn(device));
        }
    }

    fn volume_slider(&mut self, ui: &mut Ui, mut volume: u8) {
        if slider::show(ui, VOLUME_WIDTH, &mut volume, 0..=100)
            .on_hover_text("Volume")
            .changed()
        {
            if let Some(playback) = &mut self.playback {
                playback.volume = volume;
                if playback.is_here {
                    self.volume = Some(volume);
                }
            }
            self.command(Command::Volume(volume));
        }
        let (area, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        let color = ui.visuals().text_color();
        icons::paint(ui.painter(), Icon::Volume(volume), area, 16.0, color);
    }

    fn report_speed(&mut self, frame: &eframe::Frame) {
        if !self.drew_first_frame {
            self.drew_first_frame = true;
            log::info!("window ready after {:?}", self.started.elapsed());
        }
        let last = Duration::from_secs_f32(frame.info().cpu_usage.unwrap_or(0.0));
        if last > SLOW_FRAME {
            log::warn!("slow frame: {last:?}");
        }
    }
}

impl eframe::App for App {
    /// Also while the window is minimized.
    fn logic(&mut self, context: &egui::Context, _: &mut eframe::Frame) {
        self.receive(context);
        self.follow_tray_icon(context);
        #[cfg(any(windows, target_os = "macos"))]
        if crate::instance::is_asked_to_open() {
            self.show_window(context);
            // A hidden window is told nothing unless it is drawn once.
            context.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
        #[cfg(windows)]
        self.taskbar_buttons(context);
    }

    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.wheel.follow_settings(input);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.report_speed(frame);
        self.covers.begin_frame();
        let context = ui.ctx().clone();
        self.history_keys(&context);
        self.keys(&context);
        self.follow_size(&context);
        self.keep_window_size(&context);
        self.wear_accent(&context);
        self.stay_in_tray(&context);
        self.flyout(&context);

        title_bar::show(ui);
        egui::Panel::bottom("player")
            .exact_size(PLAYER_HEIGHT)
            .show(ui, |ui| self.player(ui));
        self.drag_from_beside_drawer(&context);
        self.side_panel(ui);
        let page = egui::CentralPanel::default().show(ui, |ui| self.main_area(ui));
        self.resize_side_panel(ui, page.response.rect);
        self.drawer(ui, page.response.rect);
        self.open_after_one_click(&context);
        self.save_volume(&context);
        self.add_to_home(&context);
        self.offer_undo(&context);
        self.restart_banner(&context);
        self.whats_new(&context);
        self.paint_dragged(&context);
        title_bar::resize_edges(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        // Waits for Soloist to stop, so the music never outlives the window.
        self.worker = None;
        if let Some(thread) = self.worker_thread.take()
            && thread.join().is_err()
        {
            log::error!("the worker crashed");
        }
        self.start_again();
    }
}

/// How what was done to the row of a song this frame picks it, on a page and
/// in the queue alike.
fn pick_by(ui: &Ui, row: &SongRow, is_among_several: bool) -> Option<Pick> {
    let modifiers = ui.input(|input| input.modifiers);
    if row.selects && modifiers.command {
        return Some(Pick::Toggle);
    }
    if row.selects && modifiers.shift {
        return Some(Pick::Range);
    }
    if row.selects && !is_among_several {
        return Some(Pick::Only);
    }
    // Several stay picked for the menu, or to be dragged together, and what
    // is done to all of them with a click leaves them picked. A plain click
    // was no drag after all.
    let is_plain = !modifiers.command && !modifiers.shift && row.click.is_none();
    let is_left_alone = row.response.clicked() && is_among_several && is_plain;
    is_left_alone.then_some(Pick::Only)
}

/// A click on the page in `area` that nothing there took: it is beside the
/// songs, and drops what is picked. One that only closes a menu is not meant
/// for them.
fn is_clicked_beside(ui: &Ui, area: Rect) -> bool {
    let context = ui.ctx();
    let clicked_at = context.input(|input| {
        let pointer = &input.pointer;
        pointer.interact_pos().filter(|_| pointer.primary_clicked())
    });
    let Some(clicked_at) = clicked_at.filter(|at| area.contains(*at)) else {
        return false;
    };
    let is_on_top = context.layer_id_at(clicked_at) == Some(ui.layer_id());
    let is_taken = context.viewport(|viewport| viewport.interact_widgets.clicked.is_some());
    is_on_top && !is_taken && !egui::Popup::is_any_open(context)
}

enum SongClick {
    Play,
    Open(List),
    Rate(Option<Rating>),
    Like(bool),
    AddTo(String),
    AddToNew,
    PlayNext,
    AddToQueue,
    /// From the playlist or queue it is shown in.
    Remove,
}

/// `playlists` are those the user may change, `shown` the list the song is in.
fn song_menu(
    ui: &mut Ui,
    song: &Track,
    playlists: &[&Playlist],
    shown: &str,
    is_liked: bool,
    follows: bool,
) -> Option<SongClick> {
    let mut click = None;
    // Soloist can only add to the end of what it plays for another device.
    if !follows && ui.button("Play next").clicked() {
        click = Some(SongClick::PlayNext);
    }
    if ui.button("Add to queue").clicked() {
        click = Some(SongClick::AddToQueue);
    }
    if is_episode(&song.uri) {
        return click;
    }
    ui.menu_button("Add to playlist", |ui| {
        if ui.button("New playlist").clicked() {
            click = Some(SongClick::AddToNew);
        }
        ui.separator();
        ScrollArea::vertical()
            .max_height(MENU_HEIGHT)
            .show(ui, |ui| {
                for playlist in playlists.iter().filter(|playlist| playlist.uri != shown) {
                    if ui.button(&playlist.name).clicked() {
                        click = Some(SongClick::AddTo(playlist.uri.clone()));
                    }
                }
            });
    });
    add_to_home::menu(ui, Kind::Songs, || vec![Item::Song(song.clone())]);
    if ui.button(heart::name(is_liked)).clicked() {
        click = Some(SongClick::Like(!is_liked));
    }
    let is_editable = playlists.iter().any(|playlist| playlist.uri == shown);
    if is_editable && ui.button("Remove from playlist").clicked() {
        click = Some(SongClick::Remove);
    }
    click
}

#[derive(Clone, Copy)]
struct RowLook {
    selected: bool,
    playing: bool,
    rating: Option<Rating>,
    is_liked: bool,
    is_compact: bool,
    /// Its cover has a play button.
    can_be_played: bool,
    /// Several songs are picked, and this is one of them.
    is_among_picked: bool,
}

struct SongRow {
    response: egui::Response,
    click: Option<SongClick>,
    /// The song is to be selected.
    selects: bool,
    /// The pointer is on the play button, where one click is enough.
    is_on_button: bool,
    /// Where its heart is, for the one that flies off when it is liked.
    heart: egui::Pos2,
}

/// `None` anywhere but on Windows.
fn window_handle(creation: &eframe::CreationContext<'_>) -> Option<*mut c_void> {
    match creation.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(window) => Some(window.hwnd.get() as *mut c_void),
        _ => None,
    }
}

#[cfg(windows)]
fn attach_to_taskbar(window: *mut c_void, context: &egui::Context) -> Option<Taskbar> {
    Taskbar::attach(window, context, colors_of_buttons(context))
        .inspect_err(|error| log::warn!("{error:#}"))
        .ok()
}

#[cfg(windows)]
fn colors_of_buttons(context: &egui::Context) -> Colors {
    let visuals = &context.style_of(context.theme()).visuals;
    Colors {
        disc: visuals.hyperlink_color,
        icon: visuals.panel_fill,
    }
}

/// Comes before the built-in fonts, which fill in what it lacks.
fn font() -> FontInsert {
    let data = include_bytes!("../assets/fonts/JetBrainsMonoNerdFont-Regular.ttf");
    let families = [FontFamily::Proportional, FontFamily::Monospace];
    FontInsert::new(
        "JetBrains Mono",
        FontData::from_static(data),
        families
            .map(|family| InsertFontFamily {
                family,
                priority: FontPriority::Highest,
            })
            .to_vec(),
    )
}

fn cover(covers: &mut Covers, worker: &Option<Worker>, id: Option<&str>) -> Option<TextureId> {
    cover_texture(covers, worker, id).map(|texture| texture.id())
}

fn cover_texture(
    covers: &mut Covers,
    worker: &Option<Worker>,
    id: Option<&str>,
) -> Option<TextureHandle> {
    let texture = covers.get(id?, |id, seen| {
        if let Some(worker) = worker {
            let request = Request::Cover(id.to_owned(), Some(seen));
            let _ = worker.requests.send(request);
        }
    });
    texture.cloned()
}

/// This computer is one, whatever plays on it.
fn device_icon(device: &crate::devices::Device) -> Icon {
    use crate::devices::Kind;
    match device.kind {
        _ if device.is_this => Icon::Computer,
        Kind::Computer => Icon::Computer,
        Kind::Phone => Icon::Phone,
        Kind::Speaker => Icon::Speaker,
        Kind::Television => Icon::Television,
        Kind::Riddim => Icon::Mark,
        Kind::Other => Icon::Device,
    }
}

fn song_height(is_compact: bool) -> f32 {
    if is_compact {
        COMPACT_SONG_HEIGHT
    } else {
        SONG_HEIGHT
    }
}

/// `shown` is the list it is in.
fn song_row(
    ui: &mut Ui,
    track: &Track,
    cover: Option<TextureId>,
    look: RowLook,
    shown: &str,
) -> SongRow {
    let height = song_height(look.is_compact);
    let size = vec2(ui.available_width(), height);
    let (area, mut response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    // The stars and links lie on top of the row and are pointed at on their own.
    let is_pointed_at = response.contains_pointer();
    paint_row(ui, area, look.selected, is_pointed_at);
    paint_focus(ui, &response);

    let columns = Columns::of(area, look.is_compact);
    let mut is_on_button = false;
    if let Some(place) = columns.cover {
        paint_cover(ui, cover, place);
        is_on_button =
            look.can_be_played && play_button::over_cover(ui, &response, place, CornerRadius::ZERO);
    }
    let names = (columns.title, columns.artists);
    // On the same line as the album they are as large.
    let size = if look.is_compact {
        TextStyle::Body.resolve(ui.style()).size
    } else {
        links::ARTISTS_SIZE
    };
    let artist = links::title_and_artists(ui, response.id, names, size, track, shown, look.playing);
    let album = if columns.has_album {
        links::album(ui, response.id, columns.album, track, shown)
    } else {
        None
    };
    ui.painter().text(
        columns.duration.right_center(),
        Align2::RIGHT_CENTER,
        time(Duration::from_millis(track.duration_ms)),
        FontId::proportional(13.0),
        ui.visuals().weak_text_color(),
    );
    let mut click = if is_episode(&track.uri) {
        None
    } else {
        stars_and_heart(ui, response.id, &columns, look, is_pointed_at)
    };
    let link = artist.or(album);
    let is_on_link = link.is_some();
    if let Some(link) = link {
        if link.response.clicked() {
            click = Some(SongClick::Open(link.leads_to));
        }
        if link.response.secondary_clicked() {
            // Opens the menu of the song.
            response = response.union(link.response);
        }
    }
    let is_button_clicked = is_on_button && response.clicked() && !response.double_clicked();
    if is_button_clicked || pressed_with_keys(ui, &response) {
        click = Some(SongClick::Play);
    }
    let is_pressed = pressed(ui, &response) && !is_on_link;
    SongRow {
        selects: is_pressed || response.secondary_clicked(),
        response,
        click,
        is_on_button,
        heart: columns.heart.center(),
    }
}

/// Only for songs.
fn stars_and_heart(
    ui: &mut Ui,
    song: Id,
    columns: &Columns,
    look: RowLook,
    is_pointed_at: bool,
) -> Option<SongClick> {
    let stars_id = song.with("stars");
    let stars = stars::show(
        ui,
        stars_id,
        columns.stars,
        look.rating,
        is_pointed_at,
        look.is_among_picked,
    );
    let heart_id = song.with("heart");
    let name = heart::name(look.is_liked);
    if heart::show(
        ui,
        heart_id,
        columns.heart,
        look.is_liked,
        name,
        is_pointed_at,
        look.is_among_picked,
    ) {
        return Some(SongClick::Like(!look.is_liked));
    }
    stars.map(stars_of)
}

fn stars_of(click: stars::Click) -> SongClick {
    match click {
        stars::Click::Rate(rating) => SongClick::Rate(Some(rating)),
        stars::Click::Remove => SongClick::Rate(None),
    }
}

/// It exists nowhere else.
fn saved_home(store: &Store) -> anyhow::Result<Home> {
    let home: Home = store.read_own(HOME)?.unwrap_or_default();
    Ok(home.tidied())
}

fn saved_volume(store: &Store) -> Option<u8> {
    store.read(VOLUME).filter(|volume| *volume <= 100)
}

/// A song of a saved list, read no further than it takes to tell which one it
/// is: a long playlist is read for every song that is dropped on it.
#[derive(Deserialize)]
struct SavedSong {
    uri: String,
}

fn uris_of(songs: &[Track]) -> HashSet<String> {
    songs.iter().map(|song| song.uri.clone()).collect()
}

fn count(number: usize, what: &str) -> String {
    match number {
        1 => format!("1 {what}"),
        _ => format!("{number} {what}s"),
    }
}

fn time(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes < 60 {
        return format!("{minutes}:{seconds:02}");
    }
    format!("{}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
}

/// Sets buttons that belong together apart from others.
fn divider(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(DIVIDER, Sense::hover());
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().vline(area.center().x, area.y_range(), line);
}

/// In whole seconds, so that it adds up with the time that has passed.
fn time_left(duration: Duration, position: Duration) -> String {
    let left = duration.as_secs().saturating_sub(position.as_secs());
    format!("-{}", time(Duration::from_secs(left)))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use eframe::egui::{
        Context, DragAndDrop, Event as Input, Modifiers, MouseWheelSource, MouseWheelUnit,
        PointerButton, Pos2, RawInput, Shape, TouchPhase,
    };
    use tokio::sync::{
        mpsc::{UnboundedReceiver, unbounded_channel},
        watch,
    };

    use super::{drawer::Contents, *};
    use crate::{
        collection::{Click, Load},
        home,
        lyrics::{Line, Lyrics},
        model::{Artist, LibraryItem, Links, Release, ReleaseDate},
        player::Upcoming,
        queue::Queued,
        ratings::STARS,
        rgb::Rgb,
        rootlist::{FolderChange, SpotifyFolder},
        selection::Pick,
        settings::SIDEBAR_WIDTH,
        soloist::ApiKey,
        sound::Normalization,
        switch,
        themes::{Accent, Theme},
        tone::Tone,
        updates::Installed,
        vinyl::{Change, Finish, Pickup, VinylColor},
    };

    /// What is below the equalizer on the options page is that much further down.
    const EQUALIZER_HEIGHT: f32 = if cfg!(any(windows, target_os = "macos")) {
        270.0
    } else {
        0.0
    };

    /// Everything in the window, without a real one around it.
    struct Window {
        app: App,
        context: Context,
        texts: Vec<(String, Pos2)>,
        /// What each text is written in, if it has a colour of its own.
        colors: Vec<(String, egui::Color32)>,
        /// Every rectangle that was filled, and with what.
        fills: Vec<(Rect, egui::Color32)>,
        hears_keys: bool,
    }

    fn fills_in(shape: &Shape, fills: &mut Vec<(Rect, egui::Color32)>) {
        match shape {
            Shape::Rect(filled) => fills.push((filled.rect, filled.fill)),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| fills_in(shape, fills)),
            _ => {}
        }
    }

    fn colors_in(shape: &Shape, colors: &mut Vec<(String, egui::Color32)>) {
        match shape {
            Shape::Text(text) => {
                if let Some(section) = text.galley.job.sections.first() {
                    colors.push((text.galley.text().to_owned(), section.format.color));
                }
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| colors_in(shape, colors)),
            _ => {}
        }
    }

    fn texts_in(shape: &Shape, texts: &mut Vec<(String, Pos2)>) {
        match shape {
            Shape::Text(text) => {
                let center = text.pos + text.galley.rect.center().to_vec2();
                texts.push((text.galley.text().to_owned(), center));
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts_in(shape, texts)),
            _ => {}
        }
    }

    impl Window {
        fn open(store: &Store) -> Self {
            let mut app = App::offline(store.clone(), Vec::new(), Covers::default()).unwrap();
            app.open(Page::Songs(List::liked_songs()));
            let mut window = Self {
                app,
                context: Context::default(),
                texts: Vec::new(),
                colors: Vec::new(),
                fills: Vec::new(),
                hears_keys: false,
            };
            window.app.settings.apply(&window.context);
            window.settle();
            window
        }

        fn draw(&mut self, events: Vec<Input>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 732.0))),
                events,
                ..RawInput::default()
            };
            let hears_keys = self.hears_keys;
            let app = &mut self.app;
            let mut output = self.context.run_ui(input, |ui| {
                app.receive(&ui.ctx().clone());
                app.follow_tray_icon(&ui.ctx().clone());
                app.history_keys(&ui.ctx().clone());
                if hears_keys {
                    app.keys(&ui.ctx().clone());
                }
                title_bar::show(ui);
                egui::Panel::bottom("player")
                    .exact_size(PLAYER_HEIGHT)
                    .show(ui, |ui| app.player(ui));
                app.drag_from_beside_drawer(&ui.ctx().clone());
                app.side_panel(ui);
                let page = egui::CentralPanel::default().show(ui, |ui| app.main_area(ui));
                app.resize_side_panel(ui, page.response.rect);
                app.drawer(ui, page.response.rect);
                app.open_after_one_click(&ui.ctx().clone());
                app.save_volume(&ui.ctx().clone());
                app.add_to_home(&ui.ctx().clone());
                app.offer_undo(&ui.ctx().clone());
                app.restart_banner(&ui.ctx().clone());
                app.whats_new(&ui.ctx().clone());
                app.flyout(&ui.ctx().clone());
                app.paint_dragged(&ui.ctx().clone());
                title_bar::resize_edges(ui);
            });
            output.textures_delta.clear();
            self.texts.clear();
            self.colors.clear();
            self.fills.clear();
            for shape in &output.shapes {
                texts_in(&shape.shape, &mut self.texts);
                colors_in(&shape.shape, &mut self.colors);
                fills_in(&shape.shape, &mut self.fills);
            }
        }

        /// The row with this text is painted as one that is selected.
        fn is_painted_selected(&self, text: &str) -> bool {
            let at = self.find(text).unwrap();
            let selected = self
                .context
                .global_style()
                .visuals
                .widgets
                .active
                .weak_bg_fill;
            let is_row = |(area, fill): &(Rect, egui::Color32)| {
                *fill == selected && area.contains(at) && area.width() > 300.0
            };
            self.fills.iter().any(is_row)
        }

        /// Like a frame of the real window, where keys come first.
        fn keys(&mut self, events: Vec<Input>) {
            self.hears_keys = true;
            self.draw(events);
            self.hears_keys = false;
            self.draw(Vec::new());
        }

        /// Until everything has reached its place.
        fn settle(&mut self) {
            for _ in 0..60 {
                self.draw(Vec::new());
            }
        }

        /// With the pointer in the middle of the window.
        fn scroll(&mut self, distance: f32) {
            self.draw(vec![
                Input::PointerMoved(pos2(700.0, 350.0)),
                Input::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, distance),
                    phase: TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source: MouseWheelSource::Wheel,
                },
            ]);
            self.settle();
        }

        /// Only the tab that is shown has its name on screen.
        fn tab(&self, name: &str) -> Pos2 {
            let tab = self.context.read_response(Id::unique(("tab", name)));
            tab.unwrap().rect.center()
        }

        /// Clicks the x of the banner that tells this.
        fn put_off(&mut self, told: &str) {
            let banner = self.find(told).unwrap();
            let crosses = self.drawn(Vec2::splat(28.0));
            let is_beside = |cross: &&Rect| {
                cross.y_range().contains(banner.y)
                    && (0.0..300.0).contains(&(cross.left() - banner.x))
            };
            let cross = crosses.iter().find(is_beside).unwrap().center();
            self.click(cross);
            self.settle();
        }

        /// The middle of the first such text, if it is on screen.
        fn find(&self, text: &str) -> Option<Pos2> {
            let found = self.texts.iter().find(|(shown, _)| shown == text);
            found.map(|(_, center)| *center)
        }

        fn press(&mut self, pos: Pos2, pressed: bool) {
            self.draw(vec![Input::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        /// Holds the song `title` over `target`, without letting go.
        fn drag(&mut self, title: &str, target: &str) -> Pos2 {
            self.drag_beside(title, target, 0.0)
        }

        /// The same, but `below` the middle of it.
        fn drag_beside(&mut self, title: &str, target: &str, below: f32) -> Pos2 {
            let to = self.find(target).unwrap_or_else(|| self.tab(target));
            let to = to + vec2(0.0, below);
            self.drag_to(title, to)
        }

        fn drag_to(&mut self, title: &str, to: Pos2) -> Pos2 {
            self.drag_from(self.find(title).unwrap(), to)
        }

        fn drag_from(&mut self, from: Pos2, to: Pos2) -> Pos2 {
            self.draw(vec![Input::PointerMoved(from)]);
            self.press(from, true);
            for pos in [from.lerp(to, 0.5), to] {
                self.draw(vec![Input::PointerMoved(pos)]);
            }
            to
        }

        fn click(&mut self, pos: Pos2) {
            self.click_with(PointerButton::Primary, pos);
        }

        fn click_with(&mut self, button: PointerButton, pos: Pos2) {
            let button = |pressed| Input::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.draw(vec![Input::PointerMoved(pos)]);
            self.draw(vec![button(true)]);
            self.draw(vec![button(false)]);
        }

        /// What was drawn with this size, from the top down.
        fn drawn(&self, size: Vec2) -> Vec<Rect> {
            self.drawn_like(|drawn| (drawn - size).length() < 0.1)
        }

        fn drawn_like(&self, fits: impl Fn(Vec2) -> bool) -> Vec<Rect> {
            let mut areas: Vec<Rect> = self.context.viewport(|viewport| {
                let widgets = &viewport.prev_pass.widgets;
                widgets
                    .layers()
                    .flat_map(|(_, widgets)| widgets)
                    .map(|widget| widget.rect)
                    .filter(|area| fits(area.size()))
                    .collect()
            });
            areas.sort_by(|one, other| one.top().total_cmp(&other.top()));
            areas
        }

        /// The switch beside this name.
        fn flip(&mut self, name: &str) {
            let row = self.find(name).unwrap().y;
            let switches = self.drawn_like(|size| size.y == switch::HEIGHT);
            let name = self.find(name).unwrap().x;
            // Of those on its line, the first after the name.
            let is_beside =
                |area: &&Rect| (area.center().y - row).abs() < 5.0 && area.left() > name;
            let nearest = switches.iter().filter(is_beside);
            let nearest = nearest.min_by(|one, other| one.left().total_cmp(&other.left()));
            let place = nearest.unwrap().center();
            self.click(place);
        }

        fn click_star(&mut self, row: usize, star: f32) {
            self.click_star_in(COVER_SIZE, row, star);
        }

        fn click_star_in(&mut self, height: f32, row: usize, star: f32) {
            let place = self.place_of_star(height, row, star);
            self.click(place);
        }

        fn point_at_star(&mut self, row: usize, star: f32) {
            let place = self.place_of_star(COVER_SIZE, row, star);
            self.draw(vec![Input::PointerMoved(place)]);
        }

        fn place_of_star(&self, height: f32, row: usize, star: f32) -> Pos2 {
            let stars = self.drawn(vec2(stars::WIDTH, height))[row];
            let x = stars.left() + stars::WIDTH * (star - 0.25) / f32::from(STARS);
            pos2(x, stars.center().y)
        }

        fn click_sort(&mut self) {
            let button = self.drawn(vec2(stars::WIDTH, NAMES_HEIGHT))[0];
            self.click(button.center());
        }

        fn songs(&self) -> String {
            self.app.tracks.iter().map(|t| t.uri.as_str()).collect()
        }

        fn stars(&self, song: &str) -> Option<f32> {
            self.app.ratings.get(song).map(Rating::stars)
        }
    }

    #[test]
    fn songs_are_rated_and_sorted_with_the_mouse_and_stay_so() {
        let root = std::env::temp_dir().join(format!("riddim-rating-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let songs = ["a", "b", "c", "d"].map(|uri| Track {
            uri: uri.into(),
            ..Track::default()
        });
        store.write(LIKED_SONGS, &songs).unwrap();

        let mut window = Window::open(&store);
        window.click_star(1, 3.5);
        window.click_star(2, 5.0);
        window.click_star(3, 2.0);
        window.click_star(3, 2.0);
        assert_eq!(window.stars("b"), Some(3.5));
        assert_eq!(window.stars("c"), Some(5.0));
        assert_eq!(window.stars("d"), None, "the second click removes it");
        assert_eq!(window.songs(), "abcd");

        window.click_sort();
        assert_eq!(window.songs(), "cbad");
        window.click_star(3, 4.0);
        assert_eq!(window.songs(), "cbad", "a song stays under the pointer");

        let mut window = Window::open(&store);
        assert_eq!(window.songs(), "cdba");
        window.click_sort();
        assert_eq!(window.songs(), "abcd");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_side_panel_folds_to_its_pictures_and_stays_so() {
        let (store, mut window) = with_playlists("side-panel");
        window.app.settings.record = Place::Sidebar;
        let button = |window: &Window| {
            let mut buttons = window.drawn(Vec2::splat(34.0));
            buttons.retain(|button| button.top() < 40.0);
            buttons.sort_by(|one, other| one.left().total_cmp(&other.left()));
            buttons[0].center()
        };
        window.settle();
        let title = window.find("l").unwrap();
        let two = window.find("Two").unwrap();

        window.click(button(&window));
        window.settle();
        assert_eq!(window.find("Two"), None);
        assert!(window.find("l").unwrap().x < title.x - 200.0);
        assert!(window.app.record_place() == Place::Player);
        assert!(button(&window).x < 62.0, "to open it again");
        // Four tabs come above it, and the filter is gone.
        let picture = pos2(31.0, two.y + 4.0 * 32.0 - 34.0);
        window.click(picture);
        window.settle();
        assert!(window.app.page.shows("two"), "its picture is still there");
        window.app.open(Page::Songs(List::liked_songs()));
        window.settle();
        let mut again = Window::open(&store);
        again.app.settings.record = Place::Sidebar;
        assert!(again.app.settings.is_sidebar_folded);
        assert_eq!(again.find("Playlists"), None);

        let context = window.context.clone();
        window
            .app
            .obey_about(&context, named("l"), SongClick::AddToNew);
        window.settle();
        assert!(window.find("Two").is_some(), "to type the name");
        window.click(button(&window));
        window.settle();
        window.click(button(&window));
        window.settle();
        assert_eq!(window.find("l"), Some(title));
        assert!(window.app.record_place() == Place::Sidebar);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_search_opens_beside_the_name_and_closes_again() {
        let (store, mut window) = with_playlists("search-field");
        let one = window.find("One").unwrap();
        window.click(one);
        window.settle();
        let key = |key, modifiers| Input::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let field = |window: &Window| {
            let field = window.context.read_response(Id::unique("search"));
            field.filter(|field| field.has_focus()).map(|it| it.rect)
        };
        let buttons = window.drawn(Vec2::splat(34.0));
        let in_header = |button: &Rect| button.top() < 72.0 && button.left() > SIDEBAR_WIDTH;
        let mut buttons: Vec<Rect> = buttons.into_iter().filter(in_header).collect();
        buttons.sort_by(|one, other| one.left().total_cmp(&other.left()));
        let glass = buttons[0].center();
        assert!(window.texts.iter().any(|(text, place)| {
            text == "One" && place.x > SIDEBAR_WIDTH && place.y > glass.y
        }));
        assert_eq!(field(&window), None);
        let name = window.context.format_shortcut(&header::SEARCH_SHORTCUT);
        let shortcut = window.find(&name).unwrap();
        assert!(shortcut.x > glass.x && (shortcut.y - glass.y).abs() < 5.0);

        window.click(shortcut);
        window.settle();
        assert!(field(&window).is_some());
        assert_eq!(window.find(&name), None);
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        window.settle();
        assert_eq!(field(&window), None);

        window.click(glass);
        window.settle();
        let opened = field(&window).unwrap();
        assert!(opened.width() > 200.0 && opened.left() < glass.x - 200.0);
        window.draw(vec![Input::Text("blue".into())]);
        window.app.search();
        window.settle();
        assert!(window.app.page.shows("search:blue"));
        window.click(pos2(700.0, 600.0));
        window.settle();
        let query = window
            .texts
            .iter()
            .find(|(text, _)| text == "blue")
            .cloned();
        assert!(query.is_some(), "it stays with its results");

        window.draw(vec![key(Key::F, Modifiers::COMMAND)]);
        window.settle();
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        window.settle();
        assert_eq!(window.songs(), "abcdef", "back where it was");
        assert_eq!(field(&window), None);

        window.draw(vec![key(Key::F, Modifiers::COMMAND)]);
        window.settle();
        let glass = field(&window).unwrap().left_center() - vec2(17.0, 0.0);
        window.click(glass);
        window.settle();
        assert_eq!(field(&window), None, "a second click closes it");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_search_leads_to_an_album_and_back() {
        let root = std::env::temp_dir().join(format!("riddim-found-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = |uri: &str| Track {
            uri: uri.into(),
            ..Track::default()
        };
        store.write(LIKED_SONGS, &[song("liked")]).unwrap();
        store.write("album", &[song("1"), song("2")]).unwrap();

        let mut window = Window::open(&store);
        window.app.search.text = "blue".into();
        window.app.search();
        window.app.tracks = vec![song("hit")];
        window.app.found.albums = vec![Album {
            uri: "album".into(),
            name: "Blue".into(),
            ..Album::default()
        }];
        window.draw(Vec::new());
        let album = window.drawn_like(|size| (size.y - found::ROW_HEIGHT).abs() < 0.1)[0];
        window.click(album.center());
        window.settle();
        assert_eq!(window.songs(), "12");
        assert_eq!(window.app.current(), "album");

        window.draw(Vec::new());
        let back = window.drawn(Vec2::splat(30.0))[0];
        window.click(back.center());
        assert_eq!(window.songs(), "hit");
        assert_eq!(window.app.found.albums.len(), 1);

        window.app.search.text.clear();
        window.app.search();
        assert_eq!(window.songs(), "liked", "an emptied search ends");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn names_on_a_song_lead_to_its_artists_and_album_and_back() {
        let root = std::env::temp_dir().join(format!("riddim-links-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let list = |name: &str| List {
            uri: format!("spotify:{name}"),
            name: name.into(),
        };
        let song = |uri: &str, artists: &[&str]| Track {
            uri: uri.into(),
            title: uri.into(),
            artists: artists.join(", "),
            album: "Blue".into(),
            links: Some(Links {
                artists: artists.iter().map(|name| list(name)).collect(),
                album: list("Blue"),
            }),
            ..Track::default()
        };
        let before_links = Track {
            links: None,
            ..song("2", &["Old"])
        };
        let liked = [song("1", &["Miles", "Coltrane"]), before_links];
        store.write(LIKED_SONGS, &liked).unwrap();
        let popular = [song("3", &["Coltrane"]), song("4", &["Coltrane"])];
        store.write("spotify:Coltrane", &popular).unwrap();
        store
            .write("spotify:Blue", &[song("5", &["Miles"])])
            .unwrap();
        let mut window = Window::open(&store);

        for (name, songs) in [("Coltrane", "34"), ("Blue", "5")] {
            let link = window.find(name).unwrap();
            window.click(link);
            assert_eq!(window.app.current(), format!("spotify:{name}"));
            assert_eq!(window.songs(), songs);
            window.settle();
            let same = window.texts.iter().rfind(|(text, _)| text == name);
            let same = same.unwrap().1;
            window.click(same);
            assert_eq!(window.app.history.back.len(), 1, "it is the page shown");

            window.app.go_back();
            window.settle();
            assert_eq!(window.songs(), "12");
            assert_eq!(window.app.selected, None);
        }

        let link = window.find("Coltrane").unwrap();
        window.click(link);
        window.click(link);
        assert_eq!(window.app.current(), "spotify:Coltrane");
        assert!(window.app.playback.is_none(), "the page turned under it");
        window.app.go_back();
        window.settle();

        let old = window.find("Old").unwrap();
        window.click(old);
        assert_eq!(window.app.current(), LIKED_SONGS);
        assert_eq!(window.app.selected, Some(1));

        window.click_with(PointerButton::Secondary, link);
        window.draw(Vec::new());
        assert!(window.find("Add to playlist").is_some());
        assert_eq!(window.app.selected, Some(0));
        window.click(old);

        window.drag("Miles", "Playlists");
        let song = DragAndDrop::payload::<DraggedSong>(&window.context).unwrap();
        assert_eq!(song.song.uri, "1");
        window.press(old, false);

        window.app.show_at_once(popular[0].clone(), None);
        window.app.open(Page::Songs(list("Blue")));
        window.settle();
        let name = window.find("3").unwrap();
        window.click(name);
        assert_eq!(window.app.current(), "spotify:Blue", "it is there already");
        window.app.drawer.open(Contents::Options);
        window.settle();
        assert_eq!(window.find("3"), Some(name), "a link looks the same");
        window.click(name);
        assert_eq!(window.app.current(), "spotify:Blue");
        window.settle();
        let playing = window.find("Coltrane").unwrap();
        window.click(playing);
        assert_eq!(window.app.current(), "spotify:Coltrane");
        window.app.go_back();
        assert_eq!(window.songs(), "5");
        fs::remove_dir_all(root).unwrap();
    }

    /// A worker that only writes down what it is asked.
    fn listen(app: &mut App) -> (UnboundedReceiver<Request>, std::sync::mpsc::Sender<Event>) {
        let (asked, _, sender) = listen_to_all(app);
        (asked, sender)
    }

    fn listen_to_all(
        app: &mut App,
    ) -> (
        UnboundedReceiver<Request>,
        UnboundedReceiver<Command>,
        std::sync::mpsc::Sender<Event>,
    ) {
        let (requests, asked) = unbounded_channel();
        let (player, commands) = unbounded_channel();
        let (sender, events) = std::sync::mpsc::channel();
        app.worker = Some(Worker {
            requests,
            player,
            soloist: watch::channel(Wanted::default()).0,
            tone: watch::channel(Tone::default()).0,
            discord: watch::channel(None).0,
            events,
        });
        (asked, commands, sender)
    }

    #[test]
    fn an_artist_seen_for_the_first_time_does_not_pop_in() {
        let root = std::env::temp_dir().join(format!("riddim-arrive-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let list = "spotify:artist:new";
        window.app.open(Page::Songs(List {
            uri: list.into(),
            name: "New".into(),
        }));
        window.settle();
        assert!(matches!(window.app.arrival, Arrival::Awaited));
        assert_eq!(window.find("0 songs"), None, "not known yet");

        let song = Track {
            uri: "song".into(),
            title: "Hit".into(),
            ..Track::default()
        };
        events
            .send(Event::Tracks {
                list: list.into(),
                tracks: vec![song],
            })
            .unwrap();
        window.draw(Vec::new());
        assert!(window.app.songs_opacity() < 0.5, "it fades in");
        window.settle();
        let place = window.find("Hit").unwrap();

        let mut found = Found::default();
        found.albums.push(Album {
            uri: "album".into(),
            name: "Blue".into(),
            ..Album::default()
        });
        events
            .send(Event::Found {
                list: list.into(),
                found,
            })
            .unwrap();
        window.settle();
        assert!(window.find("Blue").is_some());
        assert_eq!(window.find("Hit"), Some(place), "it stays where it was");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_heart_saves_an_album_or_a_podcast_and_takes_it_away() {
        let root = std::env::temp_dir().join(format!("riddim-save-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, events) = listen(&mut window.app);
        let mut saved = move || -> Vec<(LibraryItem, bool)> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::Save { item, saved } => Some((item, saved)),
                    _ => None,
                })
                .collect()
        };
        let album = Album {
            uri: "spotify:album:a".into(),
            ..Album::default()
        };
        let show = Show {
            uri: "spotify:show:s".into(),
            ..Show::default()
        };
        for (uri, known, item) in [
            (
                &album.uri,
                Event::Album(album.clone()),
                LibraryItem::Album(album.clone()),
            ),
            (
                &show.uri,
                Event::Show(show.clone()),
                LibraryItem::Show(show.clone()),
            ),
        ] {
            let is_there = |window: &Window| {
                let collection = &window.app.collection;
                collection.album(uri).is_some() || collection.show(uri).is_some()
            };
            window.app.open(Page::Songs(List {
                uri: uri.to_owned(),
                name: "Name".into(),
            }));
            window.settle();
            let size = vec2(heart::SIZE, list_page::FACT_HEIGHT);
            assert_eq!(window.drawn(size), [], "nothing is known yet");
            events.send(known).unwrap();
            window.settle();
            let heart = window.drawn(size)[0].center();
            window.click(heart);
            window.settle();
            assert!(is_there(&window));
            assert_eq!(saved(), [(item.clone(), true)]);

            window.click(heart);
            window.settle();
            assert!(!is_there(&window));
            assert_eq!(saved(), [(item, false)]);
            assert_eq!(window.drawn(size)[0].center(), heart, "it can be undone");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_artist_is_followed_on_the_banner_and_is_then_in_the_sidebar() {
        let (store, mut window) = with_playlists("follow");
        let (mut asked, events) = listen(&mut window.app);
        let mut saved = move || -> Vec<(LibraryItem, bool)> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::Save { item, saved } => Some((item, saved)),
                    _ => None,
                })
                .collect()
        };
        let joni = Artist {
            uri: "spotify:artist:joni".into(),
            name: "Joni".into(),
            cover: None,
        };
        window.app.open(Page::Songs(List {
            uri: joni.uri.clone(),
            name: joni.name.clone(),
        }));
        window.settle();
        let heart = || Id::unique("save");
        let place = window.context.read_response(heart()).unwrap().rect;
        let name = window.find("Joni").unwrap();
        assert!(place.left() > name.x && place.y_range().contains(name.y));
        window.click(place.center());
        window.settle();
        assert_eq!(saved(), [(LibraryItem::Artist(joni.clone()), true)]);

        window.app.open(Page::Songs(List::liked_songs()));
        window.click(window.tab("Artists"));
        window.settle();
        let row = window.find("Joni").unwrap();
        assert!(row.x < SIDEBAR_WIDTH);
        window.click(row);
        window.settle();
        assert!(window.app.page.shows(&joni.uri));
        window.click(place.center());
        window.settle();
        assert_eq!(saved(), [(LibraryItem::Artist(joni.clone()), false)]);
        assert!(window.app.collection.artists().is_empty());

        events.send(Event::Artists(vec![joni])).unwrap();
        window.settle();
        assert_eq!(window.app.collection.artists().len(), 1);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn everything_that_is_explained_is_among_the_options() {
        let (store, mut window) = with_playlists("explained");
        window.app.settings.opens_at_startup = true;
        window.app.drawer.open(Contents::Options);
        window.app.crossfade = Crossfade::all().last();
        let mut names = HashSet::new();
        for label in [LabelPicture::Album, LabelPicture::Playlist] {
            window.app.settings.label = label;
            window.scroll(5000.0);
            for _ in 0..10 {
                window.settle();
                names.extend(window.texts.iter().map(|(text, _)| text.clone()));
                window.scroll(-300.0);
            }
        }
        for (name, _) in options_page::EXPLAINED {
            // Only where there is a tray to close to.
            let needs_tray =
                [options_page::CLOSE_TO_TRAY, options_page::START_IN_TRAY].contains(&name);
            let is_offered = !needs_tray || in_tray::IS_OFFERED;
            assert_eq!(names.contains(name), is_offered, "{name}");
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn every_tab_has_room_for_its_name() {
        let (store, mut window) = with_playlists("tab-names");
        window.context.add_font(font());
        window.settle();
        for name in ["Playlists", "Albums", "Artists", "Podcasts"] {
            window.click(window.tab(name));
            window.settle();
            let tab = window.context.read_response(Id::unique(("tab", name)));
            let tab = tab.unwrap().rect;
            let text = window.context.fonts_mut(|fonts| {
                let font = eframe::egui::FontId::proportional(14.0);
                fonts.layout_no_wrap(name.to_owned(), font, eframe::egui::Color32::WHITE)
            });
            // It is centered together with its icon.
            let left = window.find(name).unwrap().x - text.size().x / 2.0;
            let right = left + text.size().x;
            assert!(right <= tab.right(), "{name} ends at {right} of {tab}");
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_tab_shows_only_what_the_user_looks_for() {
        let (store, mut window) = with_playlists("filter");
        let playlists = ["One", "Two"].map(|name| Playlist {
            uri: name.to_lowercase(),
            name: name.into(),
            ..Playlist::default()
        });
        window.app.collection.set_playlists(playlists.into());
        let folder = SpotifyFolder {
            id: "folder".into(),
            name: "Folded away".into(),
            playlists: vec!["two".into()],
        };
        window.app.collection.follow_folders(vec![folder]).unwrap();
        let artist = |name: &str| Artist {
            uri: format!("spotify:artist:{name}"),
            name: name.into(),
            cover: None,
        };
        window
            .app
            .collection
            .set_artists(["Joni", "Ella"].map(artist).into());
        window.settle();
        let field = window.find("Filter").unwrap();
        let look_for = |window: &mut Window, text: &str| {
            window.click(field);
            window.draw(vec![Input::Text(text.into())]);
            window.settle();
        };
        look_for(&mut window, "tW");
        assert!(window.find("Two").is_some(), "also from a folder");
        for gone in ["One", "Home", "Liked Songs", "Folded away", "Filter"] {
            let is_there = |(text, place): &(String, Pos2)| text == gone && place.x < SIDEBAR_WIDTH;
            assert!(!window.texts.iter().any(is_there), "{gone}");
        }

        window.click(window.tab("Artists"));
        window.settle();
        assert!(window.find("Joni").is_some() && window.find("Ella").is_some());
        look_for(&mut window, " ell");
        assert!(window.find("Ella").is_some());
        assert_eq!(window.find("Joni"), None);
        let escape = Input::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        window.draw(vec![escape]);
        window.settle();
        assert!(window.find("Joni").is_some() && window.find("Filter").is_some());

        look_for(&mut window, "?*");
        assert_eq!(window.find("Ella"), None);
        window.app.settings.is_sidebar_folded = true;
        window.settle();
        assert!(
            window.app.collection.filter.is_empty(),
            "nothing would tell of it"
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_podcast_has_a_page_of_episodes_without_what_is_for_songs() {
        let root = std::env::temp_dir().join(format!("riddim-podcast-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let show = Show {
            uri: "spotify:show:s".into(),
            name: "The Show".into(),
            publisher: "Ella".into(),
            ..Show::default()
        };
        let episode = Track {
            uri: "spotify:episode:e".into(),
            title: "Pilot".into(),
            artists: show.name.clone(),
            album: "3 May 2024".into(),
            ..Track::default()
        };
        store.write(&show.uri, &[episode]).unwrap();
        let mut window = Window::open(&store);
        window.app.collection.set_shows(vec![show]);
        window.settle();
        window.click(window.tab("Podcasts"));
        window.settle();
        let row = window.find("The Show").unwrap();
        window.click(row);
        window.settle();

        for text in [
            "Pilot",
            "3 May 2024",
            "Ella · 1 episode",
            "Episodes",
            "Released",
        ] {
            assert!(window.find(text).is_some(), "{text}: {:?}", window.texts);
        }
        assert_eq!(window.find("Rating"), None);
        let pilot = window.find("Pilot").unwrap();
        window.click_with(PointerButton::Secondary, pilot);
        window.settle();
        assert!(window.find("Add to queue").is_some());
        assert_eq!(window.find("Add to playlist"), None);
        assert_eq!(window.find(heart::name(false)), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_artists_releases_are_in_tabs_and_the_name_is_on_the_banner() {
        let root = std::env::temp_dir().join(format!("riddim-artist-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, events) = listen(&mut window.app);
        let artist = List {
            uri: "spotify:artist:joni".into(),
            name: "Joni".into(),
        };
        store.write(&artist.uri, &[named("hit")]).unwrap();
        window.app.open_from_here(Page::Songs(artist.clone()));
        window.settle();
        let place = window.find("hit").unwrap();
        assert!(window.find("Joni").is_some());

        let release = |name: &str, release| Album {
            uri: format!("spotify:album:{name}"),
            name: name.into(),
            released: ReleaseDate::new(1971, 6, 22),
            release,
            ..Album::default()
        };
        let mut albums = vec![release("Song", Release::Single)];
        albums.extend((0..30).map(|number| release(&format!("LP {number}"), Release::Album)));
        let found = Found {
            albums,
            ..Found::default()
        };
        let list = artist.uri.clone();
        events.send(Event::Found { list, found }).unwrap();
        events
            .send(Event::Banner {
                artist: artist.uri.clone(),
                picture: "wide".into(),
            })
            .unwrap();
        window.settle();
        assert_eq!(window.find("hit"), Some(place), "it stays where it was");
        assert!(window.find("LP 0").is_some() && window.find("22 June 1971").is_some());
        assert_eq!(window.find("Song"), None);
        assert_eq!(window.find("EPs"), None, "there are none");
        let banner = std::iter::from_fn(|| asked.try_recv().ok())
            .filter(|request| matches!(request, Request::Banner(id) if id == "wide"));
        assert_eq!(banner.count(), 1);

        window.scroll(-250.0);
        window.settle();
        let singles = window.find("Singles").unwrap();
        window.click(singles);
        window.draw(Vec::new());
        let arriving = window.find("Song").unwrap();
        window.settle();
        assert!(
            window.find("Song").unwrap().x < arriving.x,
            "from the right"
        );
        assert_eq!(window.find("Singles"), Some(singles), "it does not jump");
        assert_eq!(window.find("LP 0"), None);

        window.app.open_from_here(Page::Songs(List::liked_songs()));
        window.settle();
        window.app.go_back();
        window.app.found.albums = vec![
            release("Song", Release::Single),
            release("LP", Release::Album),
        ];
        window.settle();
        assert!(window.find("Song").is_some(), "the tab is remembered");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_release_of_one_song_plays_and_others_open() {
        let (store, mut window) = with_playlists("one-song");
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        let artist = "spotify:artist:joni";
        store.write("spotify:album:solo", &[named("s")]).unwrap();
        window.app.open_from_here(Page::Songs(List {
            uri: artist.into(),
            name: "Joni".into(),
        }));
        window.app.found.albums = [("solo", true), ("pair", false)]
            .map(|(name, is_one_song)| Album {
                uri: format!("spotify:album:{name}"),
                name: name.into(),
                release: Release::Single,
                is_one_song,
                ..Album::default()
            })
            .into();
        window.settle();
        let solo = window.find("solo").unwrap();
        window.click(solo);
        window.settle();
        assert_eq!(played(&mut commands), [("s".to_owned(), 0)]);
        assert!(window.app.page.shows(artist));

        let pair = window.find("pair").unwrap();
        window.click(pair);
        window.settle();
        assert_eq!(played(&mut commands), []);
        assert!(window.app.page.shows("spotify:album:pair"));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn scrolling_up_at_the_top_shows_the_whole_banner_instead_of_the_page() {
        let root = std::env::temp_dir().join(format!("riddim-banner-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let artist = List {
            uri: "spotify:artist:joni".into(),
            name: "Joni".into(),
        };
        let songs: Vec<Track> = (0..30)
            .map(|number| named(&format!("hit {number}")))
            .collect();
        store.write(&artist.uri, &songs).unwrap();
        window.app.open_from_here(Page::Songs(artist.clone()));
        window.settle();
        let place = window.find("hit 0").unwrap();
        window.scroll(80.0);
        assert_eq!(window.find("hit 0"), Some(place), "there is no picture yet");

        let picture = String::from("wide");
        events
            .send(Event::Banner {
                artist: artist.uri,
                picture: picture.clone(),
            })
            .unwrap();
        window.settle();
        events
            .send(Event::Cover {
                id: picture,
                image: egui::ColorImage::filled([100, 50], egui::Color32::RED),
            })
            .unwrap();
        window.settle();
        assert_eq!(window.find("hit 0"), Some(place), "it stays where it was");

        window.scroll(40.0);
        let lower = window.find("hit 0").unwrap();
        assert!((lower.y - place.y - 40.0).abs() < 1.0, "{lower:?}");
        window.scroll(2000.0);
        assert_eq!(window.find("hit 0"), None, "only the picture is left");
        assert!(window.find("Joni").is_some(), "above the page");
        window.scroll(-2000.0);
        assert!(window.app.artist_pages.is_folded());
        window.scroll(5000.0);
        assert_eq!(window.find("hit 0"), Some(place), "it stops at the top");
        window.scroll(2000.0);
        window.app.open_from_here(Page::Songs(List::liked_songs()));
        window.app.go_back();
        window.settle();
        assert_eq!(window.find("hit 0"), Some(place), "it is folded again");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_song_can_be_clicked_before_the_page_has_settled() {
        let root = std::env::temp_dir().join(format!("riddim-early-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let songs = ["a", "b", "c"].map(|uri| Track {
            uri: uri.into(),
            title: uri.into(),
            ..Track::default()
        });
        store.write("album", &songs).unwrap();
        let mut window = Window::open(&store);
        window.app.open_from_here(Page::Songs(List {
            uri: "album".into(),
            name: "Album".into(),
        }));
        for _ in 0..5 {
            window.draw(Vec::new());
        }
        assert!(window.app.entrance.page_offset() > 0.0);
        let song = window.find("b").unwrap();
        window.click(song);
        assert_eq!(window.app.selected, Some(1));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_album_shows_its_cover_above_the_songs() {
        let root = std::env::temp_dir().join(format!("riddim-album-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = Track {
            uri: "song".into(),
            title: "Hit".into(),
            cover: Some("small".into()),
            ..Track::default()
        };
        let songs = [song];
        store.write("spotify:album:new", &songs).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, events) = listen(&mut window.app);
        let mut covers = move || -> Vec<String> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::Cover(id, _) => Some(id),
                    _ => None,
                })
                .collect()
        };
        let open = |window: &mut Window, uri: &str| {
            window.app.open(Page::Songs(List {
                uri: uri.into(),
                name: "Name".into(),
            }));
            window.settle();
            window.drawn(Vec2::splat(list_page::COVER_SIZE))
        };
        let cover = open(&mut window, "spotify:album:new")[0];
        assert!(cover.bottom() < window.find("Hit").unwrap().y);
        assert_eq!(covers(), ["small"]);

        let album = Album {
            uri: "spotify:album:new".into(),
            large_cover: Some("large".into()),
            released: ReleaseDate::new(1971, 6, 22),
            ..Album::default()
        };
        let still = window.find("Name").unwrap();
        events.send(Event::Album(album)).unwrap();
        window.draw(Vec::new());
        assert_eq!(covers(), ["large"]);
        assert!(window.find("22 June 1971 · 1 song").is_some());
        assert_eq!(window.find("Name"), Some(still));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_playlist_shows_its_picture_above_the_songs() {
        let (store, mut window) = with_playlists("playlist-picture");
        let (mut asked, mut commands, events) = listen_to_all(&mut window.app);
        let playlist = |uri: &str, covers: &[&str], owner: Option<&str>| Playlist {
            uri: uri.into(),
            name: uri.to_uppercase(),
            covers: covers.iter().map(|id| (*id).to_owned()).collect(),
            owner: owner.map(str::to_owned),
            ..Playlist::default()
        };
        let small = |digit: &str| format!("ab67616d00004851{}", digit.repeat(24));
        let large = |digit: &str| format!("ab67616d00001e02{}", digit.repeat(24));
        let four = ["1", "2", "3", "4"].map(small);
        let four = four.each_ref().map(String::as_str);
        let own = vec![playlist("one", &four, None), playlist("two", &[], None)];
        events.send(Event::Playlists(own)).unwrap();
        window.app.search.text = "blue".into();
        window.app.search();
        let found = Found {
            playlists: vec![playlist("theirs", &["wide"], Some("Ella"))],
            ..Found::default()
        };
        let list = "search:blue".to_owned();
        events.send(Event::Found { list, found }).unwrap();
        window.settle();

        let picture = Vec2::splat(list_page::COVER_SIZE);
        assert_eq!(window.drawn(picture), [], "not above search results");
        let mut open = |window: &mut Window, uri: &str| -> Vec<String> {
            while asked.try_recv().is_ok() {}
            window.app.open(Page::Songs(List {
                uri: uri.into(),
                name: uri.to_uppercase(),
            }));
            window.settle();
            assert_eq!(window.drawn(picture).len(), 1, "{uri}");
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::Cover(id, _) => Some(id),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(open(&mut window, "one"), ["1", "2", "3", "4"].map(large));
        assert!(window.find("6 songs").is_some());
        window.click(window.drawn(picture)[0].center());
        assert_eq!(played(&mut commands), [], "only its button plays");
        window.click(window.drawn(picture)[0].max - Vec2::splat(28.0));
        assert_eq!(played(&mut commands), [("abcdef".to_owned(), 0)]);
        assert!(open(&mut window, "two").is_empty());
        assert!(open(&mut window, LIKED_SONGS).is_empty());

        store.write("theirs", &[named("x")]).unwrap();
        open(&mut window, "theirs");
        assert!(window.find("Ella · 1 song").is_some());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_record_can_keep_the_picture_of_the_playlist() {
        let (store, mut window) = with_playlists("playlist-record");
        let playlist = |uri: &str, covers: Vec<String>| Playlist {
            uri: uri.into(),
            covers,
            ..Playlist::default()
        };
        window.app.collection.set_playlists(vec![
            playlist("one", vec!["picture".into()]),
            playlist("bare", Vec::new()),
        ]);
        let on_record = |window: &mut Window, list: Option<&str>| {
            let list = list.map(str::to_owned);
            window.app.show_at_once(named("a"), list);
            window.draw(Vec::new());
            playlist_on_record(&window.app)
        };
        assert_eq!(on_record(&mut window, Some("one")), None, "not by itself");

        window.app.drawer.open(Contents::Options);
        window.settle();
        let row = window.find("Label").unwrap().y;
        let choice = window
            .texts
            .iter()
            .find(|(text, place)| text == "Playlist cover" && (place.y - row).abs() < 5.0);
        window.click(choice.unwrap().1);
        window.settle();
        assert!(window.find("Random per playlist").is_some());
        let label = Window::open(&store).app.settings.label;
        assert_eq!(label, LabelPicture::Playlist);

        assert_eq!(on_record(&mut window, Some("one")).as_deref(), Some("one"));
        let liked = on_record(&mut window, Some(LIKED_SONGS));
        assert_eq!(liked.as_deref(), Some(LIKED_SONGS));
        for list in [
            None,
            Some("bare"),
            Some("spotify:album:x"),
            Some("search:x"),
        ] {
            assert_eq!(on_record(&mut window, list), None, "{list:?}");
        }
        window.app.open(Page::Songs(List {
            uri: "one".into(),
            name: "One".into(),
        }));
        window.app.play(3);
        assert_eq!(playlist_on_record(&window.app).as_deref(), Some("one"));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_gear_opens_a_page_with_themes_and_the_account() {
        let root = std::env::temp_dir().join(format!("riddim-options-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, events) = listen(&mut window.app);
        let buttons = window.drawn(Vec2::splat(34.0));
        let in_header = |area: &&Rect| area.top() < 72.0 && area.left() > SIDEBAR_WIDTH;
        let gear = buttons.iter().find(in_header).unwrap();
        let gear = gear.center();
        window.click(gear);
        window.settle();
        assert!(matches!(asked.try_recv(), Ok(Request::About)));
        assert!(window.find("Signed in as").is_none(), "it is not known yet");

        let account = Account {
            name: "Ella".into(),
            username: "ella17".into(),
            plan: Some("Premium".into()),
            country: None,
        };
        events.send(Event::Account(account)).unwrap();
        events.send(Event::SoloistVersion("2.1".into())).unwrap();
        window.scroll(-2000.0);
        for shown in ["Ella", "ella17", "Premium", "2.1"] {
            assert!(window.find(shown).is_some(), "{shown}");
        }
        assert!(window.find("Country").is_none());
        window.scroll(2000.0);

        let is_dark = |window: &Window| window.context.global_style().visuals.dark_mode;
        assert!(is_dark(&window));
        window.click(window.find("Dark").unwrap());
        window.settle();
        window.click(window.find("Light").unwrap());
        window.draw(Vec::new());
        assert!(!is_dark(&window));
        assert_eq!(Window::open(&store).app.settings.theme, Theme::Light);

        window.click(gear);
        window.settle();
        assert_eq!(window.app.current(), LIKED_SONGS);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_option_works_at_once_and_is_remembered() {
        let root = std::env::temp_dir().join(format!("riddim-choose-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = Track {
            uri: "song".into(),
            title: "Hit".into(),
            artists: "Ella".into(),
            cover: Some("small".into()),
            ..Track::default()
        };
        store.write(LIKED_SONGS, &[song]).unwrap();
        let mut window = Window::open(&store);
        let title = window.find("Hit").unwrap();
        assert!(window.find("Ella").unwrap().y > title.y);

        window.app.crossfade = Crossfade::all().last();
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-100.0);
        window.flip("Animations");
        let swatch = window.drawn(Vec2::splat(26.0))[3];
        window.click(swatch.center());
        window.draw(Vec::new());
        // Those are further down than fits beside the swatches.
        window.scroll(-34.0);
        for choice in ["Compact", "125%"] {
            let place = window.find(choice).unwrap();
            window.click(place);
        }
        window.settle();
        let accent = window.context.global_style().visuals.hyperlink_color;
        assert_eq!(Some(accent), Accent::Orange.color(true));
        assert_eq!(window.context.zoom_factor(), 1.25);

        window.app.open(Page::Songs(List::liked_songs()));
        window.draw(Vec::new());
        assert_eq!(window.app.entrance.page_offset(), 0.0, "it does not slide");
        let (_asked, _events) = listen(&mut window.app);
        let title = window.find("Hit").unwrap();
        assert!((window.find("Ella").unwrap().y - title.y).abs() < 1.0);
        assert!(window.find("Artist").is_some());
        window.click_star_in(COMPACT_SONG_HEIGHT, 0, 4.0);
        assert_eq!(window.stars("song"), Some(4.0));

        let settings = Window::open(&store).app.settings;
        assert_eq!(settings, window.app.settings);
        assert!(settings.compact && !settings.animations);
        assert_eq!((settings.size, settings.accent), (1.25, Accent::Orange));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_equalizer_is_heard_at_once_and_stays() {
        use super::options_page::RECORDING_SETTINGS;
        use crate::tone::{MOST, PRESETS};

        let root = std::env::temp_dir().join(format!("riddim-tone-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let worker = window.app.worker.as_ref().unwrap();
        let mut told = worker.tone.subscribe();
        let restarts = worker.soloist.subscribe();
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-851.0);
        for choice in ["Flat", "Voice"] {
            let place = window.find(choice).unwrap();
            window.click(place);
            window.draw(Vec::new());
        }
        let mut chosen = PRESETS[3].0;
        assert_eq!(*told.borrow_and_update(), chosen);
        for (band, decibels) in [(0, MOST), (9, -MOST)] {
            let id = Id::unique(("equalizer", band));
            let area = window.context.read_response(id).unwrap().rect;
            let end = if decibels > 0 {
                area.top() + 1.0
            } else {
                area.bottom() - 1.0
            };
            window.click(pos2(area.center().x, end));
            window.draw(Vec::new());
            chosen.bands[band] = decibels;
        }
        assert_eq!(*told.borrow_and_update(), chosen);
        assert!(window.find("Custom").is_some());
        assert!(!restarts.has_changed().unwrap(), "the music goes on");
        assert!(window.find("Apply").is_none());
        assert_eq!(Window::open(&store).app.settings.tone, chosen);

        window.scroll(-200.0);
        let asks_for_permission = |window: &Window| window.find(RECORDING_SETTINGS).is_some();
        assert!(!asks_for_permission(&window));
        events.send(Event::EqualizerIsDeaf(true)).unwrap();
        window.settle();
        assert!(asks_for_permission(&window));

        window.app.sound_in_use.exclusive = true;
        window.settle();
        assert!(!asks_for_permission(&window));
        assert!(window.find("Not available in exclusive mode.").is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn choices_about_the_sound_restart_the_player_once_when_applied() {
        let root = std::env::temp_dir().join(format!("riddim-sound-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let mut restarts = window.app.worker.as_ref().unwrap().soloist.subscribe();
        let speakers = Device {
            id: "7".into(),
            name: "Speakers".into(),
        };
        events
            .send(Event::SoundDevices(vec![speakers.clone()]))
            .unwrap();
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-735.0 - EQUALIZER_HEIGHT);
        assert!(window.find("Apply").is_none(), "nothing has changed");

        for choice in ["Loud", "System default", "Speakers"] {
            let place = window.find(choice).unwrap();
            window.click(place);
            window.draw(Vec::new());
        }
        assert!(!restarts.has_changed().unwrap(), "the music goes on");
        let apply = window.find("Apply").unwrap();
        window.click(apply);
        window.draw(Vec::new());
        assert!(restarts.has_changed().unwrap());
        let chosen = Sound {
            normalization: Some(Normalization::Loud),
            device: Some(speakers),
            exclusive: false,
        };
        assert_eq!(restarts.borrow_and_update().sound, chosen);
        assert!(window.find("Apply").is_none());
        assert_eq!(Window::open(&store).app.settings.sound, chosen);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn crossfade_can_be_chosen_once_it_is_known() {
        let (store, mut window) = with_playlists("crossfade");
        let (mut asked, events) = listen(&mut window.app);
        let sent = |asked: &mut UnboundedReceiver<Request>| {
            std::iter::from_fn(|| asked.try_recv().ok()).find_map(|request| match request {
                Request::SetCrossfade { crossfade, before } => Some((crossfade, before)),
                _ => None,
            })
        };
        let five = Crossfade::all().nth(5).unwrap();
        let six = Crossfade::all().nth(6).unwrap();
        let gear = LYRICS_BUTTON + vec2(109.0, 0.0);
        window.click(gear);
        window.settle();
        let is_asked = std::iter::from_fn(|| asked.try_recv().ok())
            .any(|request| matches!(request, Request::Crossfade));
        assert!(is_asked);
        window.scroll(-563.0);
        let unknown = window.find("Unknown").unwrap();
        window.click(unknown);
        window.settle();
        assert_eq!(window.find("6 s"), None);

        events.send(Event::Crossfade(five)).unwrap();
        window.settle();
        let shown = window.find("5 s").unwrap();
        window.click(shown);
        window.settle();
        assert!(sent(&mut asked).is_none(), "nothing is chosen yet");
        window.click(window.find("6 s").unwrap());
        window.settle();
        assert_eq!(sent(&mut asked), Some((six, five)), "with the one before");
        assert_eq!(window.app.crossfade, Some(six));
        window.settle();
        assert!(sent(&mut asked).is_none(), "once");

        events.send(Event::Crossfade(five)).unwrap();
        window.settle();
        assert!(window.find("5 s").is_some(), "Spotify did not take it");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn what_is_new_is_shown_until_it_is_closed_and_again_when_asked_for() {
        let (store, mut window) = with_playlists("whats-new");
        let (mut asked, events) = listen(&mut window.app);
        let wanted = |asked: &mut UnboundedReceiver<Request>| {
            std::iter::from_fn(|| asked.try_recv().ok()).find_map(|request| match request {
                Request::WhatsNew {
                    after,
                    is_asked_for,
                } => Some((after, is_asked_for)),
                _ => None,
            })
        };
        window.app.ask_whats_new();
        assert_eq!(wanted(&mut asked), None, "opened for the first time");
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(store.read::<String>("seen-version").unwrap(), version);

        store.write("seen-version", &"0.0.1").unwrap();
        window.app.ask_whats_new();
        let after_the_old_one = Some((Some("0.0.1".to_owned()), false));
        assert_eq!(wanted(&mut asked), after_the_old_one);
        let notes = vec![
            Notes {
                version: "9.1.0".into(),
                text: "**New**\n- Added a **thing**\n\n**Fixed**\n- Fixed an issue".into(),
            },
            Notes {
                version: "9.0.0".into(),
                text: "Older words".into(),
            },
        ];
        events.send(Event::WhatsNew(notes.clone())).unwrap();
        window.settle();
        for text in [
            "What's new",
            "Riddim 9.1.0",
            "Added a thing",
            "Fixed an issue",
            "Riddim 9.0.0",
            "Older words",
        ] {
            assert!(window.find(text).is_some(), "{text}");
        }
        window.app.ask_whats_new();
        assert_eq!(wanted(&mut asked), after_the_old_one, "not closed yet");

        window.click(window.find("Close").unwrap());
        window.settle();
        assert_eq!(window.find("Riddim 9.1.0"), None);
        window.app.ask_whats_new();
        assert_eq!(wanted(&mut asked), None, "it was seen");

        events.send(Event::WhatsNew(notes)).unwrap();
        window.settle();
        assert!(window.find("Riddim 9.1.0").is_some());
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        window.settle();
        assert_eq!(window.find("Riddim 9.1.0"), None);

        events.send(Event::WhatsNew(Vec::new())).unwrap();
        window.settle();
        assert_eq!(window.find("What's new"), None, "nothing to tell");

        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-5000.0);
        window.click(window.find("Show").unwrap());
        window.settle();
        assert_eq!(wanted(&mut asked), Some((None, true)));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn what_is_new_is_asked_for_in_a_riddim_that_was_used_before_it_told() {
        let (store, mut window) = with_playlists("whats-new-used");
        let (mut asked, _events) = listen(&mut window.app);
        let playlists = crate::worker::PLAYLISTS;
        store.write(playlists, &Vec::<Playlist>::new()).unwrap();
        window.app.ask_whats_new();
        let is_asked = std::iter::from_fn(|| asked.try_recv().ok()).any(|request| {
            matches!(
                request,
                Request::WhatsNew {
                    after: None,
                    is_asked_for: false
                }
            )
        });
        assert!(is_asked, "only the notes of this version");
        assert!(!store.has("seen-version"), "until they were shown");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn quality_can_be_chosen_once_it_is_known() {
        let (store, mut window) = with_playlists("quality");
        let (mut asked, events) = listen(&mut window.app);
        let sent = |asked: &mut UnboundedReceiver<Request>| {
            std::iter::from_fn(|| asked.try_recv().ok()).find_map(|request| match request {
                Request::SetQuality { quality, before } => Some((quality, before)),
                _ => None,
            })
        };
        // Or its choice would say Unknown too.
        window.app.crossfade = Crossfade::all().nth(5);
        let gear = LYRICS_BUTTON + vec2(109.0, 0.0);
        window.click(gear);
        window.settle();
        let is_asked = std::iter::from_fn(|| asked.try_recv().ok())
            .any(|request| matches!(request, Request::Quality));
        assert!(is_asked);
        window.scroll(-597.0);
        let unknown = window.find("Unknown").unwrap();
        window.click(unknown);
        window.settle();
        assert_eq!(window.find("Very high"), None);

        events.send(Event::Quality(Quality::Lossless24Bit)).unwrap();
        window.settle();
        let shown = window.find("Lossless 24-bit").unwrap();
        window.click(shown);
        window.settle();
        assert!(sent(&mut asked).is_none(), "nothing is chosen yet");
        window.click(window.find("Very high").unwrap());
        window.settle();
        let chosen = Some((Quality::VeryHigh, Quality::Lossless24Bit));
        assert_eq!(sent(&mut asked), chosen, "with the one before");
        assert_eq!(window.app.quality, Some(Quality::VeryHigh));
        window.settle();
        assert!(sent(&mut asked).is_none(), "once");

        events.send(Event::Quality(Quality::Lossless24Bit)).unwrap();
        window.settle();
        let shown = window.find("Lossless 24-bit");
        assert!(shown.is_some(), "Spotify did not take it");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_song_cache_takes_only_numbers_and_does_not_stop_the_music() {
        let root = std::env::temp_dir().join(format!("riddim-cache-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let _others = listen(&mut window.app);
        let wanted = window.app.worker.as_ref().unwrap().soloist.subscribe();
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-985.0 - EQUALIZER_HEIGHT);
        let limit = |window: &Window| window.app.settings.song_cache.limit.gigabytes();
        assert_eq!(limit(&window), 2);

        let field = window.find("2").unwrap();
        window.click(field);
        window.draw(vec![Input::Text("x".into())]);
        assert_eq!(limit(&window), 2);
        window.draw(vec![Input::Text("5".into())]);
        window.draw(Vec::new());
        assert_eq!(limit(&window), 25);
        window.draw(vec![Input::Text("6".into())]);
        window.draw(Vec::new());
        assert_eq!(limit(&window), 256);

        let select_all = Input::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        window.draw(vec![select_all, Input::Text("e".into())]);
        window.draw(Vec::new());
        assert!(
            window.find("256").is_none(),
            "it can be emptied to type anew"
        );
        assert_eq!(limit(&window), 256);
        window.click(field + vec2(0.0, 200.0));
        window.draw(Vec::new());
        assert!(window.find("256").is_some(), "the last one is back");

        assert!(!wanted.has_changed().unwrap(), "the music goes on");
        assert_eq!(wanted.borrow().song_cache.megabytes(), 256_000);
        window.flip("Unlimited cache");
        assert!(!wanted.has_changed().unwrap(), "the music still goes on");
        assert_eq!(wanted.borrow().song_cache.megabytes(), 0);
        window.click(field);
        window.draw(vec![Input::Text("1".into())]);
        window.draw(Vec::new());
        assert_eq!(limit(&window), 256, "it cannot be changed now");
        let after = Window::open(&store).app.settings.song_cache;
        assert!(after.is_unlimited);
        assert_eq!(after.limit.gigabytes(), 256, "for when it is limited again");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn any_color_is_picked_for_the_accent_and_the_vinyl() {
        let root = std::env::temp_dir().join(format!("riddim-colors-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        window.app.crossfade = Crossfade::all().last();
        window.app.drawer.open(Contents::Options);
        window.settle();
        // So far that the colours of the record are in view as well.
        window.scroll(-34.0);
        let shades = vec2(200.0, 140.0);
        let hues = vec2(200.0, 14.0);
        let swatches = window.drawn(Vec2::splat(26.0));
        let [of_accent, of_vinyl] = [swatches[5], swatches[17]];

        window.click(of_accent.center());
        window.settle();
        assert_eq!(window.app.settings.accent, Accent::OfTheme, "not yet");
        let hue = window.drawn(hues)[0];
        window.click(hue.left_center() + vec2(100.0, 0.0));
        let shade = window.drawn(shades)[0];
        window.drag_from(shade.center(), shade.right_top());
        let cyan = Accent::Own(Rgb([0, 255, 255]));
        assert_eq!(window.app.settings.accent, cyan, "it shows during the drag");
        assert_ne!(Settings::saved_in(&store).accent, cyan);
        window.press(shade.right_top(), false);
        window.draw(Vec::new());
        assert_eq!(Settings::saved_in(&store).accent, cyan);

        // Through black and back, with the same hue.
        for to in [shade.left_bottom(), shade.right_top()] {
            window.drag_from(shade.center(), to);
            window.press(to, false);
        }
        assert_eq!(window.app.settings.accent, cyan);

        window.draw(Vec::new());
        let code = window.find("#00FFFF").unwrap();
        window.click(code);
        let select_all = Input::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        window.draw(vec![select_all.clone(), Input::Paste("#12".into())]);
        assert_eq!(window.app.settings.accent, cyan, "that is no color");
        window.draw(vec![select_all, Input::Paste(" ff8000 ".into())]);
        window.draw(Vec::new());
        let orange = Rgb([255, 128, 0]);
        assert_eq!(window.app.settings.accent, Accent::Own(orange));

        window.click(pos2(900.0, 600.0));
        window.settle();
        assert!(window.drawn(shades).is_empty(), "it closes");
        window.click(of_vinyl.center());
        window.settle();
        let shade = window.drawn(shades)[0];
        window.click(shade.left_top());
        window.draw(Vec::new());
        let settings = Settings::saved_in(&store);
        assert_eq!(settings.vinyl.color, VinylColor::Own(Rgb([255; 3])));
        assert_eq!(settings.accent, Accent::Own(orange));
        fs::remove_dir_all(root).unwrap();
    }

    /// The part of the page a module fills.
    fn module_area(window: &Window, id: u64) -> Rect {
        let area = Id::unique(("module", id)).with("area");
        window.context.read_response(area).unwrap().rect
    }

    fn tile(window: &Window, module: u64, uri: &str) -> Rect {
        let tile = Id::unique(("home", module, uri));
        window.context.read_response(tile).unwrap().rect
    }

    fn first_items(window: &Window) -> Vec<String> {
        let items = window.app.home.modules[0].items.iter();
        items.map(|item| item.uri().to_owned()).collect()
    }

    #[test]
    fn a_module_is_filled_from_the_library_and_from_a_search() {
        let (store, mut window) = with_playlists("home-add");
        let (mut asked, events) = listen(&mut window.app);
        let home = window.find("Home").unwrap();
        window.click(home);
        window.settle();
        assert!(window.app.page == Page::Home);
        window.click(window.find("Empty").unwrap());
        window.settle();
        let kind = window.texts.iter().rfind(|(text, _)| text == "Playlists");
        let kind = kind.unwrap().1;
        window.click(kind);
        window.settle();
        window.settle();
        let row = |window: &Window, uri: &str| {
            let row = window.context.read_response(Id::unique(("for home", uri)));
            row.map(|row| row.rect.center())
        };
        for uri in ["two", LIKED_SONGS, "one", "two"] {
            window.click(row(&window, uri).unwrap());
            window.settle();
        }
        assert_eq!(first_items(&window), [LIKED_SONGS, "one"]);

        window.draw(vec![Input::Text("ew".into())]);
        window.settle();
        assert!(row(&window, "one").is_none());
        std::thread::sleep(TYPING_PAUSE);
        window.draw(Vec::new());
        let search = std::iter::from_fn(|| asked.try_recv().ok()).find_map(|asked| match asked {
            Request::Search { list, query } => Some((list, query)),
            _ => None,
        });
        let (list, query) = search.unwrap();
        assert_eq!(query, "ew");
        let found = |uri: &str| Found {
            playlists: vec![Playlist {
                uri: uri.into(),
                name: "New".into(),
                ..Playlist::default()
            }],
            ..Found::default()
        };
        for (list, uri) in [(format!("{list}er"), "late"), (list, "new")] {
            let found = found(uri);
            events.send(Event::Found { list, found }).unwrap();
        }
        window.settle();
        assert!(row(&window, "late").is_none(), "of another search");
        window.click(row(&window, "new").unwrap());
        window.settle();
        assert_eq!(first_items(&window), [LIKED_SONGS, "one", "new"]);

        let mut again = Window::open(&store);
        assert_eq!(again.app.home, window.app.home);
        again.app.start();
        assert!(again.app.page == Page::Home, "it opens there from now on");
        assert!(again.app.liked.contains("l"));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_preset_starts_the_page_with_what_the_user_has() {
        let (store, mut window) = with_playlists("home-preset");
        window.app.open(Page::Home);
        window.settle();
        window.click(window.find("Mix").unwrap());
        window.settle();
        let shown = |window: &Window| -> Vec<(String, usize)> {
            let modules = window.app.home.modules.iter();
            modules
                .map(|it| (it.name.clone(), it.items.len()))
                .collect()
        };
        let mine = window.app.collection.playlists().len() + 1;
        let expected = [("Recent songs", 0), ("Playlists", mine), ("Albums", 0)];
        assert_eq!(
            shown(&window),
            expected.map(|(name, count)| (name.to_owned(), count))
        );
        assert_eq!(first_items(&window), [""; 0]);
        assert!(window.find("Mix").is_none(), "they are for an empty page");
        assert_eq!(Window::open(&store).app.home, window.app.home);

        window.app.play_songs("one", vec![named("a")], 0);
        window.settle();
        assert!(module_area(&window, 1).contains_rect(tile(&window, 1, "a")));
        window
            .app
            .change_home(|home| home.modules[0].show_recent(Kind::Playlists));
        window.settle();
        assert!(module_area(&window, 1).contains_rect(tile(&window, 1, "one")));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn songs_and_lists_get_to_the_front_page_from_their_menus() {
        let (store, mut window) = with_playlists("home-menu");
        window.app.start();
        assert!(window.app.page.shows(LIKED_SONGS), "there is nothing yet");
        let add = |window: &mut Window, to: &str, module: &str| {
            let place = window.find(to).unwrap();
            window.click_with(PointerButton::Secondary, place);
            window.settle();
            window.click(window.find("Add to Home").unwrap());
            window.settle();
            window.click(window.find(module).unwrap());
            window.settle();
        };
        add(&mut window, "One", "New module");
        assert_eq!(first_items(&window), ["one"]);
        window.app.save_home();
        let module = window.app.home.modules[0].id;
        window
            .app
            .change_home(|home| home.module_mut(module).unwrap().name = "Mine".into());
        window.settle();
        add(&mut window, "Two", "Mine");
        assert_eq!(first_items(&window), ["one", "two"]);
        add(&mut window, "Two", "Mine");
        assert_eq!(first_items(&window), ["one", "two"], "only once");

        window.app.open(Page::Songs(List {
            uri: "one".into(),
            name: "One".into(),
        }));
        window.settle();
        add(&mut window, "b", "New module");
        let modules = &window.app.home.modules;
        assert_eq!(
            (modules[1].kind, modules[1].items[0].uri()),
            (Kind::Songs, "b")
        );
        assert_eq!(Window::open(&store).app.home, window.app.home);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_right_click_beside_the_modules_makes_a_new_one() {
        let (store, mut window) = with_modules("home-right-click");
        let count = window.app.home.modules.len();
        let title = window.texts.iter().filter(|(text, _)| text == "Home");
        let title = title
            .map(|(_, place)| *place)
            .max_by(|a, b| a.x.total_cmp(&b.x));
        window.click_with(PointerButton::Secondary, title.unwrap() + vec2(300.0, 0.0));
        window.settle();
        window.click(window.find(Kind::Artists.name()).unwrap());
        window.settle();
        let modules = &window.app.home.modules;
        assert_eq!(modules.len(), count + 1);
        assert!(modules.iter().any(|module| module.kind == Kind::Artists));
        fs::remove_dir_all(store.root()).unwrap();
    }

    /// Four modules, two next to each other on the board.
    fn with_modules(name: &str) -> (Store, Window) {
        let (store, mut window) = with_playlists(name);
        let mut home = Home::default();
        let songs = home.create(Kind::Songs);
        home.add(songs, ["a", "b", "c"].map(named).map(Item::Song).into());
        for _ in 0..3 {
            home.create(Kind::Albums);
        }
        home.arrange(|blocks| {
            for (index, block) in blocks.iter_mut().enumerate() {
                *block = home::Block {
                    column: 6 * (index % 2),
                    row: 4 * (index / 2),
                    ..home::Block::default()
                };
            }
        });
        window.app.home = Arc::new(home);
        window.app.save_home();
        window.app.settings.home.layout = home::Layout::Board;
        window.app.open(Page::Home);
        window.settle();
        (store, window)
    }

    /// It is there while the pointer is on the module.
    fn grip_of(window: &mut Window, module: u64) -> Pos2 {
        let area = module_area(window, module);
        window.draw(vec![Input::PointerMoved(area.center())]);
        window.settle();
        let grip = Id::unique(("module", module)).with("grip");
        window.context.read_response(grip).unwrap().rect.center()
    }

    /// The words beside `pointer`, on what is dragged.
    fn phantom(window: &Window, pointer: Pos2) -> Vec<&str> {
        let around = Rect::from_min_size(pointer, vec2(260.0, 70.0));
        let texts = window.texts.iter().rev();
        let mut on_it: Vec<&str> = texts
            .take(2)
            .filter(|(_, center)| around.contains(*center))
            .map(|(text, _)| text.as_str())
            .collect();
        on_it.reverse();
        on_it
    }

    #[test]
    fn a_copy_of_what_is_dragged_follows_the_pointer() {
        let root = std::env::temp_dir().join(format!("riddim-phantom-{}", std::process::id()));
        let store = Store::open(root).unwrap();
        let song = Track {
            artists: "Miles".into(),
            ..named("Blue")
        };
        store.write(LIKED_SONGS, &[song]).unwrap();
        let mut window = Window::open(&store);
        let playlists = ["a", "b", "c"].map(|name| Playlist {
            uri: name.into(),
            name: name.into(),
            ..Playlist::default()
        });
        let collection = &mut window.app.collection;
        collection.set_playlists(playlists.to_vec());
        let holding = vec!["c".to_owned()];
        collection.obey(Click::CreateFolder { holding }).unwrap();
        collection.naming.as_mut().unwrap().text = "Rock".into();
        collection.finish_naming().unwrap();
        window.settle();

        let empty = pos2(600.0, 400.0);
        let dragged = |window: &mut Window, name: &str, place: Pos2| {
            let drop = window.drag_to(name, place);
            let words = phantom(window, drop).join(", ");
            window.press(drop, false);
            window.settle();
            words
        };
        assert_eq!(dragged(&mut window, "Blue", empty), "Blue, Miles");
        assert_eq!(dragged(&mut window, "a", empty), "a");
        assert_eq!(dragged(&mut window, "Rock", empty), "Rock");
        let playlists = ["a", "b"].map(str::to_owned).to_vec();
        for (uri, pick) in [("a", Pick::Only), ("b", Pick::Toggle)] {
            let click = Click::Pick {
                uri: uri.into(),
                pick,
                shown: playlists.clone(),
            };
            window.app.collection.obey(click).unwrap();
        }
        window.settle();
        assert_eq!(dragged(&mut window, "b", empty), "2 playlists");
        assert!(phantom(&window, empty).is_empty(), "it is dropped");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn what_is_dropped_falls_into_a_row_which_lights_up_once_it_has_it() {
        let (store, mut window) = with_playlists("landing");
        let playlist = |uri: &str, editable| Playlist {
            uri: uri.into(),
            name: uri.into(),
            editable,
            ..Playlist::default()
        };
        let playlists = vec![playlist("mine", true), playlist("theirs", false)];
        window.app.collection.set_playlists(playlists);
        let song = Track {
            artists: "Miles".into(),
            ..named("Kind of Blue")
        };
        window.app.tracks = vec![song];
        let (_asked, events) = listen(&mut window.app);
        window.settle();
        // The copy is drawn last.
        let copy = |window: &Window| {
            let (text, place) = window.texts.last().unwrap();
            (text == "Miles").then_some(*place)
        };
        let light = |window: &Window, uri: &str| landing::light(&window.context, uri);

        let drop = window.drag("Kind of Blue", "theirs");
        assert!(copy(&window).is_some());
        window.press(drop, false);
        window.draw(Vec::new());
        assert_eq!(copy(&window), None, "it does not go there");

        let drop = window.drag("Kind of Blue", "mine");
        let held = copy(&window).unwrap();
        window.press(drop, false);
        for _ in 0..8 {
            window.draw(Vec::new());
        }
        let falling = copy(&window).expect("it is on its way");
        assert!(falling.x < held.x && falling.y < held.y);
        window.settle();
        assert_eq!(copy(&window), None);
        assert_eq!(light(&window, "mine"), 0.0, "Spotify has not answered");

        events.send(Event::Refused("mine".into())).unwrap();
        for _ in 0..8 {
            window.draw(Vec::new());
            assert_eq!(light(&window, "mine"), 0.0, "it only shakes");
        }
        events.send(Event::TookSong("mine".into())).unwrap();
        for _ in 0..8 {
            window.draw(Vec::new());
        }
        assert!(light(&window, "mine") > 0.5);
        assert_eq!(light(&window, "theirs"), 0.0);
        window.settle();

        store.write("mine", &window.app.tracks).unwrap();
        // The shake from before has to end.
        std::thread::sleep(Duration::from_millis(450));
        window.draw(Vec::new());
        let still = window.find("mine").unwrap();
        let has_moved = |window: &mut Window| {
            std::thread::sleep(Duration::from_millis(30));
            window.draw(Vec::new());
            window.find("mine").unwrap().x != still.x
        };
        let drop = window.drag("Kind of Blue", "mine");
        window.press(drop, false);
        assert_eq!(copy(&window), None, "it is known to be there");
        assert!(has_moved(&mut window), "it shakes at once");
        std::thread::sleep(Duration::from_millis(450));
        events.send(Event::Refused("mine".into())).unwrap();
        window.draw(Vec::new());
        assert!(!has_moved(&mut window), "once is enough");
        events.send(Event::Refused("mine".into())).unwrap();
        window.draw(Vec::new());
        assert!(has_moved(&mut window), "that was another song");
        window.settle();
        assert_eq!(light(&window, "mine"), 0.0);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_copy_of_what_is_dragged_on_home_follows_the_pointer() {
        let (store, mut window) = with_modules("home-phantom");
        let album = Album {
            uri: "spotify:album:kind".into(),
            name: "Kind".into(),
            artists: "Miles".into(),
            ..Album::default()
        };
        window
            .app
            .change_home(|home| home.add(2, vec![Item::from(&album)]));
        window.settle();
        let from = tile(&window, 2, &album.uri).center();
        let to = window.drag_from(from, from + vec2(40.0, 30.0));
        assert_eq!(phantom(&window, to), ["Kind", "Miles"]);
        window.press(to, false);
        window.settle();
        assert!(phantom(&window, to).is_empty());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_button_on_home_switches_between_shelves_and_board() {
        let (store, mut window) = with_modules("home-layout");
        let on_board = module_area(&window, 1).width();
        // The other one is the + on its left.
        let is_beside_name = |size: Vec2| (size - Vec2::splat(31.0)).length() < 0.1;
        let beside_name = window.drawn_like(is_beside_name);
        let last = beside_name.iter().map(|area| area.center());
        let button = last.max_by(|one, other| one.x.total_cmp(&other.x)).unwrap();

        window.click(button);
        window.settle();
        assert_eq!(window.app.settings.home.layout, home::Layout::Shelves);
        assert!(module_area(&window, 1).width() > on_board);
        let saved = Settings::saved_in(&store).home.layout;
        assert_eq!(saved, home::Layout::Shelves);

        window.click(button);
        window.settle();
        assert_eq!(window.app.settings.home.layout, home::Layout::Board);
        assert_eq!(module_area(&window, 1).width(), on_board);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn modules_are_moved_and_resized_on_the_grid() {
        let (store, mut window) = with_modules("home-board");
        let [first, second] = [1, 2].map(|id| module_area(&window, id));
        assert_eq!(first.top(), second.top());
        assert_eq!(first.size(), second.size());
        let before = window.app.home.clone();
        let heading = first.left_top() + vec2(40.0, 16.0);
        let to = window.drag_from(heading, heading + vec2(500.0, 0.0));
        window.press(to, false);
        window.settle();
        assert_eq!(window.app.home, before, "only its grip moves it");

        let grip = grip_of(&mut window, 1);
        let to = window.drag_from(grip, grip + (second.min - first.min) + vec2(9.0, -7.0));
        window.settle();
        assert_eq!(
            Window::open(&store).app.home.modules[0].block.column,
            0,
            "not yet"
        );
        window.press(to, false);
        window.settle();
        assert_eq!(module_area(&window, 1), second, "it snaps");
        assert!(
            module_area(&window, 2).top() > second.bottom(),
            "it makes room"
        );
        assert_eq!(Window::open(&store).app.home, window.app.home);

        window.draw(vec![Input::PointerMoved(second.center())]);
        let corner = second.max - Vec2::splat(5.0);
        let to = window.drag_from(corner, corner + vec2(-70.0, 60.0));
        window.press(to, false);
        window.settle();
        let resized = module_area(&window, 1);
        assert_eq!(resized.min, second.min);
        assert!(resized.width() < second.width() && resized.height() > second.height());
        assert_eq!(window.app.home.modules[0].block.height, 5);
        assert_eq!(window.app.home.modules[0].block.width, 5);

        window.app.settings.home.layout = home::Layout::Shelves;
        window.settle();
        assert!(module_area(&window, 1).width() > 800.0);
        let grip = grip_of(&mut window, 1);
        let to = window.drag_from(grip, grip + vec2(0.0, 250.0));
        window.settle();
        window.press(to, false);
        window.settle();
        let order: Vec<u64> = window.app.home.modules.iter().map(|it| it.id).collect();
        assert_eq!(order, [2, 1, 3, 4]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn covers_there_is_no_room_for_are_on_the_next_page() {
        let (store, mut window) = with_modules("home-pages");
        let name = |number: usize| format!("spotify:album:{number}");
        window.app.change_home(|home| {
            let album = |number: usize| Album {
                uri: name(number),
                name: number.to_string(),
                ..Album::default()
            };
            let albums = (0..30).map(|number| Item::from(&album(number)));
            home.add(2, albums.collect());
        });
        window.settle();
        let module = module_area(&window, 2);
        let first = tile(&window, 2, &name(0));
        let seen = |window: &Window| -> Vec<usize> {
            let is_seen = |number: &usize| {
                let tile = Id::unique(("home", 2u64, name(*number)));
                let tile = window.context.read_response(tile);
                tile.is_some_and(|tile| module.contains_rect(tile.rect))
            };
            (0..30).filter(is_seen).collect()
        };
        let on_page = seen(&window).len();
        assert!(on_page > 1);
        let arrow = window.drawn(Vec2::splat(29.0));
        let arrow = |onward: bool| {
            let arrows = arrow.iter().filter(|area| module.contains(area.center()));
            let mut arrows: Vec<Pos2> = arrows.map(Rect::center).collect();
            arrows.sort_by(|one, other| one.x.total_cmp(&other.x));
            arrows[arrows.len() - if onward { 1 } else { 2 }]
        };
        window.click(arrow(true));
        window.settle();
        let second_page: Vec<usize> = (on_page..2 * on_page).collect();
        assert_eq!(seen(&window), second_page);
        let moved = tile(&window, 2, &name(on_page));
        assert!((moved.min - first.min).length() < 0.6, "at the same place");
        window.click(arrow(false));
        window.settle();
        assert_eq!(seen(&window), (0..on_page).collect::<Vec<_>>());
        fs::remove_dir_all(store.root()).unwrap();
    }

    fn open_module_menu(window: &mut Window, module: u64) {
        let area = module_area(window, module);
        window.draw(vec![Input::PointerMoved(area.center())]);
        window.settle();
        let tools = window.drawn(Vec2::splat(31.0)).into_iter();
        let tools = tools.filter(|tool| area.contains(tool.center()));
        let more = tools.max_by(|one, other| one.left().total_cmp(&other.left()));
        window.click(more.unwrap().center());
        window.settle();
    }

    #[test]
    fn what_recents_show_is_chosen_in_their_menu() {
        let (store, mut window) = with_playlists("recents-menu");
        let mut home = Home::default();
        let id = home.create(Kind::Recents);
        window.app.home = Arc::new(home);
        window.app.open(Page::Home);
        window.settle();
        open_module_menu(&mut window, id);
        assert_eq!(window.find("Artists"), None, "folded away");
        window.click(window.find("Show").unwrap());
        window.settle();
        window.click(window.find("Artists").unwrap());
        window.settle();
        assert_eq!(window.app.home.modules[0].recent, Kind::Artists);
        assert!(window.find("Recent artists").is_some());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_rated_module_shows_the_songs_of_its_rule_and_follows_the_ratings() {
        let (store, mut window) = with_playlists("rated-module");
        let (mut asked, events) = listen(&mut window.app);
        let wanted = |asked: &mut UnboundedReceiver<Request>| {
            std::iter::from_fn(|| asked.try_recv().ok()).find_map(|request| match request {
                Request::RatedSongs(mut songs) => {
                    songs.sort();
                    Some(songs)
                }
                _ => None,
            })
        };
        let stars = |half_stars| Some(Rating::from_half_stars(half_stars));
        window.app.rate("l", stars(10));
        window.app.rate("rated-a", stars(9));
        window.app.rate("rated-b", stars(5));
        assert_eq!(wanted(&mut asked), None, "no module shows them");

        let mut home = Home::default();
        let id = home.create(Kind::Rated);
        window.app.home = Arc::new(home);
        window.app.arrange_rated();
        let unknown = Some(vec!["rated-a".to_owned(), "rated-b".to_owned()]);
        assert_eq!(wanted(&mut asked), unknown, "the one on the page is known");
        window.app.arrange_rated();
        assert_eq!(wanted(&mut asked), None, "once");

        window.app.open(Page::Home);
        window.settle();
        assert!(window.find("4 stars and up").is_some());
        assert!(window.find("l").is_some());
        assert_eq!(window.find("rated-a"), None, "not known yet");
        let known = ["rated-a", "rated-b"].map(named).to_vec();
        events.send(Event::RatedSongs(known)).unwrap();
        window.settle();
        assert!(window.find("rated-a").is_some());
        assert_eq!(window.find("rated-b"), None, "it has too few stars");

        open_module_menu(&mut window, id);
        let stars = Id::unique(("module", id)).with("more").with("stars");
        let stars = window.context.read_response(stars).unwrap().rect;
        // The left half of the third star.
        window.click(stars.left_center() + vec2(36.0, 0.0));
        window.settle();
        window.click(window.find("Only").unwrap());
        window.settle();
        let rule = window.app.home.modules[0].rule;
        assert_eq!((rule.stars.stars(), rule.is_exact), (2.5, true));
        assert!(window.find("2.5 stars").is_some(), "its name follows");
        assert!(window.find("rated-b").is_some());
        assert_eq!(window.find("rated-a"), None);

        window.app.rate("rated-b", None);
        window.settle();
        assert_eq!(window.find("rated-b"), None);
        assert!(window.find("No songs with these stars yet").is_some());
        let saved: Vec<Track> = store.read(RATED).unwrap();
        let mut saved: Vec<&str> = saved.iter().map(|song| song.uri.as_str()).collect();
        saved.sort();
        assert_eq!(
            saved,
            ["l", "rated-a", "rated-b"],
            "until the next one is learned"
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn rated_songs_are_asked_for_again_a_while_after_that_failed() {
        let (store, mut window) = with_playlists("rated-again");
        let (mut asked, events) = listen(&mut window.app);
        let mut wanted = |window: &mut Window| {
            window.app.arrange_rated();
            std::iter::from_fn(|| asked.try_recv().ok()).find_map(|request| match request {
                Request::RatedSongs(mut songs) => {
                    songs.sort();
                    Some(songs)
                }
                _ => None,
            })
        };
        let fail = |window: &mut Window, songs: &[&str]| {
            let songs = songs.iter().map(|song| (*song).to_owned()).collect();
            events.send(Event::RatedSongsFailed(songs)).unwrap();
            window.draw(Vec::new());
        };
        let wait = |window: &mut Window| {
            let failed = window.app.rated_failed.unwrap();
            window.app.rated_failed = failed.checked_sub(home_page::RATED_ASKED_AGAIN_AFTER);
        };
        let stars = |half_stars| Some(Rating::from_half_stars(half_stars));
        window.app.rate("rated-a", stars(9));
        window.app.rate("rated-b", stars(5));
        let mut home = Home::default();
        home.create(Kind::Rated);
        window.app.home = Arc::new(home);
        let both = Some(vec!["rated-a".to_owned(), "rated-b".to_owned()]);
        assert_eq!(wanted(&mut window), both);

        fail(&mut window, &["rated-a"]);
        for _ in 0..3 {
            assert_eq!(wanted(&mut window), None, "not with every change");
        }
        wait(&mut window);
        let failed = Some(vec!["rated-a".to_owned()]);
        assert_eq!(
            wanted(&mut window),
            failed,
            "the other was not said to fail"
        );
        assert_eq!(wanted(&mut window), None, "once");

        fail(&mut window, &[]);
        wait(&mut window);
        assert_eq!(wanted(&mut window), None, "nothing failed");
        fail(&mut window, &["never asked", "rated-b", "rated-b", ""]);
        assert_eq!(wanted(&mut window), None);
        wait(&mut window);
        let rated = Some(vec!["rated-b".to_owned()]);
        assert_eq!(wanted(&mut window), rated, "only what is rated");

        fail(&mut window, &["rated-a", "rated-b"]);
        wait(&mut window);
        let known = vec![named("rated-a")];
        events.send(Event::RatedSongs(known)).unwrap();
        window.draw(Vec::new());
        let other = Some(vec!["rated-b".to_owned()]);
        assert_eq!(wanted(&mut window), other, "a song that is learned");
        assert_eq!(wanted(&mut window), None);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_module_of_new_releases_is_filled_once_and_kept_for_the_next_start() {
        let (store, mut window) = with_playlists("new-releases");
        let (mut asked, events) = listen(&mut window.app);
        let is_asked = |asked: &mut UnboundedReceiver<Request>| {
            std::iter::from_fn(|| asked.try_recv().ok())
                .any(|request| matches!(request, Request::NewReleases))
        };
        window.app.ask_for_new_releases();
        assert!(!is_asked(&mut asked), "no module shows them");

        window.app.open(Page::Home);
        window.app.change_home(|home| {
            home.create(Kind::NewReleases);
        });
        assert!(is_asked(&mut asked));
        window.app.change_home(|home| {
            home.create(Kind::NewReleases);
        });
        assert!(!is_asked(&mut asked), "once");
        window.settle();
        assert!(window.find("New releases").is_some());
        let nothing = "Nothing new from the artists you follow";
        assert!(window.find(nothing).is_some());

        let album = |name: &str| Album {
            uri: format!("spotify:album:{name}"),
            name: name.to_owned(),
            artists: format!("{name} band"),
            ..Album::default()
        };
        let albums = vec![album("Newest LP"), album("Older EP")];
        events.send(Event::NewReleases(albums)).unwrap();
        window.settle();
        assert_eq!(window.find(nothing), None);
        let newest = window.find("Newest LP").unwrap();
        let older = window.find("Older EP").unwrap();
        assert!(newest.x < older.x, "in the order they came");
        assert!(window.find("Newest LP band").is_some());

        let again = Window::open(&store);
        let kept: Vec<&str> = again.app.new_releases.iter().map(Item::name).collect();
        assert_eq!(kept, ["Newest LP", "Older EP"], "shown at once next time");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_removed_module_is_put_back() {
        let (store, mut window) = with_modules("home-undo");
        let before = window.app.home.clone();
        open_module_menu(&mut window, 1);
        window.click(window.find("Remove").unwrap());
        window.draw(Vec::new());
        assert_eq!(window.app.home.modules.len(), 3);
        assert_eq!(Window::open(&store).app.home.modules.len(), 3);
        window.click(window.find("Undo").unwrap());
        assert_eq!(window.app.home, before);
        assert_eq!(*Window::open(&store).app.home, *before);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_song_on_the_front_page_goes_on_with_those_around_it() {
        let (store, mut window) = with_modules("home-play");
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        let song = tile(&window, 1, "b").center();
        window.click(song);
        assert_eq!(played(&mut commands), [("abc".to_owned(), 1)]);
        assert_eq!(window.app.recents.of(Kind::Songs)[0].uri(), "b");

        let [from, to] = ["a", "c"].map(|uri| tile(&window, 1, uri).center());
        window.drag_from(from, to);
        window.settle();
        window.press(to, false);
        window.settle();
        assert_eq!(first_items(&window), ["b", "c", "a"]);
        assert!(played(&mut commands).is_empty(), "it was only moved");

        window.click_with(PointerButton::Secondary, to);
        window.settle();
        window.click(window.find("Remove from Home").unwrap());
        window.settle();
        assert_eq!(first_items(&window), ["b", "c"]);

        window.app.play_songs("one", vec![named("d")], 0);
        window.app.play_songs("one", vec![named("e")], 0);
        window.app.play_songs("one", vec![named("d")], 0);
        let recents = |kind: Kind| -> Vec<&str> {
            let items = window.app.recents.of(kind).iter();
            items.map(Item::uri).collect()
        };
        assert_eq!(recents(Kind::Songs), ["d", "e", "b"], "each once");
        assert_eq!(recents(Kind::Playlists), ["one"], "the list they are from");
        let again = Window::open(&store).app.recents;
        assert_eq!(again, window.app.recents);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_artist_of_every_song_played_is_a_recent_one() {
        let (store, mut window) = with_playlists("recent-artists");
        let (mut asked, _commands, events) = listen_to_all(&mut window.app);
        let mut portraits = move || -> Vec<String> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::Portrait(artist) => Some(artist),
                    _ => None,
                })
                .collect()
        };
        let artist = |name: &str| format!("spotify:artist:{name}");
        let by = |song: &str, artists: &[&str]| Track {
            links: Some(Links {
                artists: artists
                    .iter()
                    .map(|name| List {
                        uri: artist(name),
                        name: (*name).into(),
                    })
                    .collect(),
                album: List::default(),
            }),
            ..named(song)
        };
        let recents = |window: &Window| -> String {
            let artists = window.app.recents.of(Kind::Artists).iter();
            artists.map(Item::name).collect()
        };
        window
            .app
            .play_songs("one", vec![by("s", &["Ella", "Louis"])], 0);
        window.app.play_songs("one", vec![by("t", &["Nina"])], 0);
        assert_eq!(recents(&window), "NinaElla", "guests do not count");
        assert_eq!(portraits(), [artist("Ella"), artist("Nina")]);

        let found = Artist {
            uri: artist("Ella"),
            name: "Ella".into(),
            cover: Some("face".into()),
        };
        events.send(Event::Portrait(found)).unwrap();
        window.draw(Vec::new());
        window.app.play_songs("one", vec![by("u", &["Ella"])], 0);
        assert_eq!(recents(&window), "EllaNina");
        assert_eq!(window.app.recents.of(Kind::Artists)[0].covers(), ["face"]);
        assert!(portraits().is_empty(), "it is known");

        let page = artist("Nina");
        window
            .app
            .play_songs(&page, vec![by("v", &["Ella", "Nina"])], 0);
        assert_eq!(recents(&window), "NinaElla", "played from their page");
        let playback = window.app.playback.clone().unwrap();
        portraits();
        events.send(Event::Playback(playback)).unwrap();
        window.draw(Vec::new());
        assert_eq!(recents(&window), "NinaElla");
        assert!(portraits().is_empty(), "nothing new was played");
        assert_eq!(Window::open(&store).app.recents, window.app.recents);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_devices_are_listed_beside_the_volume_and_one_is_chosen_to_play() {
        let (store, mut window) = with_playlists("devices");
        let (mut asked, events) = listen(&mut window.app);
        window.app.show_at_once(Track::default(), None);
        window.settle();
        while asked.try_recv().is_ok() {}
        // The rightmost of the buttons at the bottom.
        let buttons = window.drawn(Vec2::splat(34.0)).into_iter();
        let place = |button: &Rect| (button.bottom().round(), button.left());
        let button = buttons.max_by(|one, other| place(one).partial_cmp(&place(other)).unwrap());
        window.click(button.unwrap().center());
        window.settle();
        assert!(matches!(asked.try_recv(), Ok(Request::Devices)));
        assert!(window.find("Looking for devices…").is_some());

        let device = |id: &str, name: &str, is_this| crate::devices::Device {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: crate::devices::Kind::Phone,
            plays: is_this,
            is_this,
        };
        let devices = vec![
            device("here", "Riddim", true),
            device("phone", "A phone", false),
        ];
        events.send(Event::Devices(Some(devices))).unwrap();
        window.settle();
        assert!(window.find("This computer").is_some());
        window.click(window.find("A phone").unwrap());
        window.settle();
        let Ok(Request::PlayOn(chosen)) = asked.try_recv() else {
            panic!("nothing was chosen");
        };
        assert_eq!(chosen, "phone");

        assert!(
            asked.try_recv().is_err(),
            "not asked again as the list closes"
        );
        window.click(button.unwrap().center());
        window.settle();
        assert!(
            matches!(asked.try_recv(), Ok(Request::Devices)),
            "but as it opens"
        );
        assert!(window.find("Looking for devices…").is_some());
        events.send(Event::Devices(Some(Vec::new()))).unwrap();
        window.settle();
        assert!(window.find("No devices found").is_some());
        events.send(Event::Devices(None)).unwrap();
        window.settle();
        assert!(window.find("Couldn't find your devices").is_some());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_speed_is_chosen_at_the_bottom_while_a_podcast_plays() {
        let (store, mut window) = with_playlists("speed");
        let (mut asked, events) = listen(&mut window.app);
        let play = |window: &mut Window, uri: &str| {
            let track = Track {
                uri: uri.into(),
                ..Track::default()
            };
            window.app.show_at_once(track, None);
            window.settle();
        };
        let speed_is_asked = |asked: &mut UnboundedReceiver<Request>| {
            let mut is_asked = false;
            while let Ok(request) = asked.try_recv() {
                is_asked |= matches!(request, Request::Speed);
            }
            is_asked
        };
        play(&mut window, "spotify:track:a");
        events.send(Event::Speed(1.5)).unwrap();
        window.settle();
        assert!(!speed_is_asked(&mut asked), "a song has no speed");
        assert_eq!(window.find("1.5×"), None);
        window.app.speed = None;

        play(&mut window, "spotify:episode:a");
        assert!(speed_is_asked(&mut asked));
        window.settle();
        assert!(!speed_is_asked(&mut asked), "once for an episode");
        play(&mut window, "spotify:episode:b");
        assert!(
            speed_is_asked(&mut asked),
            "again for the next, as nothing was told"
        );
        assert_eq!(window.find("1×"), None, "not until it is known");
        events.send(Event::Speed(1.0)).unwrap();
        window.settle();
        window.click(window.find("1×").unwrap());
        window.settle();
        window.click(window.find("1.5×").unwrap());
        window.settle();
        let Ok(Request::SetSpeed { speed, before }) = asked.try_recv() else {
            panic!("no speed was chosen");
        };
        assert_eq!((speed, before), (1.5, 1.0), "with the one before");
        assert!(window.find("1.5×").is_some(), "shown at once");
        assert!(!speed_is_asked(&mut asked), "asked only once");

        window.click(LYRICS_BUTTON + vec2(109.0, 0.0));
        window.settle();
        assert!(speed_is_asked(&mut asked), "it may have changed elsewhere");
        window.scroll(-640.0);
        assert!(window.find("Podcast speed").is_some());
        // The one in the options, above the one at the bottom.
        let shown = window.texts.iter().filter(|(text, _)| text == "1.5×");
        let shown = shown.map(|(_, place)| *place);
        let in_options = shown.min_by(|one, other| one.y.total_cmp(&other.y));
        window.click(in_options.unwrap());
        window.settle();
        window.click(window.find("2×").unwrap());
        window.settle();
        let Ok(Request::SetSpeed { speed, before }) = asked.try_recv() else {
            panic!("no speed was chosen in the options");
        };
        assert_eq!((speed, before), (2.0, 1.5));
        assert_eq!(window.app.speed, Some(2.0));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn shuffle_and_repeat_of_music_from_elsewhere_are_shown_but_not_kept() {
        let (store, mut window) = with_playlists("followed-options");
        let (_asked, _commands, events) = listen_to_all(&mut window.app);
        let own = Options {
            shuffle: false,
            repeat: Repeat::One,
        };
        let of_phone = Options {
            shuffle: true,
            repeat: Repeat::All,
        };
        window.app.options = own;
        events.send(Event::FollowedOptions(of_phone)).unwrap();
        window.settle();
        assert_eq!(window.app.shown_options(), own, "Riddim's own music plays");

        let follows = |follows: bool| {
            Event::UpNext(UpNext {
                follows,
                ..UpNext::default()
            })
        };
        events.send(follows(true)).unwrap();
        window.settle();
        assert_eq!(window.app.shown_options(), of_phone);
        let saves = store.writes_of(OPTIONS);
        let chosen = Options {
            shuffle: false,
            repeat: Repeat::All,
        };
        window.app.choose_options(chosen);
        assert_eq!(window.app.shown_options(), chosen, "at once");
        assert_eq!(window.app.options, own, "Riddim's own stay as they were");
        assert_eq!(store.writes_of(OPTIONS), saves, "and nothing is saved");

        events.send(follows(false)).unwrap();
        window.settle();
        assert_eq!(window.app.shown_options(), own);
        window.app.choose_options(chosen);
        assert_eq!(window.app.options, chosen);
        assert_eq!(store.writes_of(OPTIONS), saves + 1);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_list_that_is_played_from_has_the_accent_in_the_sidebar() {
        let (store, mut window) = with_playlists("playing-in-sidebar");
        let accent = window.context.global_style().visuals.hyperlink_color;
        let has_accent = |window: &Window, name: &str| {
            let mut named = window.colors.iter().filter(|(text, _)| text == name);
            let (_, color) = named
                .next()
                .unwrap_or_else(|| panic!("{name} is not shown"));
            *color == accent
        };
        assert!(!has_accent(&window, "One") && !has_accent(&window, "Two"));
        assert!(!has_accent(&window, "Liked Songs"));

        window.app.show_at_once(named("a"), Some("one".into()));
        window.settle();
        assert!(has_accent(&window, "One"));
        assert!(!has_accent(&window, "Two") && !has_accent(&window, "Liked Songs"));

        window
            .app
            .show_at_once(named("l"), Some(LIKED_SONGS.into()));
        window.settle();
        assert!(has_accent(&window, "Liked Songs"));
        assert!(!has_accent(&window, "One"), "only the one that plays");

        // A song from the queue, or from another device, is from no list.
        window.app.show_at_once(named("a"), None);
        window.settle();
        assert!(!has_accent(&window, "One") && !has_accent(&window, "Liked Songs"));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn discord_is_told_only_while_that_is_switched_on() {
        let (store, mut window) = with_playlists("discord");
        let (_asked, _commands, events) = listen_to_all(&mut window.app);
        let mut told = window.app.worker.as_ref().unwrap().discord.subscribe();
        window.app.show_at_once(
            Track {
                uri: "a".into(),
                ..Track::default()
            },
            None,
        );
        let mut playback = window.app.playback.clone().unwrap();
        playback.is_here = true;
        playback.clock.playing = true;
        events.send(Event::Playback(playback)).unwrap();
        window.settle();
        assert!(told.borrow_and_update().is_none(), "off at first");

        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-525.0);
        window.flip("Discord status");
        window.settle();
        assert!(told.borrow_and_update().is_some());
        assert!(Settings::saved_in(&store).shows_in_discord);

        window.flip("Discord status");
        window.settle();
        assert!(told.borrow_and_update().is_none());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_computer_is_asked_once_to_open_riddim_or_not() {
        let (store, mut window) = with_playlists("startup");
        let (mut asked, _events) = listen(&mut window.app);
        let mut wanted = || {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::OpenAtStartup(is_wanted) => Some(is_wanted),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-525.0);
        assert!(wanted().is_empty(), "off at first");
        for is_wanted in [true, false] {
            window.flip("Open at startup");
            window.settle();
            assert_eq!(wanted(), [is_wanted]);
            assert_eq!(Settings::saved_in(&store).opens_at_startup, is_wanted);
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn an_episode_makes_its_podcast_a_recent_one_and_is_no_song() {
        let (store, mut window) = with_playlists("recent-podcasts");
        let show = Show {
            uri: "spotify:show:tea".into(),
            name: "Tea".into(),
            ..Show::default()
        };
        window.app.collection.set_shows(vec![show]);
        let episode = Track {
            links: Some(Links {
                artists: vec![List {
                    uri: "spotify:show:tea".into(),
                    name: "Tea".into(),
                }],
                album: List::default(),
            }),
            ..named("spotify:episode:a")
        };
        window.app.play_songs("home:1", vec![episode], 0);
        assert!(window.app.recents.of(Kind::Songs).is_empty());
        assert_eq!(window.app.recents.of(Kind::Podcasts)[0].name(), "Tea");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_module_is_changed_and_removed_in_its_menu() {
        let (store, mut window) = with_playlists("module-menu");
        let mut home = Home::default();
        let id = home.create(Kind::Playlists);
        home.add(id, vec![Item::liked_songs()]);
        window.app.home = Arc::new(home);
        window.app.open(Page::Home);
        window.settle();
        let menu = Id::unique(("module", id)).with("more");
        open_module_menu(&mut window, id);
        assert!(egui::Popup::is_id_open(&window.context, menu));
        assert_eq!(window.find("From covers"), None, "folded away");

        window.click(window.find("Rows").unwrap());
        window.settle();
        assert_eq!(window.app.home.modules[0].look, home::Look::Rows);
        window.click(window.find("Background color").unwrap());
        window.settle();
        window.click(window.find("From covers").unwrap());
        window.settle();
        let background = window.app.home.modules[0].background;
        assert_eq!(background, Some(home::Background::FromCovers));

        window.click(window.find("Remove").unwrap());
        window.settle();
        assert!(window.app.home.modules.is_empty());
        assert!(!egui::Popup::is_id_open(&window.context, menu));
        assert!(window.find("Undo").is_some());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_menu_of_a_module_stays_open_while_its_colour_is_picked() {
        let (store, mut window) = with_playlists("module-colour");
        let mut home = Home::default();
        // So low that the menu has no room below once it has grown.
        home.create(Kind::Playlists);
        home.create(Kind::Playlists);
        let id = home.create(Kind::Playlists);
        window.app.home = Arc::new(home);
        window.app.open(Page::Home);
        window.settle();
        window.scroll(-160.0);
        let menu = Id::unique(("module", id)).with("more");
        open_module_menu(&mut window, id);
        window.click(window.find("Background color").unwrap());
        window.settle();
        for choice in ["Panel", "None", "From covers"] {
            // The menu has moved by the time the button of the mouse is let go.
            let place = window.find(choice).unwrap();
            window.draw(vec![Input::PointerMoved(place)]);
            window.press(place, true);
            window.draw(Vec::new());
            window.draw(Vec::new());
            window.press(place, false);
            window.settle();
            let is_open = egui::Popup::is_id_open(&window.context, menu);
            assert!(is_open, "after {choice}");
        }
        let background = |window: &Window| window.app.home.modules[2].background;
        assert_eq!(background(&window), Some(home::Background::FromCovers));

        // The swatch after the choices is for a colour of one's own, as under
        // Options. Its picker makes the menu grow, which moves it.
        let choices = window.find("From covers").unwrap();
        let swatches = window.drawn(Vec2::splat(26.0)).into_iter();
        let nearest = |swatch: &Rect| swatch.center().distance(choices) as i32;
        let swatch = swatches.min_by_key(nearest).unwrap().center();
        let hues = vec2(200.0, 14.0);
        assert!(window.drawn(hues).is_empty(), "no picker yet");
        window.draw(vec![Input::PointerMoved(swatch)]);
        window.press(swatch, true);
        window.draw(Vec::new());
        window.draw(Vec::new());
        window.press(swatch, false);
        window.settle();
        let first = background(&window);
        assert!(matches!(first, Some(home::Background::Own(_))), "{first:?}");
        let is_open = egui::Popup::is_id_open(&window.context, menu);
        assert!(is_open, "after the swatch");

        // The colour it starts with is grey, which has no hue to change.
        let shades = window.drawn(vec2(200.0, 140.0))[0];
        window.click(shades.right_top() + vec2(-4.0, 4.0));
        window.settle();
        let picked = background(&window);
        assert!(matches!(picked, Some(home::Background::Own(_))));
        assert_ne!(picked, first, "another colour");
        assert!(egui::Popup::is_id_open(&window.context, menu));

        window.click(window.find("Panel").unwrap());
        window.settle();
        assert!(
            window.drawn(hues).is_empty(),
            "the picker goes with its choice"
        );
        assert!(egui::Popup::is_id_open(&window.context, menu));
        window.click(pos2(300.0, 20.0));
        window.settle();
        let is_open = egui::Popup::is_id_open(&window.context, menu);
        assert!(!is_open, "a click beside it closes it");
        open_module_menu(&mut window, id);
        assert!(egui::Popup::is_id_open(&window.context, menu));
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        window.settle();
        let is_open = egui::Popup::is_id_open(&window.context, menu);
        assert!(!is_open, "and so does Escape");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn recents_show_what_fits_and_keep_their_size() {
        let (store, mut window) = with_playlists("recents-fit");
        let album = |number: usize| {
            Item::from(&Album {
                uri: format!("spotify:album:{number}"),
                name: format!("LP {number}"),
                ..Album::default()
            })
        };
        let mut home = Home::default();
        let id = home.create(Kind::Recents);
        home.module_mut(id).unwrap().show_recent(Kind::Albums);
        window.app.home = Arc::new(home);
        window.app.settings.home.layout = home::Layout::Board;
        window.app.open(Page::Home);
        let mut shown_after = |played: std::ops::Range<usize>| {
            for number in played {
                Arc::make_mut(&mut window.app.recents).remember(album(number));
            }
            window.settle();
            window.settle();
            let names = window
                .texts
                .iter()
                .filter(|(text, _)| text.starts_with("LP "));
            let last = window.app.recents.of(Kind::Albums)[0].uri();
            (names.count(), tile(&window, id, last))
        };
        let (few, place) = shown_after(0..2);
        assert_eq!(few, 2);
        let (many, with_many) = shown_after(2..30);
        assert!((3..28).contains(&many), "{many}");
        assert_eq!(with_many, place, "the last one is always as large");
        let (more, _) = shown_after(30..40);
        assert_eq!(more, many);
        assert_eq!(window.find("Further"), None);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_search_is_not_a_recent_playlist() {
        let (store, mut window) = with_playlists("recent-search");
        window.app.search.text = "soma".into();
        window.app.search();
        let list = window.app.current().to_owned();
        assert_eq!(list, "search:soma");
        window
            .app
            .play_songs(&list, vec![named("spotify:track:a")], 0);
        assert_eq!(window.app.recents.of(Kind::Songs).len(), 1);
        for kind in [Kind::Playlists, Kind::Artists] {
            assert!(window.app.recents.of(kind).is_empty());
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_playlist_on_the_front_page_follows_its_name() {
        let (store, mut window) = with_playlists("home-rename");
        let (_asked, events) = listen(&mut window.app);
        let mut playlist = window.app.collection.playlist("one").unwrap().clone();
        window.app.change_home(|home| {
            let module = home.create(Kind::Playlists);
            home.add(module, vec![Item::from(&playlist)]);
        });
        playlist.name = "Renamed".into();
        events.send(Event::Playlists(vec![playlist])).unwrap();
        window.draw(Vec::new());
        assert_eq!(window.app.home.modules[0].items[0].name(), "Renamed");
        assert_eq!(Window::open(&store).app.home, window.app.home);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_banner_tells_when_an_option_needs_a_restart() {
        let root = std::env::temp_dir().join(format!("riddim-needs-{}", std::process::id()));
        let mut window = Window::open(&Store::open(root.clone()).unwrap());
        let _others = listen(&mut window.app);
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-985.0 - EQUALIZER_HEIGHT);
        let told = "Settings require a restart";
        assert_eq!(window.find(told), None);

        let option = window.find("Cache size").unwrap();
        window.flip("Unlimited cache");
        window.draw(Vec::new());
        window.draw(Vec::new());
        let slides_from = window.find(told).unwrap().y;
        window.settle();
        assert!(window.find(told).unwrap().y > slides_from + 20.0);
        assert!(window.find("Restart").is_some());
        assert_eq!(window.find("Cache size"), Some(option), "nothing moves");
        window.flip("Unlimited cache");
        window.settle();
        assert_eq!(window.find(told), None, "it is as it was");

        window.flip("Unlimited cache");
        window.settle();
        window.put_off(told);
        assert_eq!(window.find(told), None, "it was put off");
        assert!(window.app.settings.song_cache.is_unlimited);

        window.app.settings.song_cache.is_unlimited = false;
        window.flip("Unlimited cache");
        window.settle();
        assert!(window.find(told).is_some(), "another change");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_key_of_soloist_is_pasted_and_saved_but_not_kept() {
        let root = std::env::temp_dir().join(format!("riddim-paste-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let mut wanted = window.app.worker.as_ref().unwrap().soloist.subscribe();
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-985.0 - EQUALIZER_HEIGHT);
        let field = window.find("Paste your key").unwrap();
        let save = window.find("Save").unwrap();

        window.click(save);
        assert!(!wanted.has_changed().unwrap(), "there is nothing to save");
        window.click(field);
        window.draw(vec![Input::Paste("two words".into())]);
        window.click(save);
        window.draw(Vec::new());
        assert!(!wanted.has_changed().unwrap());
        let is_told = |window: &Window, start: &str| {
            window.texts.iter().any(|(text, _)| text.starts_with(start))
        };
        assert!(is_told(&window, "This does not look like a key"));

        window.click(field);
        let select_all = Input::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        window.draw(vec![select_all, Input::Paste(" secret-1 ".into())]);
        window.draw(Vec::new());
        assert!(!is_told(&window, "This does not look like a key"));
        assert!(!is_told(&window, " secret") && !is_told(&window, "secret"));
        window.click(save);
        window.draw(Vec::new());
        assert!(wanted.borrow_and_update().new_key == ApiKey::read("secret-1"));
        assert!(is_told(&window, "Saving"));
        assert!(
            window.find("Paste your key").is_some(),
            "the field is empty"
        );
        for is_saved in [false, true, false] {
            events.send(Event::ApiKey(is_saved)).unwrap();
            window.draw(Vec::new());
            assert_eq!(window.find("Saved").is_some(), is_saved);
            assert_eq!(window.find("Paste your key").is_none(), is_saved);
        }
        assert!(is_told(&window, "Get one from Spotify"));

        for file in fs::read_dir(store.root().join("lists")).unwrap() {
            let saved = fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!saved.contains("secret-1"));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tab_and_space_reach_what_the_mouse_does() {
        let root = std::env::temp_dir().join(format!("riddim-tab-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_requests, mut commands, _events) = listen_to_all(&mut window.app);
        window.app.show_at_once(Track::default(), None);
        let key = |key, pressed| Input::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        window.keys(vec![key(Key::Space, true), key(Key::Space, false)]);
        assert!(commands.try_recv().is_ok(), "it pauses the song");

        window.app.drawer.open(Contents::Options);
        window.settle();
        let swatch = window.drawn(Vec2::splat(26.0))[2];
        let is_there = |window: &Window| {
            let focused = window.context.memory(|memory| memory.focused());
            let response = focused.and_then(|id| window.context.read_response(id));
            response.is_some_and(|response| response.rect == swatch)
        };
        for _ in 0..60 {
            if is_there(&window) {
                break;
            }
            window.keys(vec![key(Key::Tab, true), key(Key::Tab, false)]);
        }
        assert!(is_there(&window));
        window.keys(vec![key(Key::Space, true), key(Key::Space, false)]);
        assert_eq!(window.app.settings.accent, Accent::Pink);
        assert!(commands.try_recv().is_err(), "the song plays on");

        window.context.set_zoom_factor(1.2);
        window.app.settings.size = 1.2;
        window.scroll(-200.0);
        assert!(window.find("120%").is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_play_is_counted_once_and_wears_the_record_only_if_that_is_chosen() {
        let (store, mut window) = with_playlists("wear");
        let worn = named("worn");
        for _ in 0..3 {
            window.app.show_at_once(worn.clone(), None);
        }
        assert_eq!(window.app.plays.of("worn"), 1, "however often it is told");
        for _ in 0..30 {
            window.app.show_at_once(named("other"), None);
            window.app.show_at_once(worn.clone(), None);
        }
        assert_eq!(window.app.plays.of("worn"), 31);
        let saved: Plays = store.read(PLAYS).unwrap();
        assert_eq!((saved.of("worn"), saved.of("other")), (31, 30));

        // A song that repeats: seen near its end, then at its start again.
        let be_at = |window: &mut Window, seconds: u64| {
            let playback = window.app.playback.as_mut().unwrap();
            playback.track.duration_ms = 200_000;
            playback.clock.position = Duration::from_secs(seconds);
            playback.clock.at = Instant::now();
            window.app.count_play();
            window.app.plays.of("worn")
        };
        assert_eq!(be_at(&mut window, 100), 31);
        assert_eq!(be_at(&mut window, 3), 31, "sought back from the middle");
        assert_eq!(be_at(&mut window, 185), 31);
        assert_eq!(be_at(&mut window, 199), 31);
        assert_eq!(be_at(&mut window, 2), 32, "it began again");
        assert_eq!(be_at(&mut window, 4), 32);
        assert_eq!(be_at(&mut window, 175), 32);
        assert_eq!(be_at(&mut window, 20), 32, "not at the start");

        let playback = window.app.playback.as_mut().unwrap();
        playback.clock.playing = false;
        playback.track = named("paused");
        window.app.count_play();
        assert_eq!(window.app.plays.of("paused"), 0, "it does not play");

        assert_eq!(window.app.wear_of(&worn), Wear::default(), "not chosen");
        window.app.settings.shows_wear = true;
        let wear = window.app.wear_of(&worn);
        assert!(wear.amount > 0.3 && wear.amount < 1.0, "{wear:?}");
        assert_eq!(window.app.wear_of(&worn), wear, "the same scratches");
        let new = window.app.wear_of(&named("new"));
        assert_eq!(new.amount, 0.0);
        assert_ne!(new.seed, wear.seed, "each record has its own");
        window.settle();
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_click_on_the_tray_icon_opens_a_panel_that_plays_and_opens_riddim() {
        let root = std::env::temp_dir().join(format!("riddim-flyout-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        let icon = flyout::IconPlace {
            left: 900.0,
            top: 700.0,
            right: 924.0,
            bottom: 724.0,
            screen: None,
        };
        assert_eq!(window.find("Open Riddim"), None);
        window.app.click_tray_icon(icon);
        window.settle();
        assert!(window.find("Open Riddim").is_some());
        assert!(window.find("Nothing plays").is_some());

        let song = Track {
            title: "Tray song".into(),
            artists: "Tray band".into(),
            ..named("tray")
        };
        window.app.show_at_once(song, None);
        window.settle();
        assert!(window.find("Tray band").is_some());
        while commands.try_recv().is_ok() {}
        // Each is drawn as a shape and as its edge.
        let mut buttons = window.drawn_like(|size| size.y == 40.0 && size.x < 150.0);
        buttons.dedup();
        let [previous, toggle, next] = buttons[..] else {
            panic!("three buttons to play with");
        };
        assert!(toggle.width() > previous.width(), "the one to reach for");
        for button in [previous, next, toggle] {
            window.click(button.center());
        }
        let told: Vec<&str> = std::iter::from_fn(|| commands.try_recv().ok())
            .filter_map(|command| match command {
                Command::Previous => Some("previous"),
                Command::Next => Some("next"),
                Command::Toggle | Command::Pause | Command::Resume => Some("toggle"),
                _ => None,
            })
            .collect();
        assert_eq!(told, ["previous", "next", "toggle"]);

        window.app.click_tray_icon(icon);
        window.settle();
        assert_eq!(window.find("Open Riddim"), None, "another click closes it");
        window.app.click_tray_icon(icon);
        window.settle();
        window.click(window.find("Open Riddim").unwrap());
        window.settle();
        assert_eq!(
            window.find("Open Riddim"),
            None,
            "it made way for the window"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_pickup_is_dragged_across_the_record_to_seek() {
        let root = std::env::temp_dir().join(format!("riddim-pickup-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        window.app.settings.shows_pickup = true;
        let song = Track {
            duration_ms: 200_000,
            ..named("song")
        };
        window.app.show_at_once(song, None);
        let shown = window.app.playback.as_mut().unwrap();
        shown.clock.playing = false;
        shown.clock.position = Duration::from_secs(20);
        window.settle();
        while commands.try_recv().is_ok() {}
        let head = |window: &Window| {
            let head = window.context.read_response(Id::unique("pickup"));
            head.unwrap().rect.center()
        };

        // The middle of the record is to the left of the head.
        let from = head(&window);
        // The record is small here, so the whole song is only a few points.
        let to = window.drag_from(from, from - vec2(3.0, 0.0));
        let held_at = window.app.seeking.unwrap();
        assert!(held_at > 25.0 && held_at < 190.0, "{held_at}");
        assert!(commands.try_recv().is_err(), "not before it is let go");
        // Its place is known a frame after it was drawn there.
        window.draw(Vec::new());
        window.draw(Vec::new());
        let held = head(&window);
        assert!(held.x < from.x - 0.5, "it follows the pointer: {held:?}");

        window.press(to, false);
        window.draw(Vec::new());
        assert_eq!(window.app.seeking, None);
        let Ok(Command::Seek(position)) = commands.try_recv() else {
            panic!("the song goes on from where it was let go");
        };
        assert!((position.as_secs_f32() - held_at).abs() < 0.01);
        window.settle();
        let after = head(&window);
        assert!(
            (after.x - held.x).abs() < 0.5,
            "{held:?} {after:?} {from:?}"
        );

        // Further than the label is the end of the song, and no further.
        let from = head(&window);
        let to = window.drag_from(from, from - vec2(600.0, 0.0));
        window.press(to, false);
        window.draw(Vec::new());
        let Ok(Command::Seek(position)) = commands.try_recv() else {
            panic!("it was let go");
        };
        assert!(position.as_secs_f32() <= 200.0, "{position:?}");

        window.app.settings.shows_pickup = false;
        window.settle();
        let head = window.context.read_response(Id::unique("pickup"));
        assert!(head.is_none(), "without the pickup the record is as before");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_click_on_the_length_of_a_song_shows_the_time_left() {
        let root = std::env::temp_dir().join(format!("riddim-left-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        window.app.show_at_once(
            Track {
                duration_ms: 200_900,
                ..Track::default()
            },
            None,
        );
        window.app.playback.as_mut().unwrap().clock.playing = false;
        window.settle();
        let length = window.find("3:20").unwrap();
        let timeline = window.drawn_like(|size| size.x > 200.0 && (10.0..26.0).contains(&size.y));
        let timeline = *timeline.last().unwrap();
        window.click(timeline.lerp_inside(vec2(0.25, 0.5)));
        window.draw(Vec::new());
        let Ok(Command::Seek(position)) = commands.try_recv() else {
            panic!("a click on the timeline seeks");
        };
        assert_eq!(position.as_secs(), 50);
        assert!(window.find("0:50").is_some());

        window.click(length);
        window.draw(Vec::new());
        assert!(window.find("-2:30").is_some() && window.find("3:20").is_none());
        let after = window.drawn_like(|size| size.x > 200.0 && (10.0..26.0).contains(&size.y));
        assert_eq!(after.last(), Some(&timeline), "it does not move");
        assert!(Window::open(&store).app.settings.shows_time_left);
        window.click(length);
        window.draw(Vec::new());
        assert!(window.find("3:20").is_some());
        assert!(commands.try_recv().is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_time_left_never_gets_below_zero() {
        let seconds = Duration::from_secs;
        assert_eq!(time_left(seconds(200), seconds(55)), "-2:25");
        assert_eq!(time_left(seconds(200), seconds(200)), "-0:00");
        assert_eq!(time_left(seconds(200), seconds(201)), "-0:00");
        assert_eq!(time_left(seconds(6000), seconds(0)), "-1:40:00");
    }

    #[test]
    fn a_compact_list_does_not_fetch_covers() {
        let root = std::env::temp_dir().join(format!("riddim-compact-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = Track {
            uri: "song".into(),
            cover: Some("small".into()),
            ..Track::default()
        };
        store.write("list", &[song]).unwrap();
        for is_compact in [true, false] {
            let mut window = Window::open(&store);
            window.app.settings.compact = is_compact;
            let (mut asked, _events) = listen(&mut window.app);
            window.app.open(Page::Songs(List {
                uri: "list".into(),
                name: "List".into(),
            }));
            window.settle();
            let is_fetched = std::iter::from_fn(|| asked.try_recv().ok())
                .any(|request| matches!(request, Request::Cover(_, Some(_))));
            assert_eq!(is_fetched, !is_compact);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_size_set_with_the_keyboard_is_remembered_too() {
        let root = std::env::temp_dir().join(format!("riddim-size-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        for size in [1.2, 0.9] {
            window.context.set_zoom_factor(size);
            window.draw(Vec::new());
            let context = window.context.clone();
            window.app.follow_size(&context);
            let mut reopened = Window::open(&store);
            let context = reopened.context.clone();
            reopened.app.follow_size(&context);
            assert_eq!(reopened.app.settings.size, size);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn songs_are_queued_moved_and_removed_with_the_mouse() {
        let root = std::env::temp_dir().join(format!("riddim-queue-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = |uri: &str| Track {
            uri: uri.into(),
            title: uri.into(),
            ..Track::default()
        };
        store
            .write(LIKED_SONGS, &[song("one"), song("two")])
            .unwrap();
        let mut window = Window::open(&store);
        let (_requests, mut commands, events) = listen_to_all(&mut window.app);
        let mut told = move || -> Vec<String> {
            let name = |id: Option<u64>| id.map_or("the end".into(), |id| id.to_string());
            std::iter::from_fn(|| commands.try_recv().ok())
                .map(|command| match command {
                    Command::PlayNext(song) => format!("{} next", song.uri),
                    Command::AddToQueue { song, before } => {
                        format!("{} before {}", song.uri, name(before))
                    }
                    Command::MoveQueued { id, before } => format!("{id} before {}", name(before)),
                    Command::RemoveQueued(id) => format!("remove {id}"),
                    Command::ClearQueue => "clear".into(),
                    Command::PlayQueued(id) => format!("play {id}"),
                    Command::PlayInList { place, uri } => format!("play {uri} at {place}"),
                    _ => "something else".into(),
                })
                .collect()
        };

        let queue = QUEUE_BUTTON;
        for (entry, expected) in [
            ("Play next", "two next"),
            ("Add to queue", "two before the end"),
        ] {
            let row = window.find("two").unwrap();
            window.click_with(PointerButton::Secondary, row);
            window.draw(Vec::new());
            let entry = window.find(entry).unwrap();
            window.click(entry);
            assert_eq!(told(), [expected]);
        }
        let row = window.drag_to("one", queue);
        window.press(row, false);
        assert_eq!(told(), ["one before the end"]);

        window.click(queue);
        window.settle();
        assert!(window.app.drawer.shows(Contents::Queue));
        window.click(queue);
        window.settle();
        assert!(!window.app.drawer.is_open(), "pressed again");
        window.click(queue);
        window.settle();

        let queued = [(7, "x"), (8, "y"), (9, "z")].map(|(id, uri)| Queued {
            id,
            song: song(uri),
        });
        let list = [Upcoming {
            place: 3,
            song: song("later"),
        }];
        let up_next = UpNext {
            queued: queued.to_vec(),
            list: list.to_vec(),
            source: None,
            follows: false,
        };
        events.send(Event::UpNext(up_next)).unwrap();
        window.settle();
        for (dragged, target, below, expected) in [
            ("z", "x", -8.0, "9 before 7"),
            ("x", "y", 18.0, "7 before 9"),
            ("x", "z", 18.0, "7 before the end"),
            ("later", "y", -8.0, "later before 8"),
        ] {
            let drop = window.drag_beside(dragged, target, below);
            window.press(drop, false);
            assert_eq!(told(), [expected]);
            window.draw(Vec::new());
        }

        let y = window.find("y").unwrap().y;
        let remove = window.drawn(Vec2::splat(27.0));
        let remove = remove.iter().find(|area| area.y_range().contains(y));
        window.click(remove.unwrap().center());
        assert_eq!(told(), ["remove 8"]);
        for (name, expected) in [("y", "play 8"), ("later", "play later at 3")] {
            // Long enough for the clicks before not to count.
            window.settle();
            let row = window.find(name).unwrap();
            window.click(row);
            window.click(row);
            assert_eq!(told(), [expected]);
            assert_eq!(window.app.playback.as_ref().unwrap().track.uri, name);
            window.draw(Vec::new());
        }
        window.settle();
        let row = window.find("y").unwrap();
        window.click(pos2(610.0, row.y + 8.0));
        assert_eq!(told(), ["play 8"], "one click on the cover");
        window.settle();
        let clear = window.drawn(Vec2::splat(31.0))[0];
        window.click(clear.center());
        assert_eq!(told(), ["clear"]);
        fs::remove_dir_all(root).unwrap();
    }

    /// The queue page with five queued songs, ids 7 to 11, and one of the list.
    fn show_queue(window: &mut Window, events: &std::sync::mpsc::Sender<Event>, follows: bool) {
        let song = |uri: &str| Track {
            title: format!("Queued {uri}"),
            ..named(uri)
        };
        let queued = [(7, "a"), (8, "b"), (9, "c"), (10, "d"), (11, "e")];
        let up_next = UpNext {
            queued: queued
                .map(|(id, uri)| Queued {
                    id,
                    song: song(uri),
                })
                .to_vec(),
            list: vec![Upcoming {
                place: 3,
                song: song("later"),
            }],
            source: None,
            follows,
        };
        events.send(Event::UpNext(up_next)).unwrap();
        window.app.drawer.open(Contents::Queue);
        window.settle();
    }

    fn click_holding(window: &mut Window, text: &str, held: Modifiers) {
        window.draw(vec![Input::ModifiersChanged(held)]);
        let place = window.find(text).unwrap();
        window.click(place);
        window.draw(vec![Input::ModifiersChanged(Modifiers::NONE)]);
    }

    /// The x at the end of the row with this text.
    fn remove_button(window: &Window, text: &str) -> Pos2 {
        let row = window.find(text).unwrap().y;
        let buttons = window.drawn(Vec2::splat(27.0));
        let button = buttons.iter().find(|area| area.y_range().contains(row));
        button.unwrap().center()
    }

    /// What was done to the queue, with the ids of several in their order.
    fn queue_changes(commands: &mut UnboundedReceiver<Command>) -> Vec<String> {
        let name = |id: Option<u64>| id.map_or("the end".into(), |id| id.to_string());
        let names = |ids: Vec<u64>| ids.iter().map(u64::to_string).collect::<Vec<_>>().join(" ");
        std::iter::from_fn(|| commands.try_recv().ok())
            .map(|command| match command {
                Command::MoveQueued { id, before } => format!("{id} before {}", name(before)),
                Command::RemoveQueued(id) => format!("remove {id}"),
                Command::MoveSeveralQueued { ids, before } => {
                    format!("{} before {}", names(ids), name(before))
                }
                Command::RemoveSeveralQueued(ids) => format!("remove {}", names(ids)),
                Command::AddToQueue { song, .. } => format!("queue {}", song.uri),
                Command::PlayQueued(id) => format!("play {id}"),
                _ => "something else".into(),
            })
            .collect()
    }

    #[test]
    fn several_queued_songs_are_picked_as_on_a_page() {
        let (store, mut window) = with_playlists("queue-pick");
        let (_requests, _commands, events) = listen_to_all(&mut window.app);
        show_queue(&mut window, &events, false);

        click_holding(&mut window, "Queued b", Modifiers::NONE);
        assert_eq!(window.app.picked_queued(), [8]);
        click_holding(&mut window, "Queued d", Modifiers::SHIFT);
        assert_eq!(window.app.picked_queued(), [8, 9, 10], "all up to it");
        click_holding(&mut window, "Queued e", Modifiers::COMMAND);
        assert_eq!(window.app.picked_queued(), [8, 9, 10, 11]);
        click_holding(&mut window, "Queued c", Modifiers::COMMAND);
        assert_eq!(window.app.picked_queued(), [8, 10, 11], "taken out again");
        let painted = ["a", "b", "c", "d", "e"]
            .map(|song| window.is_painted_selected(&format!("Queued {song}")));
        assert_eq!(painted, [false, true, false, true, true]);

        click_holding(&mut window, "Queued a", Modifiers::SHIFT);
        assert_eq!(window.app.picked_queued(), [7, 8, 9], "from the last one");
        click_holding(&mut window, "Queued b", Modifiers::NONE);
        let only_b = "a click on one leaves only that one";
        assert_eq!(window.app.picked_queued(), [8], "{only_b}");
        click_holding(&mut window, "Queued a", Modifiers::NONE);
        assert_eq!(
            window.app.picked_queued(),
            [7],
            "another one takes its place"
        );

        // Only songs that were queued can be moved and removed, so only they
        // are picked.
        click_holding(&mut window, "Queued e", Modifiers::COMMAND);
        click_holding(&mut window, "Queued later", Modifiers::COMMAND);
        assert_eq!(window.app.picked_queued(), [7, 11]);
        click_holding(&mut window, "Queued later", Modifiers::SHIFT);
        assert_eq!(window.app.picked_queued(), [7, 11]);
        assert!(!window.is_painted_selected("Queued later"));
        click_holding(&mut window, "Queued later", Modifiers::NONE);
        assert!(window.app.picked_queued().is_empty(), "as beside the songs");

        // A song that has played or was removed is no longer picked.
        click_holding(&mut window, "Queued a", Modifiers::NONE);
        click_holding(&mut window, "Queued b", Modifiers::COMMAND);
        window.app.up_next.queued.remove(0);
        window.settle();
        assert_eq!(window.app.picked_queued(), [8]);
        click_holding(&mut window, "Queued c", Modifiers::SHIFT);
        assert_eq!(window.app.picked_queued(), [8, 9]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn picked_queued_songs_are_moved_and_removed_together() {
        let (store, mut window) = with_playlists("queue-several");
        window.app.collection.set_playlists(vec![Playlist {
            uri: "mine".into(),
            name: "Mine".into(),
            editable: true,
            ..Playlist::default()
        }]);
        let (mut asked, mut commands, events) = listen_to_all(&mut window.app);
        show_queue(&mut window, &events, false);
        click_holding(&mut window, "Queued b", Modifiers::NONE);
        click_holding(&mut window, "Queued d", Modifiers::COMMAND);
        click_holding(&mut window, "Queued e", Modifiers::COMMAND);

        let drop = window.drag_beside("Queued d", "Queued a", -8.0);
        let dragged = DragAndDrop::payload::<DraggedSong>(&window.context).unwrap();
        let uris = |songs: Vec<Track>| songs.into_iter().map(|song| song.uri).collect::<String>();
        assert_eq!(uris(dragged.songs()), "bde", "in the order they are shown");
        let load = window.app.collection.dragged(&window.context);
        assert!(
            matches!(load, Some(Load::Items(items)) if items.len() == 3),
            "the copy at the pointer counts them"
        );
        window.press(drop, false);
        assert_eq!(queue_changes(&mut commands), ["8 10 11 before 7"]);
        window.draw(Vec::new());
        assert_eq!(window.app.picked_queued(), [8, 10, 11], "they stay picked");

        let drop = window.drag_beside("Queued b", "Queued d", -8.0);
        window.press(drop, false);
        let onto_itself = "the queue finds the next one that stays";
        assert_eq!(
            queue_changes(&mut commands),
            ["8 10 11 before 10"],
            "{onto_itself}"
        );
        window.draw(Vec::new());
        let drop = window.drag_beside("Queued e", "Queued e", 18.0);
        window.press(drop, false);
        assert_eq!(queue_changes(&mut commands), ["8 10 11 before the end"]);
        window.draw(Vec::new());
        let drop = window.drag_to("Queued d", QUEUE_BUTTON);
        window.press(drop, false);
        assert_eq!(queue_changes(&mut commands), ["8 10 11 before the end"]);
        window.draw(Vec::new());

        // Into a playlist they go as from a page.
        let mine = window.drag("Queued d", "Mine");
        window.press(mine, false);
        window.draw(Vec::new());
        assert_eq!(added(&mut asked), [("mine".to_owned(), "b d e".to_owned())]);
        assert!(queue_changes(&mut commands).is_empty());
        assert!(window.app.drawer.shows(Contents::Queue));
        window.settle();

        let remove = remove_button(&window, "Queued a");
        window.click(remove);
        assert_eq!(queue_changes(&mut commands), ["remove 7"], "not among them");
        assert_eq!(window.app.picked_queued(), [8, 10, 11]);
        let remove = remove_button(&window, "Queued d");
        window.click(remove);
        assert_eq!(queue_changes(&mut commands), ["remove 8 10 11"]);

        // What the menu does is done to all of them too.
        let row = window.find("Queued d").unwrap();
        window.click_with(PointerButton::Secondary, row);
        window.draw(Vec::new());
        window.click(window.find("Add to queue").unwrap());
        assert_eq!(
            queue_changes(&mut commands),
            ["queue b", "queue d", "queue e"]
        );
        assert_eq!(window.app.picked_queued(), [8, 10, 11]);
        // Playing is for the one that was clicked.
        window.settle();
        window.click(row);
        window.click(row);
        assert_eq!(queue_changes(&mut commands), ["play 10"]);
        assert_eq!(window.app.picked_queued(), [10]);
        window.settle();

        // One that is not among them is dragged alone, and is the one picked.
        let drop = window.drag_beside("Queued c", "Queued a", -8.0);
        window.press(drop, false);
        assert_eq!(queue_changes(&mut commands), ["9 before 7"]);
        window.draw(Vec::new());
        assert_eq!(window.app.picked_queued(), [9]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn nothing_is_picked_in_a_queue_that_cannot_be_changed() {
        let (store, mut window) = with_playlists("queue-follows");
        let (_requests, _commands, events) = listen_to_all(&mut window.app);
        show_queue(&mut window, &events, false);
        click_holding(&mut window, "Queued b", Modifiers::NONE);
        click_holding(&mut window, "Queued c", Modifiers::COMMAND);
        assert_eq!(window.app.picked_queued(), [8, 9]);

        show_queue(&mut window, &events, true);
        assert!(
            window.app.picked_queued().is_empty(),
            "another device chose"
        );
        for held in [Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT] {
            click_holding(&mut window, "Queued b", Modifiers::NONE);
            click_holding(&mut window, "Queued d", held);
            assert!(window.app.picked_queued().is_empty());
            assert!(!window.is_painted_selected("Queued d"));
        }
        show_queue(&mut window, &events, false);
        assert!(window.app.picked_queued().is_empty(), "nothing was kept");
        click_holding(&mut window, "Queued b", Modifiers::NONE);
        assert_eq!(window.app.picked_queued(), [8], "it is ours again");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn what_is_picked_in_the_queue_is_dropped_like_on_a_page() {
        let (store, mut window) = with_playlists("queue-drop");
        let (_requests, _commands, events) = listen_to_all(&mut window.app);
        show_queue(&mut window, &events, false);
        let pick_two = |window: &mut Window| {
            click_holding(window, "Queued b", Modifiers::NONE);
            click_holding(window, "Queued c", Modifiers::COMMAND);
            assert_eq!(window.app.picked_queued(), [8, 9]);
        };

        pick_two(&mut window);
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        window.draw(Vec::new());
        assert!(window.app.picked_queued().is_empty(), "Escape drops them");
        assert!(window.app.drawer.shows(Contents::Queue), "and only that");
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!window.app.drawer.is_open(), "the next one closes it");
        window.app.drawer.open(Contents::Queue);
        window.settle();

        pick_two(&mut window);
        let below = window.find("Queued later").unwrap() + vec2(0.0, 90.0);
        // Past the button that clears the queue.
        let name = window.find("Queue").unwrap() + vec2(150.0, 0.0);
        for (beside, place) in [(below, "below the songs"), (name, "beside the name")] {
            pick_two(&mut window);
            window.click(beside);
            assert!(window.app.picked_queued().is_empty(), "{place}");
            assert!(window.app.drawer.shows(Contents::Queue), "{place}");
        }

        // A click that takes a menu away is not one beside the songs.
        pick_two(&mut window);
        let row = window.find("Queued c").unwrap();
        window.click_with(PointerButton::Secondary, row);
        window.draw(Vec::new());
        assert!(window.find("Add to queue").is_some());
        assert_eq!(window.app.picked_queued(), [8, 9], "the menu is for both");
        window.click(below);
        window.draw(Vec::new());
        assert_eq!(window.find("Add to queue"), None);
        assert_eq!(window.app.picked_queued(), [8, 9]);
        // Nor is the end of a drag.
        let from = window.find("Queued b").unwrap();
        window.drag_from(from, below);
        window.press(below, false);
        window.draw(Vec::new());
        assert_eq!(window.app.picked_queued(), [8, 9]);

        pick_two(&mut window);
        window.click(QUEUE_BUTTON);
        window.settle();
        assert!(!window.app.drawer.is_open());
        window.click(QUEUE_BUTTON);
        window.settle();
        assert!(
            window.app.picked_queued().is_empty(),
            "closing it drops them"
        );
        pick_two(&mut window);
        window.app.drawer.open(Contents::Options);
        window.settle();
        window.app.drawer.open(Contents::Queue);
        window.settle();
        assert!(window.app.picked_queued().is_empty(), "so do the options");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn songs_are_picked_on_the_page_or_in_the_queue_but_not_both() {
        let (store, mut window) = with_playlists("queue-or-page");
        let (_requests, _commands, events) = listen_to_all(&mut window.app);
        window.click(window.find("One").unwrap());
        window.settle();
        click_holding(&mut window, "b", Modifiers::NONE);
        click_holding(&mut window, "c", Modifiers::COMMAND);
        assert_eq!(window.app.picked.len(), 2);

        show_queue(&mut window, &events, false);
        assert_eq!(
            window.app.picked.len(),
            2,
            "opening the queue picks nothing"
        );
        click_holding(&mut window, "Queued b", Modifiers::NONE);
        assert_eq!(window.app.picked_queued(), [8]);
        assert_eq!(window.app.picked.len(), 0, "the queue took over");
        assert!(!window.is_painted_selected("d"));

        window.app.pick_song(3, Pick::Only, None);
        window.draw(Vec::new());
        assert!(window.app.picked_queued().is_empty(), "and back");
        assert_eq!(window.app.picked.len(), 1);

        // Nor are playlists picked along with queued songs.
        click_holding(&mut window, "Queued b", Modifiers::NONE);
        click_holding(&mut window, "Queued c", Modifiers::COMMAND);
        let shown = vec!["one".to_owned(), "two".to_owned()];
        for uri in ["one", "two"] {
            let pick = Click::Pick {
                uri: uri.into(),
                pick: Pick::Toggle,
                shown: shown.clone(),
            };
            window.app.collection.obey(pick).unwrap();
        }
        window.draw(Vec::new());
        assert!(window.app.collection.has_several_picked());
        assert!(
            window.app.picked_queued().is_empty(),
            "the playlists took over"
        );
        click_holding(&mut window, "Queued c", Modifiers::COMMAND);
        assert_eq!(window.app.picked_queued(), [9]);
        assert!(!window.app.collection.has_several_picked(), "and back");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_click_beside_the_songs_of_a_page_drops_what_is_picked() {
        let (store, mut window) = with_playlists("beside-songs");
        let (_requests, _commands, _events) = listen_to_all(&mut window.app);
        window.click(window.find("One").unwrap());
        window.settle();
        let pick_two = |window: &mut Window| {
            click_holding(window, "b", Modifiers::NONE);
            click_holding(window, "d", Modifiers::COMMAND);
            assert_eq!(window.app.picked.len(), 2);
        };
        let below = window.find("f").unwrap() + vec2(0.0, 120.0);

        pick_two(&mut window);
        window.click(below);
        assert_eq!(window.app.picked.len(), 0, "below the last song");
        assert_eq!(window.app.selected, None);
        assert!(!window.is_painted_selected("d"));
        click_holding(&mut window, "c", Modifiers::NONE);
        window.click(below);
        assert_eq!(window.app.picked.len(), 0, "one alone as well");

        // On a song it is as before, and the side panel is not the page.
        pick_two(&mut window);
        click_holding(&mut window, "f", Modifiers::COMMAND);
        assert_eq!(window.app.picked.len(), 3);
        let side_panel = window.find("Two").unwrap() + vec2(0.0, 200.0);
        window.click(side_panel);
        assert_eq!(window.app.picked.len(), 3);

        // A click that takes a menu away is not one beside the songs, nor is
        // the end of a drag.
        let row = window.find("d").unwrap();
        window.click_with(PointerButton::Secondary, row);
        window.draw(Vec::new());
        assert!(window.find("Add to queue").is_some());
        window.click(below);
        window.draw(Vec::new());
        assert_eq!(window.find("Add to queue"), None);
        assert_eq!(window.app.picked.len(), 3);
        window.drag_from(row, below);
        window.press(below, false);
        window.draw(Vec::new());
        assert_eq!(window.app.picked.len(), 3);
        window.click_with(PointerButton::Secondary, below);
        assert_eq!(window.app.picked.len(), 3, "only the left button");

        window.click(below);
        assert_eq!(window.app.picked.len(), 0);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_click_beside_the_drawer_only_closes_it() {
        let (store, mut window) = with_playlists("drawer-closes");
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        let one = window.find("One").unwrap();
        let song = window.find("l").unwrap();
        for beside in [one, song, cover_beside(song)] {
            window.app.drawer.open(Contents::Queue);
            window.settle();
            window.click(beside);
            assert!(!window.app.drawer.is_open());
            // As the second half of a double click.
            window.press(song, true);
            window.press(song, false);
            window.settle();
            assert!(window.app.page.shows(LIKED_SONGS), "nothing else opens");
            assert!(played(&mut commands).is_empty(), "nothing plays");
        }
        window.click(one);
        assert!(window.app.page.shows("one"), "it can be clicked again");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn songs_are_dragged_from_the_page_into_the_drawer() {
        let (store, mut window) = with_playlists("drawer-drag");
        let (_requests, mut commands, _events) = listen_to_all(&mut window.app);
        window.app.drawer.open(Contents::Queue);
        window.settle();
        let song = window.find("l").unwrap();
        let slot = pos2(900.0, 115.0);
        window.drag_from(song, slot);
        window.press(slot, false);
        let added = commands.try_recv();
        assert!(matches!(added, Ok(Command::AddToQueue { song, before: None }) if song.uri == "l"));
        assert!(window.app.drawer.is_open(), "for the next one");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn nothing_beside_the_drawer_reacts_to_the_pointer() {
        let (store, mut window) = with_playlists("drawer-hover");
        let song = window.find("l").unwrap();
        let one = window.find("One").unwrap();
        let reacts = |window: &mut Window, place: Pos2| {
            window.draw(vec![Input::PointerMoved(place)]);
            window.draw(Vec::new());
            let layer = egui::LayerId::background();
            window.context.viewport(|viewport| {
                let widgets = &viewport.prev_pass.widgets;
                let ids = widgets.get_layer(layer).map(|widget| widget.id);
                let pointed_at = &viewport.interact_widgets;
                ids.filter(|id| {
                    pointed_at.contains_pointer.contains(id) || pointed_at.hovered.contains(id)
                })
                .count()
            })
        };
        assert!(reacts(&mut window, song) > 0);
        window.app.drawer.open(Contents::Queue);
        window.settle();
        for place in [song, one, pos2(420.0, 63.0)] {
            assert_eq!(reacts(&mut window, place), 0);
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn both_panels_are_resized_at_their_edge_and_stay_so() {
        let (store, mut window) = with_playlists("panel-widths");
        let drag = |window: &mut Window, from: f32, to: f32| {
            window.drag_from(pos2(from, 400.0), pos2(to, 400.0));
            window.press(pos2(to, 400.0), false);
            window.settle();
        };
        let title = window.find("l").unwrap();
        drag(&mut window, SIDEBAR_WIDTH, 330.0);
        assert_eq!(window.app.settings.sidebar_width, 330.0);
        assert_eq!(window.find("l").unwrap().x, title.x + 60.0);
        drag(&mut window, 330.0, 20.0);
        assert_eq!(window.app.settings.sidebar_width, 200.0, "not narrower");

        window.app.drawer.open(Contents::Queue);
        window.settle();
        let edge = 1100.0 - window.app.settings.drawer_width;
        drag(&mut window, edge, 500.0);
        assert_eq!(window.app.settings.drawer_width, 600.0);
        assert!(window.app.drawer.is_open());
        drag(&mut window, 500.0, 1050.0);
        assert_eq!(window.app.settings.drawer_width, 480.0, "not narrower");

        let settings = Window::open(&store).app.settings;
        assert_eq!(
            (settings.sidebar_width, settings.drawer_width),
            (200.0, 480.0)
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn escape_and_other_pages_close_the_drawer() {
        let (store, mut window) = with_playlists("drawer-escape");
        let escape = || Input::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let opened = |window: &mut Window| {
            window.app.drawer.open(Contents::Options);
            window.settle();
        };
        opened(&mut window);
        window.draw(vec![escape()]);
        assert!(!window.app.drawer.is_open());

        opened(&mut window);
        let theme = window.find("Catppuccin").or(window.find("Dark")).unwrap();
        window.click(theme);
        window.draw(Vec::new());
        window.draw(vec![escape()]);
        assert!(window.app.drawer.is_open(), "only the menu closes");
        window.settle();
        window.draw(vec![escape()]);
        assert!(!window.app.drawer.is_open());

        opened(&mut window);
        window.click_with(PointerButton::Extra1, pos2(400.0, 300.0));
        assert!(!window.app.drawer.is_open(), "the button for back");
        opened(&mut window);
        window.app.open(Page::Home);
        assert!(!window.app.drawer.is_open());
        fs::remove_dir_all(store.root()).unwrap();
    }

    /// To the left of the options, in the top right corner.
    const QUEUE_BUTTON: Pos2 = pos2(1008.0, 63.0);
    const LYRICS_BUTTON: Pos2 = pos2(966.0, 63.0);

    #[test]
    fn the_lyrics_follow_the_song_and_a_click_on_a_line_goes_there() {
        let (store, mut window) = with_playlists("lyrics");
        let (mut asked, mut commands, events) = listen_to_all(&mut window.app);
        let lyrics_asked = |asked: &mut UnboundedReceiver<Request>| {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::Lyrics(song) => Some(song),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let answer = |song: &str, lyrics| {
            let song = song.to_owned();
            events.send(Event::Lyrics { song, lyrics }).unwrap();
        };
        window.settle();
        window.click(LYRICS_BUTTON);
        window.settle();
        assert!(window.find("Nothing is playing").is_some());

        let play = |window: &mut Window, song: &str, seconds: u64| {
            window.app.show_at_once(named(song), None);
            let clock = &mut window.app.playback.as_mut().unwrap().clock;
            clock.playing = false;
            clock.position = Duration::from_secs(seconds);
            window.settle();
        };
        play(&mut window, "l", 0);
        assert_eq!(lyrics_asked(&mut asked), ["l"], "once");
        let lines = (1..=60).map(|number| Line {
            start: Duration::from_secs(10 * number),
            words: format!("line {number}"),
        });
        let lyrics = Lyrics {
            lines: lines.collect(),
            is_timed: true,
            provider: "Someone".into(),
        };
        answer("another", Ok(Some(lyrics.clone())));
        window.settle();
        assert_eq!(window.find("line 1"), None, "of another song");
        answer("l", Ok(Some(lyrics)));
        window.settle();
        assert!(window.find("line 1").is_some());
        assert_eq!(window.find("line 30"), None);

        play(&mut window, "l", 305);
        let middle = window.find("line 30").unwrap().y;
        assert!((250.0..450.0).contains(&middle), "{middle}");
        let below = window.find("line 31").unwrap().y - middle;
        let above = middle - window.find("line 29").unwrap().y;
        assert!((above - below).abs() < 1.0, "the sung one takes no room");
        let left = |window: &Window, line: &str| window.find(line).unwrap().x;
        // The middle of longer words is further right.
        assert!(left(&window, "line 30") > left(&window, "line 31") + 5.0);
        play(&mut window, "l", 315);
        assert!(left(&window, "line 31") > left(&window, "line 30") + 5.0);
        play(&mut window, "l", 305);
        play(&mut window, "l", 9999);
        assert!(window.find("line 60").unwrap().y < 450.0);
        play(&mut window, "l", 305);

        window.scroll(-200.0);
        let lower = window.find("line 33").unwrap();
        assert!(lower.y < middle, "it stays where the user has scrolled to");
        while commands.try_recv().is_ok() {}
        window.click(lower);
        let Ok(Command::Seek(position)) = commands.try_recv() else {
            panic!("it did not go there");
        };
        assert_eq!(position.as_secs(), 330);
        window.settle();
        let place = window.find("line 33").unwrap().y;
        assert!((place - middle).abs() < 2.0, "it follows again");

        play(&mut window, "m", 0);
        assert_eq!(window.find("line 1"), None);
        assert_eq!(lyrics_asked(&mut asked), ["m"]);
        answer("m", Ok(None));
        window.settle();
        let none = "Spotify has no lyrics for this song";
        assert!(window.find(none).is_some());

        play(&mut window, "n", 0);
        answer("n", Err(anyhow::anyhow!("offline")));
        window.settle();
        assert!(window.find("The lyrics could not be loaded").is_some());
        window.click(LYRICS_BUTTON);
        window.settle();
        assert_eq!(window.app.current(), LIKED_SONGS, "pressed again");
        lyrics_asked(&mut asked);
        window.click(LYRICS_BUTTON);
        window.settle();
        assert_eq!(lyrics_asked(&mut asked), ["n"], "another try");
        fs::remove_dir_all(store.root()).unwrap();
    }

    fn added(asked: &mut UnboundedReceiver<Request>) -> Vec<(String, String)> {
        std::iter::from_fn(|| asked.try_recv().ok())
            .filter_map(|request| match request {
                Request::AddSongs { playlist, songs } => Some((playlist, songs.join(" "))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_song_is_dragged_into_a_playlist_which_shakes_if_it_has_it() {
        let root = std::env::temp_dir().join(format!("riddim-drag-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = Track {
            uri: "song".into(),
            title: "Blue".into(),
            ..Track::default()
        };
        store.write(LIKED_SONGS, &[song]).unwrap();
        let playlist = |uri: &str, editable| Playlist {
            uri: uri.into(),
            name: uri.into(),
            editable,
            ..Playlist::default()
        };
        let mut window = Window::open(&store);
        let collection = &mut window.app.collection;
        collection.set_playlists(vec![
            playlist("mine", true),
            playlist("theirs", false),
            playlist("hidden", true),
        ]);
        let holding = vec!["hidden".to_owned()];
        collection.obey(Click::CreateFolder { holding }).unwrap();
        collection.finish_naming().unwrap();
        let (mut asked, events) = listen(&mut window.app);
        window.draw(Vec::new());

        let mine = window.drag("Blue", "mine");
        assert!(added(&mut asked).is_empty(), "not before the button is up");
        window.press(mine, false);
        let expected = |playlist: &str| vec![(playlist.to_owned(), "song".to_owned())];
        assert_eq!(added(&mut asked), expected("mine"));

        let theirs = window.drag("Blue", "theirs");
        window.press(theirs, false);
        assert!(added(&mut asked).is_empty());

        assert_eq!(window.find("hidden"), None);
        window.drag("Blue", "New folder");
        std::thread::sleep(Duration::from_millis(350));
        window.settle();
        let hidden = window.find("hidden").expect("the folder unfolds");
        window.draw(vec![Input::PointerMoved(hidden)]);
        window.press(hidden, false);
        assert_eq!(added(&mut asked), expected("hidden"));

        std::thread::sleep(Duration::from_millis(1600));
        window.settle();
        assert_eq!(window.find("hidden"), None, "it folds again");
        let arrow = pos2(19.0, window.find("New folder").unwrap().y);
        window.click(arrow);
        window.settle();
        let hidden = window.drag("Blue", "hidden");
        window.press(hidden, false);
        assert_eq!(added(&mut asked), expected("hidden"));
        window.click(arrow);
        window.settle();
        assert_eq!(window.find("hidden"), None);
        assert!(matches!(window.app.page, Page::Songs(_)));

        let still = window.find("mine").unwrap();
        events.send(Event::Refused("mine".into())).unwrap();
        window.draw(Vec::new());
        std::thread::sleep(Duration::from_millis(30));
        window.draw(Vec::new());
        assert_ne!(window.find("mine").unwrap().x, still.x, "it shakes");
        assert_eq!(window.find("theirs").unwrap().x, theirs.x);
        std::thread::sleep(Duration::from_millis(500));
        window.draw(Vec::new());
        assert_eq!(window.find("mine").unwrap().x, still.x);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_playlist_refuses_at_once_only_what_its_saved_songs_all_have() {
        let root = std::env::temp_dir().join(format!("riddim-has-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, _events) = listen(&mut window.app);
        let file = |playlist: &str| root.join("lists").join(format!("{playlist}.json"));
        let mut refuses = |playlist: &str, songs: &[&str]| -> bool {
            let songs: Vec<String> = songs.iter().map(|song| (*song).to_owned()).collect();
            let context = window.context.clone();
            window
                .app
                .add_songs(&context, playlist.to_owned(), songs.clone());
            let expected = vec![(playlist.to_owned(), songs.join(" "))];
            assert_eq!(added(&mut asked), expected, "Spotify is always asked");
            window.app.refused_early.contains(playlist)
        };

        let whole = Track {
            links: Some(Links::default()),
            cover: Some("cover".into()),
            ..named("b")
        };
        let saved = [named("a"), whole, named("a"), named("東 \"京\"")];
        store.write("mine", &saved).unwrap();
        assert!(refuses("mine", &["a"]), "it is there, even twice");
        assert!(refuses("mine", &["b", "a", "b"]));
        assert!(refuses("mine", &["東 \"京\""]));
        assert!(!refuses("mine", &["a", "new"]), "one of them is new");
        assert!(!refuses("mine", &["A"]), "only the same URI");
        assert!(!refuses("mine", &[""]));
        assert!(!refuses("mine", &["title"]), "nothing but the URI counts");

        store.write("empty", &Vec::<Track>::new()).unwrap();
        assert!(!refuses("empty", &["a"]));
        assert!(!refuses("unsaved", &["a"]));
        for damaged in [
            &b"[{\"uri\":\"a\",\"title\":\"cut off"[..],
            b"",
            b"{\"uri\":\"a\"}",
            b"[{\"title\":\"a\"}]",
            b"[{\"uri\":7}]",
            b"[\"a\"]",
            b"\xff\xfe",
        ] {
            fs::write(file("damaged"), damaged).unwrap();
            assert!(!refuses("damaged", &["a"]), "{damaged:?}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folders_and_what_is_in_them_are_dragged_into_order() {
        let root = std::env::temp_dir().join(format!("riddim-order-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let collection = &mut window.app.collection;
        let playlists = ["a", "b", "c", "d"].map(|name| Playlist {
            uri: name.into(),
            name: name.into(),
            ..Playlist::default()
        });
        collection.set_playlists(playlists.to_vec());
        for (name, items) in [("Rock", ["a", "b"]), ("Jazz", ["c", "d"])] {
            let holding = items.map(String::from).to_vec();
            collection.obey(Click::CreateFolder { holding }).unwrap();
            let naming = collection.naming.as_mut().unwrap();
            naming.text = name.into();
            let folder = naming.folder.clone();
            collection.finish_naming().unwrap();
            collection.obey(Click::OpenOrClose(folder)).unwrap();
        }
        let order = |window: &mut Window| {
            window.settle();
            let mut rows = ["Rock", "Jazz", "a", "b", "c", "d"]
                .map(|name| (window.find(name).unwrap().y, name));
            rows.sort_by(|one, other| one.0.total_cmp(&other.0));
            rows.map(|(_, name)| name).join(" ")
        };
        assert_eq!(order(&mut window), "Rock a b Jazz c d");

        let drops = [
            ("b", "a", -8.0, "Rock b a Jazz c d"),
            ("b", "c", 8.0, "Rock a Jazz c b d"),
            ("Jazz", "Rock", -8.0, "Jazz c b d Rock a"),
            ("Jazz", "a", 8.0, "Rock a Jazz c b d"),
        ];
        for (dragged, target, below, expected) in drops {
            let drop = window.drag_beside(dragged, target, below);
            window.press(drop, false);
            assert_eq!(order(&mut window), expected);
        }
        assert!(matches!(window.app.page, Page::Songs(_)), "no page turned");

        let open = window.find("Jazz").unwrap().y;
        window.click(pos2(19.0, window.find("Rock").unwrap().y));
        let sliding = window.find("Jazz").unwrap().y;
        window.settle();
        let closed = window.find("Jazz").unwrap().y;
        assert!(closed < sliding && sliding <= open, "it slides");
        assert_eq!(window.find("a"), None);

        let rock = window.find("Rock").unwrap();
        window.click(rock);
        assert!(matches!(window.app.page, Page::Folder(_)));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_that_opens_below_the_edge_scrolls_into_view() {
        let root = std::env::temp_dir().join(format!("riddim-view-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let mut window = Window::open(&store);
        let collection = &mut window.app.collection;
        let names: Vec<String> = (0..28).map(|index| format!("list {index}")).collect();
        let playlists = names.iter().map(|name| Playlist {
            uri: name.clone(),
            name: name.clone(),
            ..Playlist::default()
        });
        collection.set_playlists(playlists.collect());
        for (name, items) in [("First", &names[..5]), ("Second", &names[5..])] {
            let holding = items.to_vec();
            collection.obey(Click::CreateFolder { holding }).unwrap();
            collection.naming.as_mut().unwrap().text = name.into();
            collection.finish_naming().unwrap();
        }
        window.settle();
        for folder in ["First", "Second"] {
            let y = window.find(folder).unwrap().y;
            window.click(pos2(19.0, y));
            window.settle();
        }
        let top = window.find("Second").expect("its name stays in view").y;
        assert!(window.find("list 5").unwrap().y > top);
        assert!(window.find("list 9").is_some(), "most of the space is its");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_song_leaves_the_playlist_at_once() {
        let root = std::env::temp_dir().join(format!("riddim-remove-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let songs = ["a", "b", "a", "c"].map(|uri| Track {
            uri: uri.into(),
            ..Track::default()
        });
        store.write(LIKED_SONGS, &songs).unwrap();
        let mut window = Window::open(&store);
        let context = window.context.clone();
        window
            .app
            .obey(&context, &List::liked_songs(), 2, SongClick::Remove);
        assert_eq!(window.songs(), "bc", "every copy goes, as in Spotify");
        fs::remove_dir_all(root).unwrap();
    }

    fn likes(asked: &mut UnboundedReceiver<Request>) -> Vec<(String, bool)> {
        std::iter::from_fn(|| asked.try_recv().ok())
            .filter_map(|request| match request {
                Request::Like { songs, liked } => {
                    let songs: Vec<String> = songs.into_iter().map(|song| song.uri).collect();
                    Some((songs.join(" "), liked))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn songs_are_liked_with_the_heart_and_the_menu() {
        let root = std::env::temp_dir().join(format!("riddim-like-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let liked = ["a", "b", "c"].map(named);
        store.write(LIKED_SONGS, &liked).unwrap();
        store.write("list", &["b", "x"].map(named)).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, events) = listen(&mut window.app);
        let heart = |window: &Window, row: usize| {
            window.drawn(vec2(columns::HEART_WIDTH, COVER_SIZE))[row].center()
        };

        let list = List {
            uri: "list".into(),
            name: "List".into(),
        };
        window.app.open(Page::Songs(list.clone()));
        window.settle();
        let place = heart(&window, 1);
        window.click(place);
        assert_eq!(likes(&mut asked), [("x".to_owned(), true)]);
        assert_eq!(window.songs(), "bx");
        assert!(window.app.playback.is_none());
        window.settle();
        window.click(place);
        assert_eq!(likes(&mut asked), [("x".to_owned(), false)]);

        for (song, entry, liked) in [
            ("b", "Remove from Liked Songs", false),
            ("b", "Add to Liked Songs", true),
        ] {
            window.settle();
            let row = window.find(song).unwrap();
            window.click_with(PointerButton::Secondary, row);
            window.draw(Vec::new());
            let entry = window.find(entry).unwrap();
            window.click(entry);
            assert_eq!(likes(&mut asked), [(song.to_owned(), liked)]);
        }

        window.app.open(Page::Songs(List::liked_songs()));
        window.settle();
        let place = heart(&window, 0);
        window.click(place);
        window.click(place);
        assert_eq!(likes(&mut asked), [("a".to_owned(), false)]);
        assert_eq!(window.songs(), "bc", "a double click takes only one away");

        let unchanged = Event::Tracks {
            list: LIKED_SONGS.into(),
            tracks: liked.to_vec(),
        };
        events.send(unchanged).unwrap();
        window.settle();
        assert_eq!(window.songs(), "abc", "it comes back if Spotify refuses");
        window.app.open(Page::Songs(list));
        let elsewhere = Event::Tracks {
            list: LIKED_SONGS.into(),
            tracks: vec![named("x")],
        };
        events.send(elsewhere).unwrap();
        window.settle();
        assert_eq!(window.songs(), "bx");
        let place = heart(&window, 1);
        window.click(place);
        assert_eq!(likes(&mut asked), [("x".to_owned(), false)]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_song_that_is_no_longer_liked_slides_away_before_the_gap_closes() {
        let root = std::env::temp_dir().join(format!("riddim-slide-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let liked = ["a", "b", "c"].map(named);
        store.write(LIKED_SONGS, &liked).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let places = |window: &Window| ["a", "b", "c"].map(|song| window.find(song));
        let [first, second, third] = places(&window).map(Option::unwrap);
        let heights = |window: &Window| places(window).map(|place| place.map(|place| place.y));
        let remove_second = |window: &mut Window| {
            let hearts = window.drawn(vec2(columns::HEART_WIDTH, COVER_SIZE));
            window.click(hearts[1].center());
        };

        remove_second(&mut window);
        assert_eq!(window.songs(), "ac");
        for _ in 0..8 {
            window.draw(Vec::new());
        }
        let [a, b, c] = places(&window).map(Option::unwrap);
        assert_eq!(a, first);
        assert!(b.x > second.x && b.y == second.y, "{b} was at {second}");
        assert!((c.y - third.y).abs() < 1.0, "{c} was at {third}");
        window.settle();
        assert_eq!(heights(&window), [Some(first.y), None, Some(second.y)]);

        let unchanged = || Event::Tracks {
            list: LIKED_SONGS.into(),
            tracks: liked.to_vec(),
        };
        events.send(unchanged()).unwrap();
        window.settle();
        remove_second(&mut window);
        window.draw(Vec::new());
        events.send(unchanged()).unwrap();
        window.draw(Vec::new());
        let shown = window.texts.iter().filter(|(text, _)| text == "b").count();
        assert_eq!(shown, 1, "it came back while it was leaving");
        window.settle();

        window.app.settings.animations = false;
        window.app.settings.apply(&window.context);
        remove_second(&mut window);
        window.draw(Vec::new());
        assert_eq!(heights(&window), [Some(first.y), None, Some(second.y)]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_song_dropped_on_liked_songs_is_liked_unless_it_is_already() {
        let root = std::env::temp_dir().join(format!("riddim-drop-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        store.write(LIKED_SONGS, &[named("old")]).unwrap();
        store.write("list", &["old", "new"].map(named)).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, _events) = listen(&mut window.app);
        window.app.open(Page::Songs(List {
            uri: "list".into(),
            name: "List".into(),
        }));
        window.settle();
        let still = window.find("Liked Songs").unwrap();

        let drop = window.drag("new", "Liked Songs");
        assert!(likes(&mut asked).is_empty(), "not before the button is up");
        window.press(drop, false);
        assert_eq!(likes(&mut asked), [("new".to_owned(), true)]);
        for _ in 0..6 {
            window.draw(Vec::new());
        }
        let hopping = window.find("Liked Songs").unwrap();
        assert!(hopping.y < still.y - 1.0 && hopping.x == still.x);
        window.settle();
        assert_eq!(window.find("Liked Songs"), Some(still));

        let drop = window.drag("old", "Liked Songs");
        window.press(drop, false);
        assert!(likes(&mut asked).is_empty());
        std::thread::sleep(Duration::from_millis(30));
        window.draw(Vec::new());
        let shaking = window.find("Liked Songs").unwrap();
        assert!(shaking.x != still.x && shaking.y == still.y);
        assert_eq!(window.songs(), "oldnew", "the page stays");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_playlist_is_deleted_from_its_menu_and_can_be_put_back() {
        let (store, mut window) = with_playlists("delete-playlist");
        let (mut asked, _events) = listen(&mut window.app);
        let mut told = || -> Vec<String> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::DeletePlaylists(uris) => Some(format!("-{}", uris.concat())),
                    Request::RestorePlaylists => Some("back".to_owned()),
                    _ => None,
                })
                .collect()
        };
        let one = window.find("One").unwrap();
        window.click(one);
        window.settle();
        assert!(window.app.page.shows("one"));
        window.click_with(PointerButton::Secondary, one);
        window.settle();
        let delete = window.find("Delete").unwrap();
        window.click(delete);
        window.settle();
        assert_eq!(told(), ["-one"]);
        assert!(window.app.page.shows(LIKED_SONGS), "its page is gone too");
        assert!(window.app.collection.playlist("one").is_none());
        assert!(window.find("Deleted \"One\"").is_some());

        window.click(window.find("Undo").unwrap());
        window.settle();
        assert_eq!(told(), ["back"]);
        assert_eq!(window.find("One"), Some(one));
        assert_eq!(window.find("Undo"), None);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn several_songs_are_picked_and_dragged_or_changed_together() {
        let root = std::env::temp_dir().join(format!("riddim-several-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        let song = |uri: &str| Track {
            title: format!("Song {uri}"),
            ..named(uri)
        };
        store
            .write("list", &["a", "b", "c", "d", "e"].map(song))
            .unwrap();
        let mut window = Window::open(&store);
        window.app.collection.set_playlists(vec![Playlist {
            uri: "mine".into(),
            name: "mine".into(),
            editable: true,
            ..Playlist::default()
        }]);
        let (mut asked, mut commands, _events) = listen_to_all(&mut window.app);
        let list = List {
            uri: "list".into(),
            name: "List".into(),
        };
        window.app.open(Page::Songs(list.clone()));
        window.settle();
        let picked = |window: &Window| -> String {
            let songs = window.app.picked_songs();
            songs.iter().map(|song| song.uri.as_str()).collect()
        };
        let click = |window: &mut Window, song: &str, held: Modifiers| {
            window.draw(vec![Input::ModifiersChanged(held)]);
            let place = window.find(&format!("Song {song}")).unwrap();
            window.click(place);
            window.draw(vec![Input::ModifiersChanged(Modifiers::NONE)]);
        };

        click(&mut window, "b", Modifiers::NONE);
        assert_eq!(picked(&window), "b");
        click(&mut window, "d", Modifiers::SHIFT);
        assert_eq!(picked(&window), "bcd", "all up to it");
        click(&mut window, "e", Modifiers::COMMAND);
        assert_eq!(picked(&window), "bcde");
        click(&mut window, "c", Modifiers::COMMAND);
        assert_eq!(picked(&window), "bde", "taken out again");

        let mine = window.drag("Song d", "mine");
        window.press(mine, false);
        window.draw(Vec::new());
        let added_to_mine = vec![("mine".to_owned(), "b d e".to_owned())];
        assert_eq!(
            added(&mut asked),
            added_to_mine,
            "in the order they are shown"
        );
        assert_eq!(picked(&window), "bde", "they stay picked");

        let context = window.context.clone();
        let queued = |commands: &mut UnboundedReceiver<Command>| -> Vec<String> {
            std::iter::from_fn(|| commands.try_recv().ok())
                .filter_map(|command| match command {
                    Command::AddToQueue { song, .. } => Some(format!("queue {}", song.uri)),
                    Command::PlayNext(song) => Some(format!("next {}", song.uri)),
                    _ => None,
                })
                .collect()
        };
        queued(&mut commands);
        window.app.obey(&context, &list, 3, SongClick::AddToQueue);
        assert_eq!(queued(&mut commands), ["queue b", "queue d", "queue e"]);
        window.app.obey(&context, &list, 3, SongClick::PlayNext);
        let in_turn = ["next e", "next d", "next b"];
        assert_eq!(queued(&mut commands), in_turn, "so that b plays first");
        window.app.obey(&context, &list, 0, SongClick::AddToQueue);
        assert_eq!(queued(&mut commands), ["queue a"], "it is not among them");

        let four = Some(Rating::from_half_stars(8));
        window.app.obey(&context, &list, 1, SongClick::Rate(four));
        let rated = ["a", "b", "c", "d", "e"].map(|song| window.stars(song));
        assert_eq!(rated, [None, Some(4.0), None, Some(4.0), Some(4.0)]);

        click(&mut window, "d", Modifiers::NONE);
        assert_eq!(picked(&window), "d", "a click on one leaves only that one");
        click(&mut window, "a", Modifiers::COMMAND);
        assert_eq!(picked(&window), "ad");
        window.keys(vec![key(Key::Escape, Modifiers::NONE)]);
        assert_eq!(picked(&window), "", "Escape drops them");

        // Songs or playlists are picked, never both.
        click(&mut window, "a", Modifiers::NONE);
        click(&mut window, "b", Modifiers::COMMAND);
        let shown = vec!["mine".to_owned(), "theirs".to_owned()];
        for uri in ["mine", "theirs"] {
            let pick = Click::Pick {
                uri: uri.into(),
                pick: Pick::Toggle,
                shown: shown.clone(),
            };
            window.app.collection.obey(pick).unwrap();
        }
        window.draw(Vec::new());
        assert!(window.app.collection.has_several_picked());
        assert_eq!(picked(&window), "", "the playlists took over");
        click(&mut window, "c", Modifiers::COMMAND);
        assert_eq!(picked(&window), "c");
        assert!(!window.app.collection.has_several_picked(), "and back");

        click(&mut window, "a", Modifiers::NONE);
        click(&mut window, "b", Modifiers::COMMAND);
        window.app.open(Page::Songs(List::liked_songs()));
        window.settle();
        assert_eq!(window.app.picked.len(), 0, "another page has other songs");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_removed_song_can_be_put_back_for_a_while() {
        let root = std::env::temp_dir().join(format!("riddim-undo-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        store.write("list", &["a", "b", "c"].map(named)).unwrap();
        let mut window = Window::open(&store);
        let (mut asked, _events) = listen(&mut window.app);
        let list = List {
            uri: "list".into(),
            name: "List".into(),
        };
        window.app.open(Page::Songs(list.clone()));
        window.settle();
        let shown = |window: &Window| -> Vec<String> {
            let tracks = window.app.tracks.iter();
            tracks.map(|track| track.uri.clone()).collect()
        };
        let mut told = || -> Vec<String> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::RemoveSongs { playlist, songs } => {
                        Some(format!("{playlist} -{}", songs.join(" -")))
                    }
                    Request::PutBack { playlist, songs } => {
                        let uris: Vec<&str> = songs.iter().map(|song| song.uri.as_str()).collect();
                        Some(format!("{playlist} +{}", uris.join(" +")))
                    }
                    _ => None,
                })
                .collect()
        };
        let context = window.context.clone();
        assert!(window.find("Undo").is_none());

        window.app.obey(&context, &list, 1, SongClick::Remove);
        window.settle();
        assert_eq!(shown(&window), ["a", "c"]);
        assert!(window.find("Removed \"b\"").is_some());
        window.click(window.find("Undo").unwrap());
        window.settle();
        assert_eq!(shown(&window), ["a", "b", "c"]);
        assert!(window.find("Undo").is_none());
        assert_eq!(told(), ["list -b", "list +b"]);

        window.app.obey(&context, &list, 2, SongClick::Remove);
        window.app.obey(&context, &list, 0, SongClick::Remove);
        window.settle();
        assert!(window.find("Removed \"a\"").is_some(), "only the last one");
        window.app.open(Page::Songs(List::liked_songs()));
        window.settle();
        window.click(window.find("Undo").unwrap());
        window.settle();
        assert!(shown(&window).is_empty(), "it belongs to another list");
        assert_eq!(told(), ["list -c", "list -a", "list +a"]);

        window.app.open(Page::Songs(list.clone()));
        window.settle();
        // Several that were picked go and come back together.
        window.app.pick_song(0, Pick::Only, None);
        window.app.pick_song(2, Pick::Toggle, None);
        window.app.obey(&context, &list, 2, SongClick::Remove);
        window.settle();
        assert_eq!(shown(&window), ["b"]);
        assert!(window.find("Removed 2 songs").is_some());
        assert_eq!(window.app.picked.len(), 0);
        window.click(window.find("Undo").unwrap());
        window.settle();
        assert_eq!(shown(&window), ["a", "b", "c"], "each where it was");
        assert_eq!(told(), ["list -a -c", "list +a +c"]);

        window.app.obey(&context, &list, 0, SongClick::Remove);
        window.settle();
        let wait = |window: &mut Window| {
            for _ in 0..(8 * 60) {
                window.draw(Vec::new());
            }
            window.find("Undo").is_some()
        };
        assert!(wait(&mut window), "it stays while it is pointed at");
        window.draw(vec![Input::PointerMoved(Pos2::ZERO)]);
        assert!(!wait(&mut window), "it took too long");
        assert_eq!(told().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn several_songs_are_rated_with_one_save_and_liked_with_one_request() {
        let root = std::env::temp_dir().join(format!("riddim-together-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        // A playlist may have a song twice.
        store
            .write("list", &["a", "b", "c", "a", "d"].map(named))
            .unwrap();
        store
            .write(LIKED_SONGS, &["a", "b", "c", "d"].map(named))
            .unwrap();
        let mut window = Window::open(&store);
        let (mut asked, _events) = listen(&mut window.app);
        let list = List {
            uri: "list".into(),
            name: "List".into(),
        };
        window.app.open(Page::Songs(list.clone()));
        window.settle();
        let context = window.context.clone();
        let pick = |window: &mut Window, songs: &[usize]| {
            window.app.pick_song(songs[0], Pick::Only, None);
            for song in &songs[1..] {
                window.app.pick_song(*song, Pick::Toggle, None);
            }
        };

        pick(&mut window, &[0, 2, 4]);
        let saves = store.writes_of(RATINGS);
        let four = Some(Rating::from_half_stars(8));
        window.app.obey(&context, &list, 2, SongClick::Rate(four));
        assert_eq!(store.writes_of(RATINGS), saves + 1, "not once for each");
        assert_eq!(window.app.picked.len(), 3, "and they stay picked");
        let rated = ["a", "b", "c", "d"].map(|song| window.stars(song));
        assert_eq!(rated, [Some(4.0), None, Some(4.0), Some(4.0)]);
        let saved: Ratings = store.read(RATINGS).unwrap();
        assert_eq!(saved, window.app.ratings, "all of them are in the file");
        window.app.obey(&context, &list, 2, SongClick::Rate(None));
        assert_eq!(store.writes_of(RATINGS), saves + 2);
        assert_eq!(store.read::<Ratings>(RATINGS), Some(Ratings::default()));

        window.app.liked.clear();
        window.app.obey(&context, &list, 0, SongClick::Like(true));
        assert_eq!(likes(&mut asked), [("a c a d".to_owned(), true)]);
        let liked = ["a", "b", "c", "d"].map(|song| window.app.liked.contains(song));
        assert_eq!(liked, [true, false, true, true], "shown at once");
        assert_eq!(
            window.app.picked.len(),
            3,
            "they stay picked for what is next"
        );
        window.app.obey(&context, &list, 1, SongClick::Like(true));
        assert_eq!(likes(&mut asked), [("b".to_owned(), true)], "one alone");
        window.app.like(&context, Vec::new(), true);
        window.app.like_dropped(&context, Vec::new());
        window.app.like_dropped(&context, vec![named("a")]);
        assert!(likes(&mut asked).is_empty(), "there is nothing to ask");
        window.app.liked.remove("a");
        window
            .app
            .like_dropped(&context, ["a", "b", "a", "x"].map(named).to_vec());
        let new = [("a x".to_owned(), true)];
        assert_eq!(likes(&mut asked), new, "only those that are new, once");

        window.app.open(Page::Songs(List::liked_songs()));
        window.settle();
        pick(&mut window, &[0, 2]);
        let liked_songs = List::liked_songs();
        window
            .app
            .obey(&context, &liked_songs, 2, SongClick::Like(false));
        assert_eq!(likes(&mut asked), [("a c".to_owned(), false)]);
        assert_eq!(window.songs(), "bd", "they go at once");
        assert_eq!(window.app.leaving.len(), 2, "and each slides away");
        assert_eq!(window.app.picked.len(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn liked_songs_hops_only_once_the_heart_is_there() {
        let root = std::env::temp_dir().join(format!("riddim-heart-{}", std::process::id()));
        let store = Store::open(root.clone()).unwrap();
        store.write("list", &[named("new")]).unwrap();
        let mut window = Window::open(&store);
        window.app.open(Page::Songs(List {
            uri: "list".into(),
            name: "List".into(),
        }));
        window.settle();
        let still = window.find("Liked Songs").unwrap();
        let heart = window.drawn(vec2(columns::HEART_WIDTH, COVER_SIZE))[0];
        window.click(heart.center());
        let mut hops = Vec::new();
        for _ in 0..90 {
            window.draw(Vec::new());
            hops.push(window.find("Liked Songs").unwrap() != still);
        }
        assert!(hops[..25].iter().all(|hop| !hop), "it is on its way");
        assert!(hops[35..60].iter().any(|hop| *hop));
        assert!(!hops[89]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_banner_offers_to_restart_into_an_update() {
        let root = std::env::temp_dir().join(format!("riddim-banner-{}", std::process::id()));
        let mut window = Window::open(&Store::open(root.clone()).unwrap());
        let (_asked, events) = listen(&mut window.app);
        assert_eq!(window.find("Restart"), None);
        let started = root.join("started");
        let installed = || Installed {
            version: "0.2.0".into(),
            program: root.join("newer"),
        };
        events.send(Event::Updated(installed())).unwrap();
        window.settle();
        assert!(window.find("Riddim 0.2.0 is ready").is_some());
        window.put_off("Riddim 0.2.0 is ready");
        assert_eq!(window.find("Restart"), None);
        #[cfg(unix)]
        {
            use crate::installation::tests::write_program;
            let script = format!("#!/bin/sh\ntouch '{}'\n", started.display());
            write_program(&root.join("newer"), &script);
            window.app.start_again();
            std::thread::sleep(Duration::from_millis(100));
            assert!(!started.exists(), "not when it was put off");

            events.send(Event::Updated(installed())).unwrap();
            window.settle();
            let restart = window.find("Restart").unwrap();
            window.click(restart);
            window.app.start_again();
            let is_started = (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(20));
                started.exists()
            });
            assert!(is_started);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_saved_podcast_makes_only_its_own_tab_hop() {
        let root = std::env::temp_dir().join(format!("riddim-hop-{}", std::process::id()));
        let mut window = Window::open(&Store::open(root.clone()).unwrap());
        let show = Show {
            uri: "spotify:show:s".into(),
            ..Show::default()
        };
        window.app.open(Page::Songs(List {
            uri: show.uri.clone(),
            name: "The Show".into(),
        }));
        window.app.opened_shows.insert(show.uri.clone(), show);
        window.settle();
        let size = vec2(heart::SIZE, list_page::FACT_HEIGHT);
        let heart = window.drawn(size)[0].center();
        let still = ["Podcasts", "Albums", "Playlists"].map(|tab| (tab, window.tab(tab)));
        for is_saving in [true, false] {
            window.click(heart);
            let mut hopped = [false; 3];
            for _ in 0..90 {
                window.draw(Vec::new());
                for (hopped, (tab, place)) in hopped.iter_mut().zip(&still) {
                    *hopped |= window.tab(tab) != *place;
                }
            }
            assert_eq!(hopped, [is_saving, false, false]);
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn playlist_on_record(app: &App) -> Option<String> {
        app.playlist_on_record(app.playback.as_ref()?)
    }

    fn named(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            title: uri.into(),
            ..Track::default()
        }
    }

    /// The songs and the first to play, of everything played.
    fn played(commands: &mut UnboundedReceiver<Command>) -> Vec<(String, usize)> {
        std::iter::from_fn(|| commands.try_recv().ok())
            .filter_map(|command| match command {
                Command::Play { songs, index, .. } => {
                    Some((songs.iter().map(|song| song.uri.as_str()).collect(), index))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_artist_goes_on_with_every_song_after_the_popular_ones() {
        let (store, mut window) = with_playlists("whole-artist");
        let (mut asked, mut commands, events) = listen_to_all(&mut window.app);
        let mut all_asked = move || -> Vec<String> {
            std::iter::from_fn(|| asked.try_recv().ok())
                .filter_map(|request| match request {
                    Request::SongsBy(artist) => Some(artist),
                    _ => None,
                })
                .collect()
        };
        window
            .app
            .play_songs("spotify:album:x", vec![named("a")], 0);
        assert!(all_asked().is_empty(), "an album is whole");

        let artist = "spotify:artist:x".to_owned();
        window.app.play_songs(&artist, vec![named("a")], 0);
        assert_eq!(all_asked(), [artist.as_str()]);
        assert_eq!(played(&mut commands).len(), 2, "without waiting");

        let songs = vec![named("a"), named("b")];
        let every_song = Event::SongsBy {
            artist: artist.clone(),
            songs: songs.clone(),
        };
        events.send(every_song).unwrap();
        window.settle();
        let is_extended = std::iter::from_fn(|| commands.try_recv().ok()).any(|command| {
            matches!(command, Command::Extend { list, songs: more } if list == artist && more == songs)
        });
        assert!(is_extended);
        fs::remove_dir_all(store.root()).unwrap();
    }

    fn with_playlists(name: &str) -> (Store, Window) {
        let root = std::env::temp_dir().join(format!("riddim-{name}-{}", std::process::id()));
        let store = Store::open(root).unwrap();
        store.write(LIKED_SONGS, &[named("l")]).unwrap();
        store
            .write("one", &["a", "b", "c", "d", "e", "f"].map(named))
            .unwrap();
        let mut window = Window::open(&store);
        let collection = &mut window.app.collection;
        collection.set_playlists(
            [("one", "One"), ("two", "Two")]
                .map(|(uri, name)| Playlist {
                    uri: uri.into(),
                    name: name.into(),
                    ..Playlist::default()
                })
                .to_vec(),
        );
        window.settle();
        (store, window)
    }

    #[test]
    fn the_albums_have_a_tab_where_songs_cannot_be_dropped() {
        let (store, mut window) = with_playlists("tabs");
        let (mut asked, mut commands, _events) = listen_to_all(&mut window.app);
        store.write("lp", &["x", "y"].map(named)).unwrap();
        window.app.collection.set_albums(vec![Album {
            uri: "lp".into(),
            name: "Hejira".into(),
            artists: "Joni".into(),
            ..Album::default()
        }]);
        window.settle();
        assert_eq!(window.find("Hejira"), None);
        let albums = window.tab("Albums");
        window.click(albums);
        window.settle();
        assert!(window.find("Joni").is_some());
        assert_eq!(window.find("One"), None);
        let album = window.find("Hejira").unwrap();
        window.click(pos2(30.0, album.y + 8.0));
        assert_eq!(played(&mut commands), [("xy".to_owned(), 0)]);
        window.settle();
        window.click(album);
        window.settle();
        assert!(window.app.page.shows("lp"));

        likes(&mut asked);
        window.drag("y", "Playlists");
        window.settle();
        let liked = window.find("Liked Songs").expect("the tab changes");
        window.draw(vec![Input::PointerMoved(liked)]);
        window.press(liked, false);
        assert_eq!(likes(&mut asked), [("y".to_owned(), true)]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_record_can_be_large_in_the_sidebar() {
        let (store, mut window) = with_playlists("record");
        let (mut asked, _events) = listen(&mut window.app);
        let small = "ab67616d00004851387a29c90de3b2398c29c34f";
        window.app.show_at_once(
            Track {
                cover: Some(small.into()),
                ..named("song")
            },
            None,
        );
        window.settle();
        let title = window.find("song").unwrap();

        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-100.0);
        let row = window.find("Position").unwrap().y;
        let sidebar = window.texts.iter().find(|(text, _)| text == "Sidebar");
        let sidebar = sidebar.unwrap().1;
        assert!((sidebar.y - row).abs() < 5.0);
        window.click(sidebar);
        window.settle();
        assert!(
            window.find("song").unwrap().x < title.x,
            "it takes the place"
        );
        assert!(window.find("One").is_some(), "the lists are above it");
        let covers: Vec<String> = std::iter::from_fn(|| asked.try_recv().ok())
            .filter_map(|request| match request {
                Request::Cover(id, None) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(covers, [small, "ab67616d00001e02387a29c90de3b2398c29c34f"]);
        assert_eq!(window.find("Second color"), None);
        let samples = window.drawn(Vec2::splat(crate::color_picker::SAMPLE_SIZE));
        assert_eq!(samples.len(), Finish::ALL.len());
        let of_split = Finish::ALL.iter().position(|it| *it == Finish::Split);
        window.click(samples[of_split.unwrap()].center());
        window.settle();
        assert!(window.find("Second color").is_some());
        let row = window.find("Second color").unwrap().y;
        let swatches = window.drawn(Vec2::splat(26.0)).into_iter();
        let gold: Vec<Rect> = swatches
            .filter(|area| (area.center().y - row).abs() < 5.0)
            .collect();
        window.click(gold[8].center());
        window.settle();
        let settings = Window::open(&store).app.settings;
        assert_eq!(settings.record, Place::Sidebar);
        let expected = crate::vinyl::Look {
            color: VinylColor::Black,
            second: VinylColor::Gold,
            finish: Finish::Split,
        };
        assert_eq!(settings.vinyl, expected);

        assert_eq!(window.app.vinyl.pickup, Pickup::default(), "it is off");
        window.flip("Tonearm");
        window.settle();
        assert_ne!(window.app.vinyl.pickup, Pickup::default());
        assert!(Window::open(&store).app.settings.shows_pickup);

        window.flip("Random per album");
        window.settle();
        assert_eq!(window.find("Finish"), None, "there is nothing to choose");
        assert!(Window::open(&store).app.settings.random_vinyl);

        let row = window.find("Position").unwrap().y;
        let switches = window.texts.iter().filter(|(text, _)| text == "Off");
        let off = switches.map(|(_, place)| *place);
        let off = off.min_by(|one, other| (one.y - row).abs().total_cmp(&(other.y - row).abs()));
        window.click(off.unwrap());
        window.settle();
        assert_eq!(window.find("song"), Some(title), "beside the cover");
        assert_eq!(window.find("Random per album"), None);
        assert_eq!(Window::open(&store).app.settings.record, Place::Off);
        window.app.playback = None;
        window.settle();
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_button_on_the_record_moves_it_between_the_player_and_the_sidebar() {
        let (store, mut window) = with_playlists("record-size");
        window.app.show_at_once(named("song"), None);
        window.settle();
        let title = window.find("song").unwrap();
        let button = |window: &Window, size: f32| {
            let mut buttons = window.drawn(Vec2::splat(size)).into_iter();
            buttons.find(|button| {
                button.right() < title.x && button.top() > title.y - 1.5 * SIDEBAR_WIDTH
            })
        };
        assert_eq!(button(&window, 20.0), None, "only under the pointer");

        window.draw(vec![Input::PointerMoved(title - vec2(40.0, 0.0))]);
        window.settle();
        window.click(button(&window, 20.0).unwrap().center());
        window.settle();
        assert!(window.app.record_place() == Place::Sidebar);
        assert_eq!(Window::open(&store).app.settings.record, Place::Sidebar);
        assert_eq!(button(&window, 20.0), None);

        window.draw(vec![Input::PointerMoved(title - vec2(0.0, 150.0))]);
        window.settle();
        window.click(button(&window, 30.0).unwrap().center());
        window.settle();
        assert!(window.app.record_place() == Place::Player);
        assert_eq!(window.find("song"), Some(title));

        window.app.settings.record = Place::Sidebar;
        window.app.settings.is_sidebar_folded = true;
        window.settle();
        window.draw(vec![Input::PointerMoved(title - vec2(40.0, 0.0))]);
        window.settle();
        window.click(button(&window, 20.0).unwrap().center());
        window.settle();
        assert!(window.app.record_place() == Place::Sidebar, "it unfolds");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_record_is_flipped_or_swapped_before_the_next_song_begins() {
        let (store, mut window) = with_playlists("change-record");
        let song = |uri: &str, album: &str| Track {
            album: album.into(),
            duration_ms: 100_000,
            ..named(uri)
        };
        let overlap = std::cell::Cell::new(Some(Duration::from_secs(5)));
        let ahead = |window: &mut Window, seconds: f32, next: Track| {
            window.app.show_at_once(song("a", "Blue"), None);
            let shown = window.app.playback.as_mut().unwrap();
            shown.clock.playing = false;
            shown.clock.position = Duration::from_secs_f32(seconds);
            shown.overlap = overlap.get();
            window.app.up_next.list = vec![Upcoming {
                place: 1,
                song: next,
            }];
            let ahead = window.app.song_ahead()?;
            let seconds = ahead.until_landed.map(f32::round);
            Some((ahead.change, seconds, ahead.next.track.uri))
        };
        let crossfade = |seconds| Crossfade::all().nth(seconds);
        window.app.crossfade = crossfade(5);
        window.app.settings.changes_record = true;
        window.app.settings.shows_pickup = false;
        assert_eq!(
            ahead(&mut window, 93.0, song("b", "Blue")),
            Some((Change::Flip, Some(2.0), "b".into()))
        );
        assert_eq!(
            ahead(&mut window, 95.0, song("c", "Red")),
            Some((Change::Swap, Some(0.0), "c".into()))
        );
        assert_eq!(ahead(&mut window, 99.0, song("c", "Red")), None, "overdue");
        assert_eq!(ahead(&mut window, 93.0, song("a", "Blue")), None, "itself");
        let episode = song("spotify:episode:e", "Show");
        assert_eq!(ahead(&mut window, 93.0, episode), None, "no overlap");

        overlap.set(None);
        for seconds in [20.0, 93.0, 99.0] {
            assert_eq!(
                ahead(&mut window, seconds, song("b", "Blue")),
                Some((Change::Flip, None, "b".into())),
                "it goes on without a gap, so the record stays"
            );
        }

        overlap.set(Some(Duration::from_secs(12)));
        window.app.crossfade = crossfade(12);
        let swap = Some((Change::Swap, Some(2.0), "c".into()));
        assert_eq!(ahead(&mut window, 86.0, song("c", "Red")), swap);
        for seconds in [Some(4), None] {
            window.app.crossfade = seconds.and_then(crossfade);
            assert_eq!(ahead(&mut window, 95.0, song("c", "Red")), None);
        }
        window.app.crossfade = crossfade(12);
        window.app.options.repeat = Repeat::One;
        assert_eq!(ahead(&mut window, 86.0, song("c", "Red")), None);
        window.app.options.repeat = Repeat::Off;
        window.app.settings.changes_record = false;
        assert_eq!(ahead(&mut window, 86.0, song("c", "Red")), None);
        window.app.settings.changes_record = true;
        window.app.settings.animations = false;
        assert_eq!(ahead(&mut window, 86.0, song("c", "Red")), None);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_record_lands_with_the_pickup_or_starts_to_spin_as_the_next_song_begins() {
        let (store, mut window) = with_playlists("record-lands");
        window.app.show_at_once(named("a"), None);
        window.app.crossfade = Crossfade::all().nth(5);
        window.app.settings.changes_record = true;
        window.app.up_next.list = vec![Upcoming {
            place: 1,
            song: named("b"),
        }];
        let shown = window.app.playback.as_mut().unwrap();
        shown.track.duration_ms = 100_000;
        shown.clock.playing = false;
        shown.clock.position = Duration::from_secs(95);
        shown.overlap = Some(Duration::from_secs(5));
        let until_landed = |window: &Window| window.app.song_ahead().unwrap().until_landed;
        window.app.settings.shows_pickup = false;
        assert_eq!(until_landed(&window), Some(0.0));
        window.app.settings.shows_pickup = true;
        let seconds = window.app.next_song().unwrap().seconds;
        assert_eq!(seconds, 0.0, "the pickup is down");
        assert!(until_landed(&window).unwrap() < -motion::SWING, "it spins");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_next_song_begins_at_the_end_or_earlier_by_what_they_overlap() {
        let (store, mut window) = with_playlists("next-song");
        window.app.show_at_once(named("a"), None);
        let b = || {
            vec![Upcoming {
                place: 1,
                song: named("b"),
            }]
        };
        window.app.up_next.list = b();
        let next = |window: &mut Window, seconds: f32, overlap: Option<u64>| {
            let shown = window.app.playback.as_mut().unwrap();
            shown.track.duration_ms = 100_000;
            shown.clock.playing = false;
            shown.clock.position = Duration::from_secs_f32(seconds);
            shown.overlap = overlap.map(Duration::from_secs);
            let next = window.app.next_song()?;
            Some((next.next.track.uri, next.seconds.round()))
        };
        let in_seconds = |song: &str, seconds: f32| Some((song.to_owned(), seconds));
        assert_eq!(next(&mut window, 99.0, None), in_seconds("b", 1.0));
        assert_eq!(next(&mut window, 100.0, None), in_seconds("b", 0.0));
        assert_eq!(next(&mut window, 102.0, None), in_seconds("b", -2.0));
        assert_eq!(next(&mut window, 104.0, None), None, "it did not come");
        assert_eq!(next(&mut window, 94.0, Some(5)), in_seconds("b", 1.0));
        assert_eq!(next(&mut window, 87.0, Some(12)), in_seconds("b", 1.0));
        assert_eq!(next(&mut window, 99.0, Some(200)), None, "odd overlap");

        window.app.options.repeat = Repeat::One;
        assert_eq!(next(&mut window, 99.0, None), in_seconds("a", 1.0));
        window.app.up_next.list.clear();
        assert_eq!(next(&mut window, 99.0, None), in_seconds("a", 1.0));
        window.app.options.repeat = Repeat::Off;
        assert_eq!(next(&mut window, 99.0, None), None, "the last song");

        window.app.up_next.list = b();
        let shown = window.app.playback.as_mut().unwrap();
        shown.track.duration_ms = 0;
        shown.clock.position = Duration::from_secs(1);
        assert!(window.app.next_song().is_none(), "of unknown length");
        let shown = window.app.playback.as_mut().unwrap();
        shown.track.duration_ms = 100_000;
        shown.clock.position = Duration::from_secs(99);
        shown.is_here = false;
        assert!(window.app.next_song().is_none(), "another device plays");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_change_of_the_record_is_not_begun_halfway() {
        let (store, mut window) = with_playlists("change-begins");
        window.app.show_at_once(named("a"), None);
        window.app.crossfade = Crossfade::all().nth(5);
        window.app.settings.changes_record = true;
        window.app.up_next.list = vec![Upcoming {
            place: 1,
            song: named("b"),
        }];
        let overlap = std::cell::Cell::new(None);
        let go_to = |window: &mut Window, seconds: f32| {
            let shown = window.app.playback.as_mut().unwrap();
            shown.track.duration_ms = 100_000;
            shown.clock.playing = false;
            shown.clock.position = Duration::from_secs_f32(seconds);
            shown.overlap = overlap.get();
            window.draw(Vec::new());
            window.app.vinyl.is_changing()
        };
        for seconds in [60.0, 91.9, 94.0, 96.9, 99.9] {
            assert!(!go_to(&mut window, seconds), "it goes on without a gap");
        }
        overlap.set(Some(Duration::from_secs(5)));
        assert!(!go_to(&mut window, 60.0));
        assert!(!go_to(&mut window, 94.0), "sought to there");
        assert!(!go_to(&mut window, 60.0));
        assert!(go_to(&mut window, 91.9));
        assert!(go_to(&mut window, 94.0));
        assert!(go_to(&mut window, 95.2), "waits for the next song");
        assert!(!go_to(&mut window, 60.0), "sought back");

        assert!(go_to(&mut window, 91.9));
        let begins = Track {
            duration_ms: 100_000,
            ..named("b")
        };
        window.app.show_at_once(begins, None);
        window.app.up_next.list[0].song = named("c");
        window.draw(Vec::new());
        assert!(!window.app.vinyl.is_changing(), "it is there");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_cover_of_the_next_song_is_there_before_the_record_is_changed() {
        let (store, mut window) = with_playlists("cover-ahead");
        let (mut asked, _events) = listen(&mut window.app);
        window.app.show_at_once(named("a"), None);
        window.app.crossfade = Crossfade::all().nth(5);
        window.app.settings.changes_record = true;
        window.app.up_next.list = vec![Upcoming {
            place: 1,
            song: Track {
                cover: Some("next cover".into()),
                ..named("b")
            },
        }];
        let shown = window.app.playback.as_mut().unwrap();
        shown.track.duration_ms = 100_000;
        shown.clock.playing = false;
        shown.clock.position = Duration::from_secs(20);
        window.settle();
        assert!(!window.app.vinyl.is_changing());
        let is_asked = std::iter::from_fn(|| asked.try_recv().ok())
            .any(|request| matches!(request, Request::Cover(id, None) if id == "next cover"));
        assert!(is_asked);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_record_glides_between_the_player_and_the_sidebar() {
        let (store, mut window) = with_playlists("record-glides");
        window.app.show_at_once(named("song"), None);
        window.settle();
        let title = window.find("song").unwrap();
        window.app.settings.record = Place::Sidebar;
        window.draw(Vec::new());
        window.draw(Vec::new());
        window.draw(Vec::new());
        let halfway = window.find("song").unwrap();
        assert!(halfway.x < title.x, "it follows");
        window.settle();
        let after = window.find("song").unwrap();
        assert!(after.x < halfway.x);
        window.app.settings.record = Place::Player;
        window.settle();
        assert_eq!(window.find("song"), Some(title));

        window.app.settings.animations = false;
        window.app.settings.apply(&window.context);
        window.app.settings.record = Place::Sidebar;
        window.draw(Vec::new());
        window.draw(Vec::new());
        assert_eq!(window.find("song"), Some(after), "at once");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn switches_are_two_on_a_line_where_the_drawer_has_room_for_both() {
        let (store, mut window) = with_playlists("switches-beside");
        window.app.drawer.open(Contents::Options);
        let places = |window: &mut Window, width: f32| {
            window.app.settings.drawer_width = width;
            window.settle();
            let place = |name: &str| window.find(name).unwrap();
            (place("Tonearm"), place("Wear"), place("Flip and swap"))
        };

        let (tonearm, wear, flip) = places(&mut window, 600.0);
        assert_eq!(tonearm.y, wear.y, "beside each other");
        assert!(wear.x > tonearm.x);
        assert!(flip.y > tonearm.y, "the next two are below");
        window.flip("Wear");
        window.settle();
        assert!(window.app.settings.shows_wear, "its own switch");
        assert!(!window.app.settings.shows_pickup);

        let (tonearm, wear, _) = places(&mut window, 480.0);
        assert!(wear.y > tonearm.y, "below it in a narrow drawer");

        window.app.settings.drawer_width = 600.0;
        for _ in 0..4 {
            window.draw(Vec::new());
        }
        let on_its_way = window.find("Wear").unwrap();
        assert!(
            on_its_way.y < wear.y && on_its_way.y > tonearm.y,
            "it glides"
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_record_is_only_changed_if_songs_overlap_long_enough() {
        let (store, mut window) = with_playlists("change-option");
        window.app.drawer.open(Contents::Options);
        let note = "Flip and swap needs a crossfade of 5 seconds or more.";
        for (seconds, is_offered) in [(4, false), (5, true)] {
            window.app.crossfade = Crossfade::all().nth(seconds);
            window.settle();
            assert_eq!(window.find(note).is_none(), is_offered);
            window.flip("Flip and swap");
            window.settle();
            assert_eq!(window.app.settings.changes_record, is_offered);
        }
        assert!(Window::open(&store).app.settings.changes_record);
        window.app.settings.record = Place::Off;
        window.settle();
        assert_eq!(window.find("Flip and swap"), None);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn playlists_and_folders_are_made_with_the_button_and_a_right_click() {
        let (store, mut window) = with_playlists("new");
        let (mut asked, _events) = listen(&mut window.app);
        let home = window.find("Home").unwrap();
        let plus = pos2(window.app.settings.sidebar_width - 25.0, home.y);
        let below_playlists = pos2(125.0, 500.0);
        let choose = |window: &mut Window, (button, place), choice: &str, name: &str| {
            window.click_with(button, place);
            window.settle();
            let choice = window.find(choice).unwrap();
            window.click(choice);
            window.settle();
            window.draw(vec![Input::Text(name.into())]);
            window.draw(vec![Input::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            window.settle();
        };
        let ways = [
            (PointerButton::Primary, plus),
            (PointerButton::Secondary, below_playlists),
            (PointerButton::Secondary, home),
        ];
        for (index, way) in ways.into_iter().enumerate() {
            let (folder, playlist) = (format!("Mood {index}"), format!("Rain {index}"));
            choose(&mut window, way, "New folder", &folder);
            assert!(window.find(&folder).is_some());
            choose(&mut window, way, "New playlist", &playlist);
            let created = std::iter::from_fn(|| asked.try_recv().ok()).filter(
                |it| matches!(it, Request::CreatePlaylist { name, .. } if *name == playlist),
            );
            assert_eq!(created.count(), 1, "{way:?}");
        }
        assert!(!window.app.page.shows(HOME), "the button is not the row");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_playlist_can_leave_its_folder_when_all_are_in_folders() {
        let (store, mut window) = with_playlists("leave");
        let holding = vec!["one".to_owned(), "two".to_owned()];
        let collection = &mut window.app.collection;
        collection.obey(Click::CreateFolder { holding }).unwrap();
        collection.finish_naming().unwrap();
        let folder = Click::OpenOrClose("folder-1".into());
        collection.obey(folder).unwrap();
        window.settle();
        assert!(window.app.collection.loose().is_empty());
        let drop = window.drag_beside("One", "Two", 60.0);
        window.press(drop, false);
        let loose = window.app.collection.loose();
        assert_eq!(loose.len(), 1);
        assert_eq!(loose[0].uri, "one");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_double_click_in_the_sidebar_plays_from_the_first_song() {
        let (store, mut window) = with_playlists("double-sidebar");
        window.app.settings.double_click_plays_lists = true;
        let (_asked, mut commands, events) = listen_to_all(&mut window.app);

        let one = window.find("One").unwrap();
        window.click(one);
        window.click(one);
        assert_eq!(played(&mut commands), [("abcdef".to_owned(), 0)]);
        window.settle();
        assert_eq!(window.app.current(), LIKED_SONGS, "the page stays");

        window.click(one);
        window.settle();
        assert_eq!(window.songs(), "abcdef");
        window.click(one);
        window.settle();
        assert!(played(&mut commands).is_empty(), "two slow clicks");

        let liked = window.find("Liked Songs").unwrap();
        window.click(liked);
        window.click(liked);
        assert_eq!(played(&mut commands), [("l".to_owned(), 0)]);
        window.settle();
        assert_eq!(window.app.current(), "one");

        // Its songs are not known yet.
        let two = window.find("Two").unwrap();
        window.click(two);
        window.click(two);
        assert!(played(&mut commands).is_empty());
        for songs in [["x", "y"], ["x", "z"]] {
            send_songs(&events, "two", &songs);
            window.draw(Vec::new());
        }
        assert_eq!(played(&mut commands), [("xy".to_owned(), 0)], "only once");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_list_opens_at_once_unless_a_double_click_is_to_play_it() {
        let (store, mut window) = with_playlists("click-opens");
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        let one = window.find("One").unwrap();
        window.click(one);
        assert!(window.app.page.shows("one"), "without a wait");
        window.click(one);
        window.settle();
        assert_eq!(window.songs(), "abcdef");
        assert!(played(&mut commands).is_empty(), "it only opens");

        window.app.drawer.open(Contents::Options);
        window.settle();
        window.scroll(-200.0);
        let choice = window.find("Songs, albums and playlists").unwrap();
        window.click(choice);
        window.app.drawer.close();
        window.settle();
        let liked = window.find("Liked Songs").unwrap();
        window.click(liked);
        assert!(!window.app.page.shows(LIKED_SONGS), "another may follow");
        window.click(liked);
        assert_eq!(played(&mut commands), [("l".to_owned(), 0)]);
        assert!(Window::open(&store).app.settings.double_click_plays_lists);
        fs::remove_dir_all(store.root()).unwrap();
    }

    fn send_songs(events: &std::sync::mpsc::Sender<Event>, list: &str, songs: &[&str]) {
        events
            .send(Event::Tracks {
                list: list.into(),
                tracks: songs.iter().map(|song| named(song)).collect(),
            })
            .unwrap();
    }

    #[test]
    fn a_list_waits_for_its_songs_until_something_else_plays() {
        let (store, mut window) = with_playlists("double-waits");
        window.app.settings.double_click_plays_lists = true;
        let (_asked, mut commands, events) = listen_to_all(&mut window.app);
        let one = window.find("One").unwrap();
        let two = window.find("Two").unwrap();
        for is_overtaken in [false, true] {
            window.click(two);
            window.click(two);
            window.click(one);
            window.settle();
            assert_eq!(window.app.current(), "one", "another page can be opened");
            if is_overtaken {
                window.app.play(1);
                played(&mut commands);
            }
            send_songs(&events, "two", &["x"]);
            window.settle();
            assert_eq!(played(&mut commands).is_empty(), is_overtaken);
            assert_eq!(window.songs(), "abcdef");
        }

        window.click(two);
        window.click(two);
        let failed = |request: Request| Event::LibraryProblem {
            about: About::of(&request),
            problem: Some("offline".into()),
        };
        events.send(failed(Request::Playlists)).unwrap();
        window.settle();
        assert!(window.app.awaited.is_some(), "that was not about its songs");
        events
            .send(failed(Request::List {
                uri: "two".into(),
                shown: None,
            }))
            .unwrap();
        window.settle();
        send_songs(&events, "two", &["x"]);
        window.settle();
        assert!(played(&mut commands).is_empty(), "it is too late");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_request_that_worked_ends_only_the_problem_of_its_own_kind() {
        let (store, mut window) = with_playlists("problems");
        let (_asked, events) = listen(&mut window.app);
        let answer = |window: &mut Window, request: Request, problem: Option<&str>| {
            let answer = Event::LibraryProblem {
                about: About::of(&request),
                problem: problem.map(str::to_owned),
            };
            events.send(answer).unwrap();
            window.draw(Vec::new());
            window.draw(Vec::new());
        };
        let like = |liked| Request::Like {
            songs: Vec::new(),
            liked,
        };
        // As if it had been there long enough to be read.
        let read = |window: &mut Window| {
            let problem = window.app.library_problem.as_mut().unwrap();
            problem.since = problem.since.checked_sub(PROBLEM_IS_READ_IN).unwrap();
            window.draw(Vec::new());
            window.draw(Vec::new());
        };

        answer(&mut window, like(true), Some("not liked"));
        assert!(window.find("not liked").is_some());
        answer(&mut window, Request::Playlists, None);
        assert!(
            window.find("not liked").is_some(),
            "that was another request"
        );
        read(&mut window);
        assert_eq!(
            window.find("not liked"),
            None,
            "but it does not stay for ever"
        );

        answer(&mut window, like(true), Some("not liked"));
        answer(&mut window, like(false), None);
        assert_eq!(window.find("not liked"), None, "liking works again");

        answer(&mut window, like(true), Some("not liked"));
        read(&mut window);
        assert!(
            window.find("not liked").is_some(),
            "nothing has worked since"
        );
        answer(&mut window, Request::Playlists, None);
        assert_eq!(window.find("not liked"), None, "it was there long enough");

        answer(&mut window, like(true), Some("not liked"));
        answer(&mut window, Request::Playlists, Some("no playlists"));
        assert_eq!(window.find("not liked"), None, "the newest is told");
        answer(&mut window, like(true), None);
        assert!(window.find("no playlists").is_some());
        answer(&mut window, Request::Playlists, None);
        assert_eq!(window.find("no playlists"), None);
        answer(&mut window, Request::Playlists, None);
        assert!(
            window.app.library_problem.is_none(),
            "there was none to end"
        );

        window.app.tell_problem("not saved".into());
        answer(&mut window, Request::Playlists, None);
        assert!(
            window.find("not saved").is_some(),
            "the window's own stays too"
        );
        read(&mut window);
        assert_eq!(window.find("not saved"), None);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_problem_ends_only_the_wait_for_what_its_request_was_to_bring() {
        let (store, mut window) = with_playlists("problem-waits");
        let (_asked, events) = listen(&mut window.app);
        let fail = |window: &mut Window, request: Request| {
            let failed = Event::LibraryProblem {
                about: About::of(&request),
                problem: Some("offline".into()),
            };
            events.send(failed).unwrap();
            window.draw(Vec::new());
            window.draw(Vec::new());
        };
        window.app.search.text = "blue".into();
        window.app.search();
        window.draw(Vec::new());
        assert!(window.find("Searching…").is_some());
        fail(&mut window, Request::Playlists);
        fail(
            &mut window,
            Request::List {
                uri: "one".into(),
                shown: None,
            },
        );
        assert!(window.find("Searching…").is_some(), "the search goes on");
        let search = Request::Search {
            list: String::new(),
            query: String::new(),
        };
        fail(&mut window, search);
        assert_eq!(window.find("Searching…"), None);

        window.app.search.text.clear();
        window.app.search();
        window.app.open(Page::Songs(List {
            uri: "spotify:artist:new".into(),
            name: "New".into(),
        }));
        window.settle();
        fail(&mut window, Request::Playlists);
        let is_awaited = matches!(window.app.arrival, Arrival::Awaited);
        assert!(is_awaited, "its songs may still come");
        fail(&mut window, Request::SongsBy(String::new()));
        assert!(!matches!(window.app.arrival, Arrival::Awaited));
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn songs_newer_than_the_saved_ones_replace_them_in_the_player() {
        let (store, mut window) = with_playlists("double-newer");
        window.app.settings.double_click_plays_lists = true;
        let (_asked, mut commands, events) = listen_to_all(&mut window.app);
        let one = window.find("One").unwrap();
        window.click(one);
        window.click(one);
        send_songs(&events, "one", &["a", "b", "c", "d", "e", "f"]);
        window.draw(Vec::new());
        assert_eq!(played(&mut commands).len(), 1, "they are the same");
        for _ in 0..2 {
            send_songs(&events, "one", &["new", "a"]);
        }
        window.draw(Vec::new());
        assert_eq!(played(&mut commands), [("newa".to_owned(), 0)]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    /// The lists asked for, each with the songs the window says it shows.
    fn lists_asked(asked: &mut UnboundedReceiver<Request>) -> Vec<(String, Option<String>)> {
        std::iter::from_fn(|| asked.try_recv().ok())
            .filter_map(|request| match request {
                Request::List { uri, shown } => Some((uri, shown.map(|shown| shown.concat()))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_a_page_that_was_just_read_tells_the_worker_it_shows_the_saved_songs() {
        let (store, mut window) = with_playlists("shown-already");
        let (mut asked, _commands, events) = listen_to_all(&mut window.app);
        let one = |shown: Option<&str>| vec![("one".to_owned(), shown.map(str::to_owned))];
        let page = |uri: &str| {
            Page::Songs(List {
                uri: uri.into(),
                name: uri.into(),
            })
        };

        window
            .app
            .ratings
            .rate("f", Some(Rating::from_half_stars(10)));
        window.app.ratings.set_sorted("one", true);
        window.app.open(page("one"));
        assert_eq!(window.songs(), "fabcde", "sorted on the page");
        assert_eq!(lists_asked(&mut asked), one(Some("abcdef")), "as saved");

        send_songs(&events, "one", &["new", "a"]);
        window.settle();
        assert_eq!(window.songs(), "newa", "what Spotify has now still comes");

        window.app.open(page("two"));
        let unsaved = [("two".to_owned(), Some(String::new()))];
        assert_eq!(lists_asked(&mut asked), unsaved, "it shows none");
        window.app.go_back();
        assert_eq!(window.songs(), "newa", "as it was left");
        assert_eq!(
            lists_asked(&mut asked),
            one(None),
            "the saved ones may differ"
        );

        let played = Opened::Played(List {
            uri: "one".into(),
            name: "One".into(),
        });
        window.app.obey_click(&window.context, played, false);
        assert_eq!(lists_asked(&mut asked), one(None), "the page was not read");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn folders_from_spotify_show_up_and_are_kept() {
        let (store, mut window) = with_playlists("from-spotify");
        let (_asked, _commands, events) = listen_to_all(&mut window.app);
        let folder = |number: usize| SpotifyFolder {
            id: number.to_string(),
            name: format!("Folder {number}"),
            // Only the first one has a playlist that is known.
            playlists: vec![if number == 0 {
                "one".to_owned()
            } else {
                format!("unknown {number}")
            }],
        };
        let folders: Vec<SpotifyFolder> = (0..100).map(folder).collect();
        events.send(Event::SpotifyFolders(folders)).unwrap();
        window.settle();
        assert!(window.find("Folder 0").is_some());
        assert_eq!(window.find("One"), None, "it is in the closed folder");
        let saved = Collection::new(store.clone()).unwrap();
        assert_eq!(saved.folders().count(), 100);

        let collection = &mut window.app.collection;
        let (items, folder) = (vec!["two".to_owned()], Some("folder-1".to_owned()));
        collection.obey(Click::Move { items, folder }).unwrap();
        let folder = Click::OpenOrClose("folder-1".into());
        collection.obey(folder).unwrap();
        window.settle();
        let two = window.find("Two").unwrap();
        window.click_with(PointerButton::Secondary, two);
        window.settle();
        let last = window.find("Delete").expect("the end of the menu is seen");
        assert!(last.y < 700.0, "{last}");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_new_folder_goes_to_spotify_and_its_folders_are_read_again() {
        let (store, mut window) = with_playlists("folder-to-spotify");
        let (mut asked, _commands, events) = listen_to_all(&mut window.app);
        let mut told = || {
            let requests = std::iter::from_fn(|| asked.try_recv().ok());
            let told = requests.filter_map(|request| match request {
                Request::ChangeFolder(FolderChange::Create { playlists, .. }) => {
                    Some(format!("create {}", playlists.concat()))
                }
                Request::ChangeFolder(FolderChange::Rename { name, .. }) => {
                    Some(format!("rename {name}"))
                }
                Request::Playlists => Some("read".to_owned()),
                _ => None,
            });
            told.collect::<Vec<_>>()
        };
        let holding = vec!["one".to_owned()];
        let click = Click::CreateFolder { holding };
        window.app.collection.obey(click).unwrap();
        window.settle();
        assert_eq!(told(), ["create one"]);
        window.app.collection.naming.as_mut().unwrap().text = "Mood".into();
        window.app.collection.finish_naming().unwrap();
        window.settle();
        assert_eq!(told(), ["rename Mood"]);
        for expected in [&[][..], &["read"]] {
            events.send(Event::FolderChangeIsOver).unwrap();
            window.settle();
            assert_eq!(told(), expected, "once both are done");
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_pointer_tells_what_is_cut_off_or_unclear() {
        let (store, mut window) = with_playlists("tooltips");
        let name = "A playlist whose name is much too long for the sidebar it is in";
        window.app.collection.set_playlists(vec![Playlist {
            uri: "long".into(),
            name: name.into(),
            ..Playlist::default()
        }]);
        window.settle();
        let shown = |window: &Window, text: &str| {
            let texts = window.texts.iter();
            texts.filter(|(shown, _)| shown == text).count()
        };
        let before = shown(&window, name);
        let row = window.find(name).unwrap();
        window.draw(vec![Input::PointerMoved(row)]);
        window.settle();
        assert_eq!(shown(&window, name), before + 1);

        window.click_star(0, 3.5);
        window.draw(vec![Input::PointerMoved(row)]);
        window.point_at_star(0, 3.5);
        window.settle();
        assert!(window.find("Remove rating").is_some());
        window.point_at_star(0, 4.0);
        window.settle();
        assert!(window.find("Rate 4").is_some());

        window.app.drawer.open(Contents::Options);
        window.settle();
        let option = window.find("Song list").unwrap();
        window.draw(vec![Input::PointerMoved(option)]);
        window.settle();
        assert!(
            window
                .find("Compact fits more songs, without covers")
                .is_some()
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_cover_opens_the_playlist_and_the_button_on_it_plays_it() {
        let (store, mut window) = with_playlists("play-cover");
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        // The small cover in the sidebar is all button.
        let small = window.find("One").unwrap();
        let small = pos2(30.0, small.y + 8.0);
        window.click(small);
        window.click(small);
        assert_eq!(played(&mut commands), [("abcdef".to_owned(), 0)], "once");
        window.settle();
        assert_eq!(window.app.current(), LIKED_SONGS);
        window.click_with(PointerButton::Secondary, small);
        window.draw(Vec::new());
        assert!(window.find("Move to a new folder").is_some());
        window.settle();
        window.click(pos2(700.0, 600.0));
        window.settle();

        let holding = vec!["one".to_owned()];
        let collection = &mut window.app.collection;
        collection.obey(Click::CreateFolder { holding }).unwrap();
        collection.finish_naming().unwrap();
        window.app.open(Page::Folder("folder-1".into()));
        window.settle();
        let title = window.texts.iter().rfind(|(text, _)| text == "One");
        let tile = window.drawn(folder_page::TILE)[0];
        let picture = Rect::from_min_size(tile.min + Vec2::splat(8.0), Vec2::splat(150.0));
        assert!(title.unwrap().1.y > picture.bottom());

        // Too long after the clicks above to be the second of a double click.
        window.app.awaited = None;
        window.click(picture.max - Vec2::splat(28.0));
        window.settle();
        assert_eq!(played(&mut commands), [("abcdef".to_owned(), 0)]);
        assert!(matches!(window.app.page, Page::Folder(_)));
        window.click(picture.center());
        window.settle();
        assert!(window.app.page.shows("one"));
        assert!(played(&mut commands).is_empty());
        fs::remove_dir_all(store.root()).unwrap();
    }

    /// Of the song whose title is at `title`.
    fn cover_beside(title: Pos2) -> Pos2 {
        pos2(SIDEBAR_WIDTH + 34.0, title.y + 8.0)
    }

    #[test]
    fn a_click_on_the_cover_of_a_song_plays_it_once() {
        let (store, mut window) = with_playlists("play-song");
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        window.app.open(Page::Songs(List {
            uri: "one".into(),
            name: "One".into(),
        }));
        window.settle();
        let title = window.find("c").unwrap();
        window.click(title);
        window.settle();
        assert!(played(&mut commands).is_empty(), "it is only selected");
        for clicks in [1, 2] {
            for _ in 0..clicks {
                window.click(cover_beside(title));
            }
            assert_eq!(played(&mut commands), [("abcdef".to_owned(), 2)]);
            window.settle();
        }
        window.click_with(PointerButton::Secondary, cover_beside(title));
        window.draw(Vec::new());
        assert!(window.find("Play next").is_some(), "the menu is there too");
        assert!(played(&mut commands).is_empty());
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_double_click_plays_what_was_found() {
        let (store, mut window) = with_playlists("double-found");
        window.app.settings.double_click_plays_lists = true;
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        let artist = "spotify:artist:x";
        store.write(artist, &[named("p")]).unwrap();
        window.app.search.text = "blue".into();
        window.app.search();
        window.app.found.albums = vec![Album {
            uri: "one".into(),
            name: "Blue".into(),
            ..Album::default()
        }];
        window.app.found.artists = vec![Artist {
            uri: artist.into(),
            name: "Someone".into(),
            ..Artist::default()
        }];
        window.settle();
        for (name, songs) in [("Someone", "p"), ("Blue", "abcdef")] {
            let place = window.find(name).unwrap();
            window.click(place);
            window.click(place);
            assert_eq!(played(&mut commands), [(songs.to_owned(), 0)]);
            window.settle();
            assert!(window.app.page.shows("search:blue"));
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_mouse_and_the_keyboard_go_back_and_forward() {
        let (store, mut window) = with_playlists("history");
        let side = |window: &mut Window, button| {
            window.click_with(button, pos2(700.0, 600.0));
            window.settle();
        };
        let alt = |window: &mut Window, key| {
            window.draw(vec![Input::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: history::MODIFIERS,
            }]);
            window.settle();
        };
        let (back, forward) = (PointerButton::Extra1, PointerButton::Extra2);
        side(&mut window, back);
        assert_eq!(
            window.app.current(),
            LIKED_SONGS,
            "there is nothing before it"
        );

        let one = window.find("One").unwrap();
        window.click(one);
        window.settle();
        window.app.search.text = "blue".into();
        window.app.search();
        window.app.open_from_here(Page::Lyrics);
        window.settle();
        side(&mut window, back);
        assert!(window.app.page.shows("search:blue"));
        assert_eq!(window.app.search.text, "blue");
        side(&mut window, back);
        assert_eq!(window.songs(), "abcdef");
        assert_eq!(window.app.search.text, "");
        alt(&mut window, history::BACK_KEY);
        assert_eq!(window.songs(), "l");
        alt(&mut window, history::FORWARD_KEY);
        assert_eq!(window.songs(), "abcdef");
        side(&mut window, forward);
        side(&mut window, forward);
        assert!(window.app.page == Page::Lyrics);
        side(&mut window, forward);
        assert!(window.app.page == Page::Lyrics, "there is nothing after it");

        side(&mut window, back);
        window.app.open(Page::Folder("gone".into()));
        window.settle();
        assert_eq!(window.app.current(), LIKED_SONGS);
        side(&mut window, forward);
        assert_eq!(window.app.current(), LIKED_SONGS, "a new page ends it");
        side(&mut window, back);
        assert!(window.app.page.shows("search:blue"), "past the missing one");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_volume_is_remembered_but_not_that_of_another_device() {
        let (store, mut window) = with_playlists("volume");
        assert_eq!(saved_volume(&store), None);
        let (_asked, mut commands, events) = listen_to_all(&mut window.app);
        window.app.show_at_once(named("a"), None);
        window.settle();
        assert_eq!(saved_volume(&store), None, "Soloist has not told it yet");

        let hear = |window: &mut Window, volume, is_here| {
            let playback = window.app.playback.clone().unwrap();
            let playback = Playback {
                volume,
                is_here,
                ..playback
            };
            events.send(Event::Playback(playback)).unwrap();
            window.settle();
        };
        hear(&mut window, 40, true);
        assert_eq!(saved_volume(&store), Some(40));

        // The sliders end at the same height; the last one is the volume.
        let sliders = window.drawn_like(|size| (size.x - 90.0).abs() < 0.1);
        let slider = sliders.last().unwrap();
        let from = pos2(slider.left() + 0.4 * slider.width(), slider.center().y);
        let to = pos2(slider.right(), slider.center().y);
        window.drag_from(from, to);
        assert_eq!(saved_volume(&store), Some(40), "it is still dragged");
        window.press(to, false);
        window.draw(Vec::new());
        assert_eq!(saved_volume(&store), Some(100));
        let told = std::iter::from_fn(|| commands.try_recv().ok()).last();
        assert!(matches!(told, Some(Command::Volume(100))));

        hear(&mut window, 7, false);
        assert_eq!(saved_volume(&store), Some(100), "that is the phone");
        window.app.show_at_once(named("b"), None);
        assert_eq!(window.app.playback.as_ref().unwrap().volume, 100);
        hear(&mut window, 65, true);
        assert_eq!(Window::open(&store).app.volume, Some(65));

        for odd in ["300", "\"loud\"", "-1", ""] {
            fs::write(store.root().join("lists/volume.json"), odd).unwrap();
            assert_eq!(saved_volume(&store), None, "{odd:?}");
        }
        fs::remove_dir_all(store.root()).unwrap();
    }

    fn key(key: Key, modifiers: Modifiers) -> Input {
        Input::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn find_field_is_focused(window: &Window) -> bool {
        let field = window.context.read_response(Id::unique("find"));
        field.is_some_and(|field| field.has_focus())
    }

    fn call_find_field(window: &mut Window) {
        let shortcut = finding::SHORTCUT;
        window.draw(vec![key(shortcut.logical_key, shortcut.modifiers)]);
        window.settle();
    }

    fn type_text(window: &mut Window, text: &str) {
        window.draw(vec![Input::Text(text.into())]);
        window.settle();
    }

    #[test]
    fn songs_are_found_on_the_page_and_go_on_with_the_whole_list() {
        let root = std::env::temp_dir().join(format!("riddim-find-{}", std::process::id()));
        let store = Store::open(root).unwrap();
        let song = |uri: &str, title: &str, artists: &str, album: &str| Track {
            uri: uri.into(),
            title: title.into(),
            artists: artists.into(),
            album: album.into(),
            ..Track::default()
        };
        let songs = [
            song("a", "Blue Monday", "New Order", "Substance"),
            song("b", "Monday Morning", "Fleetwood Mac", "Rumours"),
            song("c", "Dreams", "Fleetwood Mac", "Rumours"),
            song("d", "Age of Consent", "New Order", "Power"),
        ];
        store.write(LIKED_SONGS, &songs).unwrap();
        store.write("one", &[named("Mondays")]).unwrap();
        let mut window = Window::open(&store);
        let (_asked, mut commands, _events) = listen_to_all(&mut window.app);
        window.app.page_turned -= Duration::from_secs(1);
        // The song that plays is named in the player too.
        let shown = |window: &Window| -> String {
            let is_listed = |song: &&Track| {
                let mut texts = window.texts.iter();
                texts.any(|(text, place)| *text == song.title && place.y < 732.0 - PLAYER_HEIGHT)
            };
            let listed = songs.iter().filter(is_listed);
            listed.map(|song| song.uri.as_str()).collect()
        };
        assert_eq!(window.find(finding::NAME), None);

        call_find_field(&mut window);
        assert!(find_field_is_focused(&window));
        assert!(window.find(finding::NAME).is_some());
        let search = window.context.read_response(Id::unique("search"));
        assert!(!search.is_some_and(|search| search.has_focus()));
        type_text(&mut window, "MONDAY");
        assert_eq!(shown(&window), "ab");
        type_text(&mut window, "  rumours");
        assert_eq!(shown(&window), "b", "the album counts too");

        let found = window.find("Monday Morning").unwrap();
        window.click(found);
        window.click(found);
        assert_eq!(played(&mut commands), [("abcd".to_owned(), 1)]);
        window.settle();
        assert_eq!(shown(&window), "b", "it stays while the song plays");

        call_find_field(&mut window);
        type_text(&mut window, "new order");
        assert_eq!(shown(&window), "ad", "what was typed before is replaced");
        let first = window.find("Blue Monday").unwrap();
        window.click(first);
        window.keys(vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(window.app.selected, Some(3), "past those that are hidden");
        window.keys(vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(window.app.selected, Some(3));
        window.keys(vec![key(Key::ArrowUp, Modifiers::NONE)]);
        assert_eq!(window.app.selected, Some(0));

        call_find_field(&mut window);
        type_text(&mut window, "<script>%.*\\ 🎵");
        assert_eq!(shown(&window), "");
        assert!(window.find("Nothing found").is_some());
        window.draw(vec![key(Key::Escape, Modifiers::NONE)]);
        window.settle();
        assert_eq!(shown(&window), "abcd");
        assert_eq!(window.find(finding::NAME), None, "the field is gone");
        assert!(window.find("Songs").is_some());

        call_find_field(&mut window);
        type_text(&mut window, "monday");
        window.app.open(Page::Songs(List {
            uri: "one".into(),
            name: "One".into(),
        }));
        window.settle();
        assert!(window.find("Mondays").is_some());
        assert!(!find_field_is_focused(&window), "another page starts anew");
        window.app.open(Page::Songs(List::liked_songs()));
        window.settle();
        assert_eq!(shown(&window), "abcd");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_button_beside_the_name_of_the_songs_opens_the_field_to_find_them() {
        let (store, mut window) = with_playlists("find-button");
        let one = window.find("One").unwrap();
        window.click(one);
        window.settle();
        let name = window.find("Songs").unwrap();
        let buttons = window.drawn(Vec2::splat(29.0));
        let is_beside = |button: &&Rect| {
            (button.center().y - name.y).abs() < 2.0
                && (0.0..40.0).contains(&(button.left() - name.x))
        };
        let glass = buttons.iter().find(is_beside).unwrap().center();
        window.click(glass);
        window.settle();
        assert!(find_field_is_focused(&window));
        assert_eq!(window.find("Songs"), None, "the field took its place");
        type_text(&mut window, "c");
        assert!(window.find("a").is_none() && window.find("c").is_some());

        let cross = window.drawn(Vec2::splat(29.0));
        let cross = cross.iter().find(|button| {
            (button.center().y - name.y).abs() < 2.0 && button.left() > name.x + 40.0
        });
        window.click(cross.unwrap().center());
        window.settle();
        assert!(window.find("a").is_some() && window.find("Songs").is_some());
        assert!(!find_field_is_focused(&window));

        window.click(glass);
        window.settle();
        window.click(pos2(700.0, 600.0));
        window.settle();
        assert!(window.find("Songs").is_some(), "an empty field closes");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn an_artists_songs_and_releases_are_found_by_song_and_album() {
        let root = std::env::temp_dir().join(format!("riddim-find-artist-{}", std::process::id()));
        let store = Store::open(root).unwrap();
        let mut window = Window::open(&store);
        let (_asked, events) = listen(&mut window.app);
        let artist = List {
            uri: "spotify:artist:joni".into(),
            name: "Joni".into(),
        };
        let song = |title: &str, album: &str| Track {
            uri: title.into(),
            title: title.into(),
            artists: "Joni".into(),
            album: album.into(),
            ..Track::default()
        };
        let songs = [song("Coyote", "Hejira"), song("River", "Blue")];
        store.write(&artist.uri, &songs).unwrap();
        window.app.open_from_here(Page::Songs(artist.clone()));
        let release = |name: &str, release| Album {
            uri: format!("spotify:album:{name}"),
            name: name.into(),
            release,
            ..Album::default()
        };
        let found = Found {
            albums: vec![
                release("Hejira LP", Release::Album),
                release("Blue LP", Release::Album),
                release("Blue Single", Release::Single),
            ],
            ..Found::default()
        };
        let list = artist.uri.clone();
        events.send(Event::Found { list, found }).unwrap();
        window.settle();
        assert!(window.find("Blue LP").is_some() && window.find("Singles").is_some());

        call_find_field(&mut window);
        type_text(&mut window, "hejira");
        assert!(window.find("Coyote").is_some(), "by its album");
        assert_eq!(window.find("River"), None);
        assert!(window.find("Hejira LP").is_some());
        assert_eq!(window.find("Blue LP"), None);
        assert_eq!(window.find("Singles"), None, "none of them is found");

        call_find_field(&mut window);
        type_text(&mut window, "joni");
        assert_eq!(window.find("Coyote"), None, "every song is by the artist");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn times_read_as_hours_minutes_and_seconds() {
        assert_eq!(time(Duration::ZERO), "0:00");
        assert_eq!(time(Duration::from_millis(65_999)), "1:05");
        assert_eq!(time(Duration::from_secs(3_599)), "59:59");
        assert_eq!(time(Duration::from_secs(3_665)), "1:01:05");
    }
}
