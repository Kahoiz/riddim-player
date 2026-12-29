//! Keeps Soloist playing what the queue says.

use std::{
    borrow::Cow,
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc::UnboundedReceiver, watch},
    task::JoinSet,
    time::sleep,
};

use crate::{
    installation::{Installation, NotDownloaded},
    media_keys::MediaKeys,
    model::{Links, List, Track},
    queue::{Action, Options, Queue, Queued, Repeat, SavedQueue},
    soloist::{self, Expired, KeyMissing, Soloist, Wanted},
    spotify::is_episode,
    store::Store,
    tone::Tone,
    worker::{Event, Events},
};

/// What played when the app was last open.
const LAST_PLAYED: &str = "last-played";
const LAST_PLAYED_LIST: &str = "last-played-list";
/// In hexadecimal digits.
const COVER_ID_LENGTH: usize = 40;
/// Where a song that began anew is told to be.
const BEGINNING_MS: u64 = 1500;
/// A step back from outside goes to the song before in the first second of a
/// song, and begins the song anew after that.
const STEPS_BACK_WITHIN: Duration = Duration::from_secs(1);
/// Soloist loads for about this long after Riddim moved within a song.
const SEEK_SETTLES_IN: Duration = Duration::from_secs(3);
/// How many songs Soloist is asked for while Riddim follows it.
const SONGS_TO_COME: usize = 20;
/// Before the longest crossfade begins, and before the record has to change for
/// it: only with the next song does Soloist tell whether the two overlap.
pub const HAND_OVER_BEFORE_END: Duration = Duration::from_secs(18);
/// The shortest crossfade. Less is a difference in how lengths are rounded.
const SHORTEST_OVERLAP: Duration = Duration::from_secs(1);
const HAND_OVER_CHECK: Duration = Duration::from_millis(500);
/// How much of a long list is shown as coming up.
const UPCOMING: usize = 50;
const RESTART_DELAY: Duration = Duration::from_secs(3);
/// Spares Spotify, and the disk when it is full.
const DOWNLOAD_AGAIN_AFTER: Duration = Duration::from_secs(60);
const CLOSED_CHECK: Duration = Duration::from_millis(100);

pub enum Command {
    Play {
        /// Its URI, or what else stands for it.
        list: String,
        songs: Vec<Track>,
        index: usize,
    },
    /// Adds the songs `list` does not have yet, if it still plays.
    Extend {
        list: String,
        songs: Vec<Track>,
    },
    Resume,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek(Duration),
    Volume(u8),
    Shuffle(bool),
    Repeat(Repeat),
    PlayNext(Track),
    /// In front of the queued song `before`, or last for `None`.
    AddToQueue {
        song: Track,
        before: Option<u64>,
    },
    MoveQueued {
        id: u64,
        before: Option<u64>,
    },
    RemoveQueued(u64),
    /// Together, in the order they have, so that no state in between plays.
    MoveSeveralQueued {
        ids: Vec<u64>,
        before: Option<u64>,
    },
    RemoveSeveralQueued(Vec<u64>),
    ClearQueue,
    PlayQueued(u64),
    /// The song `uri` at a place in the play order.
    PlayInList {
        place: usize,
        uri: String,
    },
}

/// What another device or app asked Soloist for, which Riddim does itself.
#[derive(Debug)]
enum Step {
    Next,
    Back,
}

/// What plays after the current song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpNext {
    pub queued: Vec<Queued>,
    pub list: Vec<Upcoming>,
    /// What `list` is from.
    pub source: Option<String>,
    /// Another device or app chose the music, and Soloist decides what is
    /// next: it can be seen here, but not changed.
    pub follows: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Upcoming {
    /// In the play order.
    pub place: usize,
    pub song: Track,
}

/// Where playback stood at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub playing: bool,
    pub position: Duration,
    pub at: Instant,
    /// How much faster than time the position moves, as podcasts can.
    pub speed: f32,
}

impl Clock {
    pub fn now(&self) -> Duration {
        if self.playing {
            self.position + self.at.elapsed().mul_f32(self.speed)
        } else {
            self.position
        }
    }
}

#[derive(Clone, Debug)]
pub struct Playback {
    pub track: Track,
    /// What it was started from. `None` for a song the user queued, and for what
    /// another device chose.
    pub list: Option<String>,
    pub clock: Clock,
    pub volume: u8,
    /// Riddim makes the sound, and not another device.
    pub is_here: bool,
    /// Of the sound, unless Soloist does not know it.
    pub quality: Option<String>,
    /// How long the end of the song plays together with the next one. `None`
    /// until Soloist tells, which it does not for songs that go on without a
    /// gap, as on albums that are mixed that way.
    pub overlap: Option<Duration>,
}

impl Playback {
    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.track.duration_ms)
    }
}

/// From when the app was last open.
pub struct LastTime {
    pub store: Store,
    pub options: Options,
    pub volume: Option<u8>,
}

/// Where the list that played last was left. Written with every song.
#[derive(Serialize, Deserialize)]
struct LastPlayed<'a> {
    /// `None` from before Riddim kept it.
    #[serde(default)]
    list: Option<Cow<'a, str>>,
    /// Only from before the songs had a file of their own. The order they play
    /// in is in the queue then.
    #[serde(default, skip_serializing)]
    songs: Option<Vec<Track>>,
    queue: SavedQueue,
    position: Duration,
}

/// The songs of that list, which can be thousands. Written when they change.
#[derive(Serialize, Deserialize)]
struct LastList<'a> {
    songs: Cow<'a, [Track]>,
    /// See `Queue`.
    order: Cow<'a, [usize]>,
}

impl LastList<'_> {
    /// The same for the same songs in the same order.
    fn print(&self) -> u64 {
        let mut print = DefaultHasher::new();
        for song in self.songs.iter() {
            song.uri.hash(&mut print);
        }
        self.order.hash(&mut print);
        print.finish()
    }
}

pub async fn run(
    installation: Installation,
    mut commands: UnboundedReceiver<Command>,
    events: Events,
    last_time: LastTime,
    mut media_keys: Option<MediaKeys>,
    mut wanted: watch::Receiver<Wanted>,
    mut tones: watch::Receiver<Tone>,
) {
    let mut kept = Kept::from(&last_time);
    let LastTime {
        store, mut volume, ..
    } = last_time;
    if let Some(playback) = &kept.shown {
        tell(playback, &events, &mut media_keys);
    }
    let mut saved_key = None;
    // The channel closes with the app.
    while !commands.is_closed() {
        let mut now_wanted = wanted.borrow_and_update().clone();
        now_wanted
            .new_key
            .take_if(|key| saved_key.as_ref() == Some(key));
        let started = tokio::select! {
            started = start(&installation, &now_wanted, volume, &events) => started,
            () = closed(&commands) => return,
        };
        match &started {
            Ok(_) => {
                saved_key = now_wanted.new_key.or(saved_key);
                events.send(Event::ApiKey(true));
            }
            Err(error) if error.is::<KeyMissing>() => events.send(Event::ApiKey(false)),
            Err(_) => {}
        }
        let result = match started {
            Ok(mut soloist) => {
                let tone = *tones.borrow_and_update();
                if let Err(error) = soloist.equalize(&now_wanted.sound, tone) {
                    log::error!("{error:#}");
                }
                // Dropping it stops the download.
                let mut renewal = JoinSet::new();
                renewal.spawn(renew(installation.clone()));
                let before = std::mem::take(&mut kept);
                let mut player = Player::new(soloist, &events, &store, before, &mut media_keys);
                let result = player.run(&mut commands, &mut wanted, &mut tones).await;
                player.save();
                volume = player.volume.or(volume);
                if let Ok(End::Restart) = result {
                    let stopped;
                    (kept, stopped) = player.leave().await;
                    stopped.map(|()| End::Restart)
                } else {
                    // Soloist is gone, and nothing plays any more.
                    if result.is_err()
                        && let Some(mut shown) = player.shown.clone()
                        && shown.clock.playing
                    {
                        shown.clock = stopped_at(shown.clock.now());
                        events.send(Event::Playback(shown));
                    }
                    let queued = player.queue.queued().cloned().collect();
                    kept.queue = Queue::with_queued(player.queue.options(), queued);
                    result
                }
            }
            Err(error) => Err(error),
        };
        let delay = match result {
            Ok(End::Closed) => return,
            Ok(End::Restart) => continue,
            Err(error) => {
                log::error!("player: {error:#}");
                events.send(Event::PlayerProblem(Some(format!("{error:#}"))));
                if error.is::<NotDownloaded>() {
                    DOWNLOAD_AGAIN_AFTER
                } else {
                    RESTART_DELAY
                }
            }
        };
        tokio::select! {
            () = sleep(delay) => {}
            () = closed(&commands) => return,
            // Another device or a key may be all it takes.
            Ok(()) = wanted.changed() => {}
        }
    }
}

/// Gets Soloist first when there is none, or when it has expired.
async fn start(
    installation: &Installation,
    wanted: &Wanted,
    volume: Option<u8>,
    events: &Events,
) -> Result<Soloist> {
    if let Err(error) = installation.switch_to_next() {
        log::warn!("switching to a newer Soloist: {error:#}");
    }
    if installation.is_missing() {
        get_soloist(installation, events).await?;
    }
    match start_with_key(installation, wanted, volume, events).await {
        Err(error) if error.is::<Expired>() => {
            get_soloist(installation, events).await?;
            start_with_key(installation, wanted, volume, events).await
        }
        started => started,
    }
}

/// Saves the key first, if there is a new one.
async fn start_with_key(
    installation: &Installation,
    wanted: &Wanted,
    volume: Option<u8>,
    events: &Events,
) -> Result<Soloist> {
    if let Some(key) = &wanted.new_key {
        soloist::save_key(installation.directory(), key).await?;
        events.send(Event::ApiKey(true));
    }
    Soloist::start(installation.directory(), wanted, volume).await
}

async fn get_soloist(installation: &Installation, events: &Events) -> Result<()> {
    events.send(Event::PlayerProblem(Some(
        "Downloading Soloist, Spotify's own player, which makes the sound.".into(),
    )));
    installation.download().await?;
    installation.switch_to_next()
}

async fn renew(installation: Installation) {
    if let Err(error) = installation.renew().await {
        log::warn!("renewing Soloist: {error:#}");
    }
}

/// Ends when the app closes.
async fn closed(commands: &UnboundedReceiver<Command>) {
    while !commands.is_closed() {
        sleep(CLOSED_CHECK).await;
    }
}

enum End {
    Closed,
    /// To make the sound in another way, or with another key.
    Restart,
}

/// What outlives a restart that was asked for.
#[derive(Default)]
struct Kept {
    queue: Queue,
    list: Option<String>,
    songs: Vec<Track>,
    shown: Option<Playback>,
    left: Option<Left>,
}

impl Kept {
    /// The song waits until it is resumed.
    fn from(last_time: &LastTime) -> Self {
        let nothing = Self {
            queue: Queue::new(last_time.options),
            ..Self::default()
        };
        let store = &last_time.store;
        let Some(mut played) = store.read::<LastPlayed>(LAST_PLAYED) else {
            return nothing;
        };
        let songs = match played.songs.take() {
            Some(songs) => songs,
            None => {
                let Some(last) = store.read::<LastList>(LAST_PLAYED_LIST) else {
                    return nothing;
                };
                played.queue.put_order(last.order.into_owned());
                last.songs.into_owned()
            }
        };
        let list = played.list.map(Cow::into_owned);
        let uris = songs.iter().map(|song| song.uri.clone()).collect();
        let Some(queue) = Queue::from_saved(last_time.options, uris, played.queue) else {
            log::warn!("ignoring what played last, as it is damaged");
            return nothing;
        };
        let playing = queue.current().and_then(|uri| song(&queue, &songs, uri));
        let Some(track) = playing.cloned() else {
            return Self { queue, ..nothing };
        };
        let has_ended = played.position >= Duration::from_millis(track.duration_ms);
        let position = if has_ended {
            Duration::ZERO
        } else {
            played.position
        };
        Self {
            shown: Some(Playback {
                track,
                list: list.clone().filter(|_| queue.plays_from_list()),
                clock: stopped_at(position),
                volume: last_time.volume.unwrap_or(100),
                is_here: true,
                quality: None,
                overlap: None,
            }),
            queue,
            list,
            songs,
            left: Some(Left {
                position,
                playing: false,
            }),
        }
    }
}

/// Where a song was when Soloist was stopped.
#[derive(Clone, Copy)]
struct Left {
    position: Duration,
    playing: bool,
}

struct Player<'a> {
    soloist: Soloist,
    events: &'a Events,
    store: &'a Store,
    media_keys: &'a mut Option<MediaKeys>,
    queue: Queue,
    /// What the queue was started from.
    list: Option<String>,
    /// Details of the songs in the queue.
    songs: Vec<Track>,
    active: bool,
    /// Of this Soloist, once it is known.
    volume: Option<u8>,
    shown: Option<Playback>,
    /// The song has yet to go on after a restart.
    left: Option<Left>,
    /// The songs in Soloist's own queue, which it keeps when it starts again.
    waiting_in_soloist: Vec<String>,
    /// All that Soloist will play next, which is shown while Riddim follows.
    coming_in_soloist: Vec<Track>,
    /// Whether Soloist was asked for it since Riddim began to follow.
    asked_what_comes: bool,
    /// Soloist was asked for more of it than it tells by itself, and has
    /// not answered yet.
    awaits_what_comes: bool,
    /// Soloist said that it loads a song, and has not told of the song since.
    loads: bool,
    /// Soloist was asked not to repeat what it plays, and has not said that
    /// it does no longer.
    asked_not_to_repeat: bool,
    /// When Riddim last moved within the song, which makes Soloist load too.
    sought_at: Option<Instant>,
    /// How Soloist shuffles and repeats, as the window was last told while
    /// Riddim follows.
    options_told: Option<Options>,
    /// It has yet to say which those are, for a song that has just begun.
    asks_for_queue: bool,
    /// Where the song that was asked for is to start, unless at its beginning.
    starts_at: Option<Duration>,
    /// The song Soloist was last told whether to repeat.
    repeat_told_for: Option<String>,
    /// What the window was last told comes next.
    up_next_told: Option<UpNext>,
    /// The song that played when the queue was last saved.
    saved_at: Option<String>,
    /// The print of the list that was last saved.
    saved_list: Option<u64>,
    /// Whether the window was last told that the equalizer hears nothing.
    deafness_told: Option<bool>,
}

impl<'a> Player<'a> {
    fn new(
        soloist: Soloist,
        events: &'a Events,
        store: &'a Store,
        kept: Kept,
        media_keys: &'a mut Option<MediaKeys>,
    ) -> Self {
        Self {
            soloist,
            events,
            store,
            media_keys,
            queue: kept.queue,
            list: kept.list,
            songs: kept.songs,
            active: false,
            volume: None,
            shown: kept.shown,
            left: kept.left,
            waiting_in_soloist: Vec::new(),
            coming_in_soloist: Vec::new(),
            asked_what_comes: false,
            awaits_what_comes: false,
            loads: false,
            asked_not_to_repeat: false,
            sought_at: None,
            options_told: None,
            asks_for_queue: false,
            starts_at: None,
            repeat_told_for: None,
            up_next_told: None,
            saved_at: None,
            saved_list: None,
            deafness_told: None,
        }
    }

    async fn run(
        &mut self,
        commands: &mut UnboundedReceiver<Command>,
        wanted: &mut watch::Receiver<Wanted>,
        tones: &mut watch::Receiver<Tone>,
    ) -> Result<End> {
        self.soloist
            .send(json!({"command": "get_auth_state"}))
            .await?;
        let mut check = tokio::time::interval(HAND_OVER_CHECK);
        loop {
            self.tell_up_next();
            if self.queue.current() != self.saved_at.as_deref() {
                self.save();
            }
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.obey(command).await?,
                    None => return Ok(End::Closed),
                },
                Ok(()) = wanted.changed() => return Ok(End::Restart),
                Ok(()) = tones.changed() => {
                    self.soloist.set_tone(*tones.borrow_and_update());
                }
                event = self.soloist.next_event() => self.hear(&event?).await?,
                _ = check.tick() => {
                    self.start_clock_over();
                    self.tell_deafness();
                    if self.is_near_end() {
                        let action = self.queue.hand_over();
                        self.act(action).await?;
                    }
                }
            }
        }
    }

    async fn leave(mut self) -> (Kept, Result<()>) {
        if self.active {
            self.left = self.leaves_at();
        }
        if let (Some(left), Some(mut shown)) = (self.left, self.shown.clone()) {
            shown.clock = stopped_at(left.position);
            self.show(shown);
        }
        self.queue.player_restarted();
        let kept = Kept {
            queue: self.queue,
            list: self.list,
            songs: self.songs,
            shown: self.shown,
            left: self.left,
        };
        (kept, self.soloist.stop().await)
    }

    /// Where our song is now.
    fn leaves_at(&self) -> Option<Left> {
        self.queue.current()?;
        if self.left.is_some() {
            return self.left;
        }
        if self.queue.is_awaiting() {
            return Some(Left {
                position: self.starts_at.unwrap_or_default(),
                playing: true,
            });
        }
        self.shown.as_ref().map(|shown| Left {
            position: shown.clock.now(),
            playing: shown.clock.playing,
        })
    }

    /// For the next time the app is open.
    fn save(&mut self) {
        self.saved_at = self.queue.current().map(str::to_owned);
        let songs: &[Track] = if self.queue.has_list() {
            &self.songs
        } else {
            &[]
        };
        let mut queue = self.queue.to_saved();
        let last = LastList {
            songs: songs.into(),
            order: queue.take_order().into(),
        };
        let print = last.print();
        if self.saved_list != Some(print) {
            match self.store.write(LAST_PLAYED_LIST, &last) {
                Ok(()) => self.saved_list = Some(print),
                Err(error) => log::error!("the list that played last: {error:#}"),
            }
        }
        let played = LastPlayed {
            list: self.list.as_deref().map(Cow::from),
            songs: None,
            queue,
            position: self
                .leaves_at()
                .map(|left| left.position)
                .unwrap_or_default(),
        };
        if let Err(error) = self.store.write(LAST_PLAYED, &played) {
            log::error!("what played last: {error:#}");
        }
    }

    /// Plays the song from where it was before a restart.
    async fn go_on(&mut self) -> Result<()> {
        let Some(left) = self.left.take() else {
            return Ok(());
        };
        let action = self.queue.replay();
        self.act(action).await?;
        self.starts_at = Some(left.position);
        Ok(())
    }

    async fn obey(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Play { list, songs, index } => {
                let uris = songs.iter().map(|song| song.uri.clone()).collect();
                self.list = Some(list);
                self.songs = songs;
                let action = self.queue.start(uris, index);
                self.act(action).await
            }
            Command::Extend { list, songs } => {
                if self.list.as_ref() != Some(&list) || !self.queue.has_list() {
                    return Ok(());
                }
                let known: HashSet<&str> =
                    self.songs.iter().map(|song| song.uri.as_str()).collect();
                let new: Vec<Track> = songs
                    .into_iter()
                    .filter(|song| !known.contains(song.uri.as_str()))
                    .collect();
                let uris = new.iter().map(|song| song.uri.clone()).collect();
                self.songs.extend(new);
                self.edit(|queue| queue.extend(uris)).await
            }
            // What another device or app chose is Soloist's to shuffle, to
            // repeat and to add to: Riddim's own order is not what plays.
            Command::Shuffle(shuffle) if self.queue.follows() => {
                self.soloist
                    .send(json!({"command": "set_shuffle", "enabled": shuffle}))
                    .await
            }
            Command::Repeat(repeat) if self.queue.follows() => self.repeat_in_soloist(repeat).await,
            Command::PlayNext(song) | Command::AddToQueue { song, .. } if self.queue.follows() => {
                self.queue_in_soloist(&song.uri).await
            }
            // What another device or app chose is Soloist's to skip in.
            Command::Next if self.queue.follows() => {
                self.soloist.send(json!({"command": "skip_next"})).await
            }
            Command::Previous if self.queue.follows() => {
                self.soloist.send(json!({"command": "skip_prev"})).await
            }
            Command::Next => {
                let action = self.queue.next();
                self.show_chosen(&action);
                self.act(action).await
            }
            Command::Previous => {
                let action = self.queue.previous();
                self.show_chosen(&action);
                self.act(action).await
            }
            Command::Toggle => {
                let playing = self.shown.as_ref().is_some_and(|shown| shown.clock.playing);
                let command = if playing {
                    Command::Pause
                } else {
                    Command::Resume
                };
                Box::pin(self.obey(command)).await
            }
            Command::Shuffle(shuffle) => {
                self.queue.set_shuffle(shuffle);
                Ok(())
            }
            Command::PlayNext(song) => self.edit(|queue| queue.add_first(song)).await,
            Command::AddToQueue { song, before } => {
                self.edit(|queue| queue.add(song, before)).await
            }
            Command::MoveQueued { id, before } => {
                self.edit(|queue| queue.move_queued(id, before)).await
            }
            Command::RemoveQueued(id) => self.edit(|queue| queue.remove(id)).await,
            Command::MoveSeveralQueued { ids, before } => {
                self.edit(|queue| queue.move_several(&ids, before)).await
            }
            Command::RemoveSeveralQueued(ids) => {
                self.edit(|queue| queue.remove_several(&ids)).await
            }
            Command::ClearQueue => self.edit(Queue::clear).await,
            Command::PlayQueued(id) => {
                let action = self.queue.play_queued(id);
                self.act(action).await
            }
            Command::PlayInList { place, uri } => {
                let action = self.queue.play_in_list(place, &uri);
                self.act(action).await
            }
            Command::Repeat(repeat) => {
                self.queue.set_repeat(repeat);
                if self.active {
                    self.tell_repeat().await?;
                }
                Ok(())
            }
            Command::Resume if self.left.is_some() => self.go_on().await,
            Command::Resume => {
                self.activate().await?;
                self.soloist.send(json!({"command": "play"})).await
            }
            Command::Pause if self.left.is_some() => {
                self.left = self.left.map(|left| Left {
                    playing: false,
                    ..left
                });
                Ok(())
            }
            Command::Pause => self.soloist.send(json!({"command": "pause"})).await,
            Command::Seek(position) if self.left.is_some() => {
                self.left = self.left.map(|left| Left { position, ..left });
                if let Some(mut shown) = self.shown.clone() {
                    shown.clock = stopped_at(position);
                    self.show(shown);
                }
                Ok(())
            }
            Command::Seek(position) if self.starts_at.is_some() => {
                self.starts_at = Some(position);
                Ok(())
            }
            Command::Seek(position) => self.seek(position).await,
            Command::Volume(volume) => {
                if self.active || self.left.is_some() {
                    self.volume = Some(volume);
                }
                // What is shown is told again with every position, and Soloist
                // tells a new volume apart from the song.
                if let Some(shown) = &mut self.shown {
                    shown.volume = volume;
                }
                self.soloist
                    .send(json!({"command": "set_volume", "volume": volume}))
                    .await
            }
        }
    }

    async fn seek(&mut self, position: Duration) -> Result<()> {
        self.sought_at = Some(Instant::now());
        let position_ms = position.as_millis() as u64;
        self.soloist
            .send(json!({"command": "seek", "position_ms": position_ms}))
            .await
    }

    /// Changes the queued songs. A list of one song repeats only without them.
    async fn edit(&mut self, change: impl FnOnce(&mut Queue)) -> Result<()> {
        let repeated = self.queue.repeats_current();
        change(&mut self.queue);
        if self.active && self.queue.repeats_current() != repeated {
            self.tell_repeat().await?;
        }
        Ok(())
    }

    /// While Riddim follows: what Soloist will play, as it last told.
    fn tell_what_comes(&mut self) {
        let told = self.up_next_told.as_ref();
        let coming = &self.coming_in_soloist;
        let is_told = told.is_some_and(|told| {
            told.follows
                && told.list.len() == coming.len()
                && told
                    .list
                    .iter()
                    .zip(coming)
                    .all(|(told, song)| told.song == *song)
        });
        if is_told {
            return;
        }
        let upcoming = |(place, song): (usize, &Track)| Upcoming {
            place,
            song: song.clone(),
        };
        let up_next = UpNext {
            queued: Vec::new(),
            list: coming.iter().enumerate().map(upcoming).collect(),
            source: None,
            follows: true,
        };
        self.events.send(Event::UpNext(up_next.clone()));
        self.up_next_told = Some(up_next);
    }

    fn tell_up_next(&mut self) {
        if self.queue.follows() {
            return self.tell_what_comes();
        }
        // On every turn of the loop, so nothing is copied to find out that
        // nothing changed.
        let songs = &self.songs;
        let upcoming = self.queue.rest_of_list().take(UPCOMING);
        let mut upcoming = upcoming.filter_map(|(place, index)| Some((place, songs.get(index)?)));
        let is_told = self.up_next_told.as_ref().is_some_and(|told| {
            !told.follows
                && told.source == self.list
                && told.queued.iter().eq(self.queue.queued())
                && told
                    .list
                    .iter()
                    .all(|told| upcoming.next() == Some((told.place, &told.song)))
                && upcoming.next().is_none()
        });
        if is_told {
            return;
        }
        let list = self
            .queue
            .rest_of_list()
            .take(UPCOMING)
            .filter_map(|(place, index)| {
                let song = self.songs.get(index)?.clone();
                Some(Upcoming { place, song })
            })
            .collect();
        let queued = self.queue.queued().cloned().collect();
        let source = self.list.clone();
        let up_next = UpNext {
            queued,
            list,
            source,
            follows: false,
        };
        self.events.send(Event::UpNext(up_next.clone()));
        self.up_next_told = Some(up_next);
    }

    async fn act(&mut self, action: Option<Action>) -> Result<()> {
        let Some(action) = action else {
            return Ok(());
        };
        let command = match action {
            Action::Play(uri) => {
                self.left = None;
                self.starts_at = None;
                self.activate().await?;
                self.skip_leftover(&uri).await?;
                json!({"command": "play", "uri": uri})
            }
            // It would play twice.
            Action::AddToQueue(uri) if self.waiting_in_soloist.contains(&uri) => {
                log::info!("the next song is still in Soloist's queue");
                return Ok(());
            }
            Action::AddToQueue(uri) => json!({"command": "add_to_queue", "uri": uri}),
            Action::SkipNext => json!({"command": "skip_next"}),
            Action::Pause => json!({"command": "pause"}),
        };
        self.soloist.send(command).await
    }

    /// It would come before the song after `chosen`, which could then not be
    /// handed over to crossfade.
    async fn skip_leftover(&mut self, chosen: &str) -> Result<()> {
        let first = self.waiting_in_soloist.first();
        let is_unwanted = first.is_some_and(|first| first != chosen);
        if !self.active || !self.queue.has_leftover() || !is_unwanted {
            return Ok(());
        }
        self.soloist.send(json!({"command": "skip_next"})).await
    }

    /// Soloist cannot remove a song from its queue. When the first one is the
    /// song that has just begun, that one is used instead, or it would play twice.
    async fn hear_queue(&mut self, upcoming: &Value) -> Result<()> {
        self.waiting_in_soloist = waiting(upcoming);
        let coming = coming(upcoming);
        let is_all_asked_for = std::mem::take(&mut self.awaits_what_comes);
        if self.queue.follows() && !is_all_asked_for {
            // Soloist tells ten by itself. Until it has told more, the longer
            // list from before stays.
            self.ask_what_comes().await?;
            if self.coming_in_soloist.is_empty() {
                self.coming_in_soloist = coming;
            }
        } else {
            self.coming_in_soloist = coming;
        }
        let was_asked = std::mem::take(&mut self.asks_for_queue);
        if !was_asked {
            // An empty queue can also mean that its last song is about to play.
            return self.ask_for_overlap().await;
        }
        let Some(first) = self.waiting_in_soloist.first() else {
            self.queue.nothing_is_left_over();
            return Ok(());
        };
        let is_playing = self.active && !self.queue.is_awaiting();
        if !is_playing || self.queue.current() != Some(first.as_str()) {
            return Ok(());
        }
        let Some(shown) = self.shown.as_ref().filter(|shown| shown.clock.playing) else {
            return Ok(());
        };
        log::info!("the song that plays was in Soloist's queue too");
        self.starts_at = Some(shown.clock.now());
        // Soloist tells what is left once it has skipped.
        self.asks_for_queue = true;
        self.soloist.send(json!({"command": "skip_next"})).await
    }

    async fn ask_what_comes(&mut self) -> Result<()> {
        self.awaits_what_comes = true;
        let all = json!({"command": "get_queue", "limit": SONGS_TO_COME});
        self.soloist.send(all).await
    }

    async fn activate(&mut self) -> Result<()> {
        if self.active {
            return Ok(());
        }
        self.soloist.send(json!({"command": "activate"})).await
    }

    async fn tell_repeat(&mut self) -> Result<()> {
        let repeats = self.queue.repeats_current();
        self.soloist
            .send(json!({"command": "set_repeat_track", "enabled": repeats}))
            .await
    }

    /// Changes the screen before Soloist has caught up.
    fn show_chosen(&self, action: &Option<Action>) {
        if action.is_some()
            && let Some(uri) = self.queue.current()
            && let Some(song) = song(&self.queue, &self.songs, uri)
        {
            self.events.send(Event::Chosen {
                track: song.clone(),
                list: self.playing_list(),
            });
        }
    }

    /// The one the current song is from.
    fn playing_list(&self) -> Option<String> {
        self.list.clone().filter(|_| self.queue.plays_from_list())
    }

    async fn hear(&mut self, event: &Value) -> Result<()> {
        match event["type"].as_str().unwrap_or_default() {
            "auth_state" => return self.hear_sign_in(event).await,
            "playback_state" => return self.hear_playback(event).await,
            "position_sync" => return self.hear_position(&event["position"]).await,
            "volume_changed" => self.hear_volume(event),
            "playback_changed" => self.hear_status(event),
            "options_changed" => {
                self.hear_options(&event["options"]);
                return self.keep_from_repeating(&event["options"]).await;
            }
            "queue_changed" => return self.hear_queue(&event["upcoming"]).await,
            "error" => {
                let message = event["message"].as_str().unwrap_or("unknown problem");
                log::warn!("Soloist refused a command: {message}");
            }
            _ => {}
        }
        Ok(())
    }

    /// Soloist has only the one song Riddim gave it until that is about to
    /// end. As long as it repeats nothing, it stops for a skip from outside,
    /// by Spotify's own app or a phone, and loads the song anew for a step
    /// back. Riddim then goes where its own buttons would: on to the next
    /// song, and back to the one before if the song had only just begun.
    /// Later in a song a step back begins it anew, which Soloist has done.
    fn is_stepped_back_from_outside(&mut self, state: &Value) -> bool {
        let loaded = std::mem::take(&mut self.loads);
        let begins = state["position"]["position_ms"].as_u64();
        let begins = begins.is_some_and(|position_ms| position_ms < BEGINNING_MS);
        let song = state["item"]["uri"].as_str();
        let is_the_same = song.is_some() && song == self.queue.last_reported();
        let had_just_begun = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.clock.now() < STEPS_BACK_WITHIN);
        loaded && begins && is_the_same && had_just_begun && self.can_be_stepped()
    }

    /// Whether what Soloist does to the song by itself can be a step from
    /// outside: not while Riddim asked for a song or moved within one, not
    /// for a song that repeats, and not at its end, where the next song is in
    /// Soloist's queue already.
    fn can_be_stepped(&self) -> bool {
        let is_ours = self.active && self.queue.current().is_some() && !self.queue.is_awaiting();
        let was_sought = self
            .sought_at
            .is_some_and(|at| at.elapsed() < SEEK_SETTLES_IN);
        let was_within = self
            .shown
            .as_ref()
            .is_some_and(|shown| !is_near_end(&shown.clock, shown.duration()));
        is_ours && was_within && !was_sought && !self.queue.repeats_current()
    }

    /// A Soloist that repeats what it plays begins the song anew for a skip
    /// too, and tells a step back early in a song like a skip. Another device
    /// may have switched that on, so it is switched off while Riddim leads.
    async fn keep_from_repeating(&mut self, options: &Value) -> Result<()> {
        let repeats = options["repeat"] == "context";
        let leads = self.active && self.queue.current().is_some();
        if !repeats || !leads {
            self.asked_not_to_repeat = false;
            return Ok(());
        }
        if std::mem::replace(&mut self.asked_not_to_repeat, true) {
            return Ok(());
        }
        self.soloist
            .send(json!({"command": "set_repeat_context", "enabled": false}))
            .await
    }

    /// Goes where Riddim's own button would. At either end of the list the
    /// song goes on from its start.
    async fn step(&mut self, step: Step) -> Result<bool> {
        log::info!("from outside Riddim: {step:?}");
        let action = match step {
            Step::Next => self.queue.next(),
            Step::Back => self.queue.previous(),
        };
        let is_done = action.is_some();
        self.show_chosen(&action);
        self.act(action).await?;
        Ok(is_done)
    }

    /// Soloist says that it loads before it begins a song, anew or not.
    fn hear_status(&mut self, event: &Value) {
        self.loads = event["status"] == "buffering";
    }

    /// The window shows them in place of its own while Riddim follows. They
    /// are told once, and again when they change or Riddim follows anew.
    fn hear_options(&mut self, options: &Value) {
        if !self.queue.follows() {
            self.options_told = None;
            return;
        }
        let Some(options) = options_of(options) else {
            return;
        };
        if self.options_told != Some(options) {
            self.options_told = Some(options);
            self.events.send(Event::FollowedOptions(options));
        }
    }

    /// Soloist has a switch for each kind of repeat, and one alone is on.
    async fn repeat_in_soloist(&mut self, repeat: Repeat) -> Result<()> {
        let (all, one) = (repeat == Repeat::All, repeat == Repeat::One);
        // The one that goes off comes first, so that both are never on.
        let mut switches = [("set_repeat_context", all), ("set_repeat_track", one)];
        switches.sort_by_key(|(_, is_on)| *is_on);
        for (command, is_on) in switches {
            self.soloist
                .send(json!({"command": command, "enabled": is_on}))
                .await?;
        }
        Ok(())
    }

    /// At the end of what is queued there, as Soloist can put it nowhere else.
    async fn queue_in_soloist(&mut self, song: &str) -> Result<()> {
        if is_episode(song) {
            log::warn!("Soloist takes only songs in its queue, not {song}");
            return Ok(());
        }
        self.soloist
            .send(json!({"command": "add_to_queue", "uri": song}))
            .await
    }

    /// Changed here, or on the device that plays.
    fn hear_volume(&mut self, event: &Value) {
        if !event["volume"].is_u64() {
            return;
        }
        let volume = volume(event);
        if self.active {
            self.volume = Some(volume);
        }
        if let Some(mut shown) = self.shown.clone().filter(|shown| shown.volume != volume) {
            shown.volume = volume;
            self.show(shown);
        }
    }

    async fn hear_sign_in(&mut self, event: &Value) -> Result<()> {
        let signed_in = event["logged_in"] == true;
        self.events.send(Event::PlayerProblem((!signed_in).then(|| {
            let name = soloist::device_name();
            format!("In Spotify, open the device list and choose \"{name}\" once.")
        })));
        if signed_in && self.left.is_some_and(|left| left.playing) {
            self.go_on().await?;
        }
        Ok(())
    }

    async fn hear_playback(&mut self, state: &Value) -> Result<()> {
        self.active = state["is_active"] == true;
        if self.is_stepped_back_from_outside(state) && self.step(Step::Back).await? {
            return Ok(());
        }
        if self.active {
            self.volume = Some(volume(state));
        }
        let playing = state["status"] == "playing";
        if self.left.is_some() {
            if !playing {
                return Ok(());
            }
            // Another device plays by now.
            self.left = None;
        }
        let Some(mut track) = track(&state["item"]) else {
            // Soloist stops for a skip from outside, as it has no other song.
            if state["status"] == "idle" && self.can_be_stepped() && self.step(Step::Next).await? {
                return Ok(());
            }
            return self.go_on_after_end().await;
        };
        let was_asked_for = self.queue.is_awaiting() && self.queue.expected().is_none();
        let action = if self.active && self.is_unexpected(&track) {
            self.queue.reported_unexpected(&track.uri)
        } else {
            self.queue.reported(&track.uri)
        };
        self.act(action).await?;

        if self.queue.is_awaiting() {
            return Ok(());
        }
        // Soloist tells what comes when it changes, which it may have done
        // before Riddim began to follow.
        let follows = self.queue.follows();
        if follows && !std::mem::replace(&mut self.asked_what_comes, follows) {
            self.ask_what_comes().await?;
        }
        self.asked_what_comes = follows;
        self.hear_options(&state["options"]);
        self.keep_from_repeating(&state["options"]).await?;
        if was_asked_for {
            self.asks_for_queue = true;
            self.soloist.send(json!({"command": "get_queue"})).await?;
        }
        // The list the user is looking at knows the song by the queue's URI,
        // and the library knows more about it than Soloist does.
        if let Some(uri) = self.queue.current() {
            uri.clone_into(&mut track.uri);
        }
        let plays_for = Duration::from_millis(track.duration_ms);
        if let Some(known) = song(&self.queue, &self.songs, &track.uri) {
            track = known.as_played(track);
        }
        let overlap = overlap(&track, plays_for);
        let repeats = state["options"]["repeat"] == "track";
        let is_told = self.repeat_told_for.as_ref() == Some(&track.uri);
        if self.active
            && self.queue.current().is_some()
            && repeats != self.queue.repeats_current()
            && !is_told
        {
            self.repeat_told_for = Some(track.uri.clone());
            self.tell_repeat().await?;
        }
        let mut clock = clock(&state["position"], playing, unix_ms()?);
        if let Some(position) = self.starts_at.take() {
            self.seek(position).await?;
            clock.position = position;
        }
        self.notice_start_over(&clock);
        self.show(Playback {
            track,
            list: self.playing_list(),
            clock,
            volume: volume(state),
            is_here: self.active,
            quality: quality(&state["audio_quality"]),
            overlap,
        });
        Ok(())
    }

    /// Soloist decides whether two songs overlap once it has the next one, and
    /// tells by the length of the one that plays, but only when it is asked.
    async fn ask_for_overlap(&mut self) -> Result<()> {
        let is_unknown = self.shown.as_ref().is_some_and(|it| it.overlap.is_none());
        if !self.active || !is_unknown || self.waiting_in_soloist.is_empty() {
            return Ok(());
        }
        self.soloist.send(json!({"command": "get_state"})).await
    }

    fn is_unexpected(&self, reported: &Track) -> bool {
        let Some(uri) = self.queue.expected() else {
            return false;
        };
        let queued = self.queue.queued().map(|queued| &queued.song);
        let expected = queued
            .chain(self.queue.playing_queued())
            .chain(&self.songs)
            .find(|song| song.uri == uri);
        self.queue.current() != Some(&reported.uri)
            && expected.is_some_and(|expected| !is_release_of(reported, expected))
    }

    /// Soloist plays nothing. It says so when a song has ended with none to follow.
    async fn go_on_after_end(&mut self) -> Result<()> {
        let is_at_end = self.shown.as_ref().is_some_and(|shown| {
            !self.queue.is_awaiting() && is_near_end(&shown.clock, shown.duration())
        });
        if !self.active || !is_at_end {
            return Ok(());
        }
        let action = self.queue.ended();
        self.show_chosen(&action);
        self.act(action).await
    }

    async fn hear_position(&mut self, position: &Value) -> Result<()> {
        // Soloist starts at zero, wherever the song that waits was left.
        if self.left.is_some() || self.queue.is_awaiting() {
            return Ok(());
        }
        if let Some(mut shown) = self.shown.clone() {
            shown.clock = clock(position, shown.clock.playing, unix_ms()?);
            if let Some(position) = self.starts_at.take() {
                self.seek(position).await?;
                shown.clock.position = position;
            }
            self.notice_start_over(&shown.clock);
            self.show(shown);
        }
        self.ask_for_overlap().await
    }

    /// Soloist reports the same song twice in a row only with its position.
    fn notice_start_over(&mut self, clock: &Clock) {
        let Some(shown) = &self.shown else {
            return;
        };
        let was_near_end = is_near_end(&shown.clock, shown.duration());
        if was_near_end && !is_near_end(clock, shown.duration()) {
            self.queue.started_over();
        }
    }

    /// Soloist may not say so when it starts a song over.
    fn start_clock_over(&mut self) {
        let starts_over = self.queue.repeats_current() || self.queue.is_current_handed_over();
        if !starts_over || self.queue.is_awaiting() {
            return;
        }
        if let Some(mut shown) = self.shown.clone()
            && shown.clock.playing
            && let Some(position) = shown.clock.now().checked_sub(shown.duration())
        {
            shown.clock = Clock {
                playing: true,
                position,
                at: Instant::now(),
                speed: shown.clock.speed,
            };
            self.queue.started_over();
            self.show(shown);
        }
    }

    fn show(&mut self, playback: Playback) {
        tell(&playback, self.events, self.media_keys);
        self.shown = Some(playback);
    }

    fn tell_deafness(&mut self) {
        let is_playing = self.shown.as_ref().is_some_and(|it| it.clock.playing);
        let is_deaf = self.soloist.is_unheard();
        if is_playing && self.deafness_told != Some(is_deaf) {
            self.events.send(Event::EqualizerIsDeaf(is_deaf));
            self.deafness_told = Some(is_deaf);
        }
    }

    fn is_near_end(&self) -> bool {
        !self.queue.is_awaiting()
            && !self.asks_for_queue
            && self.shown.as_ref().is_some_and(|shown| {
                shown.clock.playing && is_near_end(&shown.clock, shown.duration())
            })
    }
}

fn tell(playback: &Playback, events: &Events, media_keys: &mut Option<MediaKeys>) {
    if let Some(media_keys) = media_keys
        && let Err(error) = media_keys.show(playback)
    {
        log::warn!("{error:#}");
    }
    events.send(Event::Playback(playback.clone()));
}

/// A song that plays, from the queue or from the `songs` of its list.
fn song<'a>(queue: &'a Queue, songs: &'a [Track], uri: &str) -> Option<&'a Track> {
    let queued = queue.playing_queued().filter(|song| song.uri == uri);
    queued.or_else(|| songs.iter().find(|song| song.uri == uri))
}

/// Spotify may play another release of a song than the one it was given.
fn is_release_of(reported: &Track, song: &Track) -> bool {
    reported.uri == song.uri || reported.title.is_empty() || reported.title == song.title
}

fn is_near_end(clock: &Clock, duration: Duration) -> bool {
    clock.now() + HAND_OVER_BEFORE_END >= duration
}

fn unix_ms() -> Result<u64> {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => Ok(elapsed.as_millis() as u64),
        Err(error) => bail!("the computer's clock is set before 1970: {error}"),
    }
}

fn clock(position: &Value, playing: bool, now_ms: u64) -> Clock {
    let measured_at = position["timestamp_ms"].as_u64().unwrap_or(now_ms);
    // Soloist tells 0 for a song that stands still, which `playing` tells already.
    let told = position["speed"].as_f64().unwrap_or(1.0) as f32;
    let speed = if told.is_finite() && told > 0.0 {
        told
    } else {
        1.0
    };
    let since = if playing {
        Duration::from_millis(now_ms.saturating_sub(measured_at)).mul_f32(speed)
    } else {
        Duration::ZERO
    };
    Clock {
        playing,
        position: Duration::from_millis(position["position_ms"].as_u64().unwrap_or(0)) + since,
        at: Instant::now(),
        speed,
    }
}

fn stopped_at(position: Duration) -> Clock {
    Clock {
        playing: false,
        position,
        at: Instant::now(),
        speed: 1.0,
    }
}

/// Soloist leaves what overlaps the next song out of the length it tells.
fn overlap(song: &Track, plays_for: Duration) -> Option<Duration> {
    if is_episode(&song.uri) || plays_for.is_zero() {
        return None;
    }
    let whole = Duration::from_millis(song.duration_ms);
    whole
        .checked_sub(plays_for)
        .filter(|overlap| *overlap >= SHORTEST_OVERLAP)
}

fn quality(reported: &Value) -> Option<String> {
    let tier = match reported["tier"].as_str()? {
        "low" => "Low",
        "normal" => "Normal",
        "high" => "High",
        "very_high" => "Very high",
        "lossless" => "Lossless",
        _ => return None,
    };
    Some(match reported["source_bit_depth"].as_u64() {
        Some(bits) => format!("{tier} {bits}-bit"),
        None => tier.to_owned(),
    })
}

fn volume(state: &Value) -> u8 {
    state["volume"].as_u64().unwrap_or(100).min(100) as u8
}

/// `None` when nothing plays.
/// Not what Soloist would play from a list or on its own.
fn waiting(upcoming: &Value) -> Vec<String> {
    let entries = upcoming.as_array().into_iter().flatten();
    entries
        .filter(|entry| entry["source"] == "queue")
        .filter_map(|entry| entry["item"]["uri"].as_str())
        .map(str::to_owned)
        .collect()
}

/// How Soloist says it shuffles and repeats. `None` when it does not say.
fn options_of(told: &Value) -> Option<Options> {
    let shuffle = told["shuffle"].as_bool()?;
    let repeat = match told["repeat"].as_str()? {
        "track" => Repeat::One,
        "context" => Repeat::All,
        _ => Repeat::Off,
    };
    Some(Options { shuffle, repeat })
}

/// All of it, from the queue and from what plays, in the order it plays.
fn coming(upcoming: &Value) -> Vec<Track> {
    let entries = upcoming.as_array().into_iter().flatten();
    entries.filter_map(|entry| track(&entry["item"])).collect()
}

fn track(item: &Value) -> Option<Track> {
    let uri = item["uri"].as_str().filter(|uri| !uri.is_empty())?;
    let details = &item["decorations"];
    let parent = list(&details["parent"]);
    let (artists, album) = if is_episode(uri) {
        (vec![parent], List::default())
    } else {
        let creators = details["creators"].as_array();
        (creators.into_iter().flatten().map(list).collect(), parent)
    };
    let names: Vec<&str> = artists.iter().map(|artist| artist.name.as_str()).collect();
    Some(Track {
        uri: uri.to_owned(),
        title: name(item).unwrap_or_default().to_owned(),
        artists: names.join(", "),
        album: album.name.clone(),
        duration_ms: details["playback"]["duration_ms"].as_u64().unwrap_or(0),
        cover: cover(details),
        links: Some(Links { artists, album }),
    })
}

/// The small one, as the library names covers. A song that another device or
/// app started is in no list that would know its cover.
fn cover(details: &Value) -> Option<String> {
    let covers = details["visual_identity"]["cover"].as_array()?;
    let small = covers.iter().find(|cover| cover["size"] == "small");
    let address = small.or(covers.first())?["url"].as_str()?;
    let id = address.rsplit('/').next()?;
    let is_id = id.len() == COVER_ID_LENGTH && id.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_id.then(|| id.to_owned())
}

/// An artist or album. Soloist's documentation has it under "entity".
fn list(related: &Value) -> List {
    let entity = related.get("entity").unwrap_or(related);
    List {
        uri: entity["uri"].as_str().unwrap_or_default().to_owned(),
        name: name(entity).unwrap_or_default().to_owned(),
    }
}

fn name(entity: &Value) -> Option<&str> {
    entity["decorations"]["identity"]["name"].as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crossfade::Crossfade;

    fn position_at(now_ms: u64, playing: bool) -> Duration {
        let position = json!({"position_ms": 1000, "timestamp_ms": 5000, "speed": 1.0});
        clock(&position, playing, now_ms).position
    }

    #[test]
    fn a_playing_position_counts_the_time_since_it_was_measured() {
        assert_eq!(position_at(5400, true), Duration::from_millis(1400));
        assert_eq!(position_at(5400, false), Duration::from_millis(1000));
    }

    #[test]
    fn a_podcast_that_plays_faster_is_further_than_the_time_since() {
        let at_speed = |speed: Value| {
            let position = json!({"position_ms": 1000, "timestamp_ms": 5000, "speed": speed});
            clock(&position, true, 5400)
        };
        let fast = at_speed(json!(1.5));
        assert_eq!(fast.position, Duration::from_millis(1600));
        assert_eq!(fast.speed, 1.5);
        let later = Clock {
            at: fast.at - Duration::from_secs(2),
            ..fast
        };
        assert!(
            later.now() >= Duration::from_millis(4600),
            "and goes on faster"
        );
        assert!(later.now() < Duration::from_millis(4700));
        // What cannot be a speed counts as the usual one.
        for odd in [json!(0.0), json!(-2.0), json!(null), json!("fast")] {
            let clock = at_speed(odd);
            assert_eq!(clock.speed, 1.0);
            assert_eq!(clock.position, Duration::from_millis(1400));
        }
    }

    #[test]
    fn the_cover_of_a_song_is_the_small_one_soloist_tells() {
        let small = "ab67616d0000485194547288722dc25aac3b9ddc";
        let large = "ab67616d0000b27394547288722dc25aac3b9ddc";
        let at = |id: &str| format!("https://i.scdn.co/image/{id}");
        let with = |covers: Value| {
            let decorations = json!({"visual_identity": {"cover": covers}});
            track(&json!({"uri": "x", "decorations": decorations}))
                .unwrap()
                .cover
        };
        let both =
            json!([{"url": at(large), "size": "large"}, {"url": at(small), "size": "small"}]);
        assert_eq!(with(both).as_deref(), Some(small));
        let only_large = json!([{"url": at(large), "size": "large"}]);
        assert_eq!(with(only_large).as_deref(), Some(large));
        for odd in [
            json!([]),
            json!(null),
            json!("cover"),
            json!([{"size": "small"}]),
            json!([{"url": 7, "size": "small"}]),
            json!([{"url": "", "size": "small"}]),
            json!([{"url": "https://i.scdn.co/image/../../x", "size": "small"}]),
            json!([{"url": at(&small[1..]), "size": "small"}]),
            json!([{"url": at(&small.replace('a', "z")), "size": "small"}]),
        ] {
            assert_eq!(with(odd.clone()), None, "{odd}");
        }
        assert_eq!(
            track(&json!({"uri": "x", "decorations": {}}))
                .unwrap()
                .cover,
            None
        );
    }

    #[test]
    fn a_clock_behind_spotifys_does_not_rewind() {
        assert_eq!(position_at(100, true), Duration::from_millis(1000));
    }

    #[test]
    fn the_next_song_is_handed_over_before_any_crossfade() {
        let longest = Crossfade::all().last().unwrap().duration();
        assert!(HAND_OVER_BEFORE_END >= longest + 2 * HAND_OVER_CHECK);
    }

    #[test]
    fn another_release_has_the_same_title() {
        let song = |uri: &str, title: &str| Track {
            uri: uri.into(),
            title: title.into(),
            ..Track::default()
        };
        let expected = song("a", "Blue");
        assert!(is_release_of(&song("a", "Blue"), &expected));
        assert!(is_release_of(&song("a", "Blue - Live"), &expected));
        assert!(is_release_of(&song("b", "Blue"), &expected));
        assert!(is_release_of(&song("b", ""), &expected), "not known yet");
        assert!(!is_release_of(&song("b", "Red"), &expected));
    }

    #[test]
    fn a_song_needs_only_its_uri() {
        assert!(track(&Value::Null).is_none());
        assert!(track(&json!({"uri": "", "decorations": {}})).is_none());
        assert_eq!(track(&json!({"uri": "x"})).unwrap().title, "");
    }

    #[test]
    fn a_song_from_soloist_names_its_artists_and_album() {
        let plain = |uri: &str, name: &str| json!({"uri": uri, "decorations": {"identity": {"name": name}}});
        let documented = |uri: &str, name: &str| json!({"entity": plain(uri, name)});
        let song = |creators: Value, parent: Value| {
            let decorations = json!({"creators": creators, "parent": parent});
            track(&json!({"uri": "x", "decorations": decorations})).unwrap()
        };
        let songs = [
            song(
                json!([plain("a", "Miles"), plain("b", "Coltrane")]),
                plain("c", "Blue"),
            ),
            song(
                json!([documented("a", "Miles"), documented("b", "Coltrane")]),
                documented("c", "Blue"),
            ),
        ];
        for song in songs {
            assert_eq!(song.artists, "Miles, Coltrane");
            assert_eq!(song.album, "Blue");
            let links = song.links.unwrap();
            assert_eq!(links.artists[1].uri, "b");
            assert_eq!(links.album.uri, "c");
        }
    }

    #[test]
    fn an_episode_from_soloist_names_its_show() {
        let show = json!({"uri": "s", "decorations": {"identity": {"name": "The Show"}}});
        let decorations = json!({"parent": {"entity": show}, "playback": {"duration_ms": 9}});
        let episode = json!({"uri": "spotify:episode:e", "decorations": decorations});
        let episode = track(&episode).unwrap();
        assert_eq!(
            (episode.artists.as_str(), episode.duration_ms),
            ("The Show", 9)
        );
        assert_eq!(episode.links.unwrap().artists[0].uri, "s");
    }

    #[test]
    fn the_quality_is_named_when_it_is_known() {
        let named = |tier: Value, bits: Value| {
            quality(&json!({"tier": tier, "source_bit_depth": bits})).unwrap_or_default()
        };
        assert_eq!(named(json!("lossless"), json!(24)), "Lossless 24-bit");
        assert_eq!(named(json!("lossless"), Value::Null), "Lossless");
        assert_eq!(named(json!("very_high"), Value::Null), "Very high");
        assert_eq!(named(json!("unknown"), Value::Null), "");
        assert_eq!(named(json!(3), json!("x")), "");
        assert_eq!(quality(&Value::Null), None);
    }

    #[test]
    fn odd_volumes_stay_in_range() {
        assert_eq!(volume(&json!({"volume": 40})), 40);
        assert_eq!(volume(&json!({"volume": 900})), 100);
        assert_eq!(volume(&json!({})), 100);
    }
}

#[cfg(all(test, unix))]
mod restart_tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::mpsc::{Receiver, TryRecvError},
    };

    use futures_util::{SinkExt, StreamExt};
    use tokio::{
        net::{TcpListener, TcpStream},
        sync::mpsc::{UnboundedSender, unbounded_channel},
        time::timeout,
    };
    use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

    use super::*;
    use crate::{
        installation::tests::{installation, packed, put_soloist},
        soloist::ApiKey,
        soloist::EXECUTABLE,
        sound::{Normalization, Sound},
    };

    const LONGEST_WAIT: Duration = Duration::from_secs(10);

    fn script(directory: &Path, port: u16) -> String {
        let folder = directory.display();
        format!(
            "echo \"$@\" > '{folder}/told'\n\
             case \"$*\" in *broken*) exit 1;; esac\n\
             echo {port} > '{folder}/data/ws.port'\nexec sleep 60"
        )
    }

    /// A Soloist that does nothing but open the socket the test answers on.
    struct StandIn {
        directory: PathBuf,
        listener: TcpListener,
    }

    impl StandIn {
        async fn new(name: &str) -> Self {
            let name = format!("riddim-{name}-{}", std::process::id());
            let directory = std::env::temp_dir().join(name);
            fs::create_dir_all(directory.join("data")).unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            put_soloist(&directory, 1, &script(&directory, port));
            Self {
                directory,
                listener,
            }
        }

        /// With this answer from Spotify to a download.
        async fn installation(&self, status: &str, body: Vec<u8>) -> Installation {
            installation(&self.directory, status, body).await
        }

        fn packed(&self) -> Vec<u8> {
            let port = self.listener.local_addr().unwrap().port();
            packed(&self.directory, 1, &script(&self.directory, port))
        }

        fn remove_soloist(&self) {
            fs::remove_file(self.directory.join(EXECUTABLE)).unwrap();
        }

        fn told(&self) -> String {
            fs::read_to_string(self.directory.join("told")).unwrap()
        }

        async fn connection(&self) -> Connection {
            let accepted = timeout(LONGEST_WAIT, self.listener.accept()).await;
            let (stream, _) = accepted.expect("it was not started").unwrap();
            let mut connection = Connection {
                socket: accept_async(stream).await.unwrap(),
                queue: Vec::new(),
            };
            assert_eq!(connection.command().await["command"], "get_auth_state");
            connection
        }
    }

    struct Connection {
        socket: WebSocketStream<TcpStream>,
        queue: Vec<&'static str>,
    }

    impl Connection {
        /// Answers what is in the queue on the way, and leaves a question about
        /// the state unanswered.
        async fn command(&mut self) -> Value {
            loop {
                let command = self.next_command().await;
                match command["command"].as_str() {
                    Some("get_queue") => self.tell_queue().await,
                    Some("get_state") => {}
                    _ => return command,
                }
            }
        }

        async fn next_command(&mut self) -> Value {
            let message = timeout(LONGEST_WAIT, self.socket.next()).await;
            let message = message.expect("no command came").unwrap().unwrap();
            serde_json::from_str(message.to_text().unwrap()).unwrap()
        }

        /// Tells how long the song plays before the next one begins.
        async fn plays_for(&mut self, song: &str, position_ms: u64, duration_ms: u64) {
            self.say(json!({
                "type": "playback_state",
                "status": "playing",
                "is_active": true,
                "volume": 65,
                "item": {
                    "uri": song,
                    "decorations": {"playback": {"duration_ms": duration_ms}},
                },
                "position": {"position_ms": position_ms},
            }))
            .await;
        }

        async fn tell_queue(&mut self) {
            let entry = |uri: &&str| json!({"source": "queue", "item": {"uri": uri}});
            let upcoming: Vec<Value> = self.queue.iter().map(entry).collect();
            self.say(json!({"type": "queue_changed", "upcoming": upcoming}))
                .await;
        }

        async fn say(&mut self, event: Value) {
            self.socket
                .send(Message::text(event.to_string()))
                .await
                .unwrap();
        }

        async fn sign_in(&mut self) {
            self.say(json!({"type": "auth_state", "logged_in": true}))
                .await;
        }

        async fn plays(&mut self, song: &str, position_ms: u64) {
            self.say(json!({
                "type": "playback_state",
                "status": "playing",
                "is_active": true,
                "volume": 65,
                "item": {"uri": song},
                "position": {"position_ms": position_ms},
            }))
            .await;
        }

        async fn expect_play(&mut self, song: &str) {
            assert_eq!(self.command().await["command"], "activate");
            let play = self.command().await;
            assert_eq!(
                (&play["command"], &play["uri"]),
                (&json!("play"), &json!(song))
            );
        }
    }

    fn start(stand_in: &StandIn) -> Started {
        start_from(Installation::new(stand_in.directory.clone()))
    }

    type Started = (
        UnboundedSender<Command>,
        watch::Sender<Wanted>,
        Receiver<Event>,
    );

    fn start_from(installation: Installation) -> Started {
        let last_time = LastTime {
            store: Store::open(installation.directory().join("store")).unwrap(),
            options: Options::default(),
            volume: Some(20),
        };
        let (commands, received) = unbounded_channel();
        let (sound, wanted) = watch::channel(Wanted::default());
        let (sender, events) = std::sync::mpsc::channel();
        let events_to = Events::to(sender);
        tokio::spawn(run(
            installation,
            received,
            events_to,
            last_time,
            None,
            wanted,
            watch::channel(Tone::default()).1,
        ));
        (commands, sound, events)
    }

    fn track(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            duration_ms: 200_000,
            ..Track::default()
        }
    }

    fn play(commands: &UnboundedSender<Command>) {
        let songs = ["a", "b", "c"].map(track).into();
        let play = Command::Play {
            list: "abc".into(),
            songs,
            index: 1,
        };
        assert!(commands.send(play).is_ok());
    }

    /// Waits for the song to be shown at `seconds`.
    async fn shown_at(events: &Receiver<Event>, seconds: u64, playing: bool) {
        song_shown_at(events, "b", seconds, playing).await;
    }

    async fn song_shown_at(events: &Receiver<Event>, uri: &str, seconds: u64, playing: bool) {
        let shown = async {
            loop {
                match events.try_recv() {
                    Ok(Event::Playback(playback))
                        if playback.clock.now().as_secs() == seconds
                            && playback.clock.playing == playing =>
                    {
                        assert_eq!(playback.track.uri, uri);
                        let list = playback.list.unwrap_or_default();
                        assert_eq!(list == "abc", "abc".contains(uri), "{uri}");
                        return;
                    }
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, shown).await.expect("it is not shown");
    }

    fn louder() -> Wanted {
        sounding(Sound {
            normalization: Some(Normalization::Loud),
            ..Sound::default()
        })
    }

    fn sounding(sound: Sound) -> Wanted {
        Wanted {
            sound,
            ..Wanted::default()
        }
    }

    #[tokio::test]
    async fn only_new_songs_are_added_and_only_to_the_list_that_plays() {
        let stand_in = StandIn::new("extended").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        play(&commands);
        for (list, songs) in [
            ("other", ["x", "y"]),
            ("abc", ["a", "d"]),
            ("abc", ["d", "e"]),
        ] {
            let extend = Command::Extend {
                list: list.into(),
                songs: songs.map(track).into(),
            };
            assert!(commands.send(extend).is_ok());
        }
        let extended = async {
            let mut longest = Vec::new();
            while longest.len() < 3 {
                match events.try_recv() {
                    Ok(Event::UpNext(up_next)) => {
                        longest = up_next.list.into_iter().map(|next| next.song.uri).collect();
                    }
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
            longest
        };
        let coming = timeout(LONGEST_WAIT, extended).await.expect("too short");
        assert_eq!(coming, ["c", "d", "e"]);
    }

    #[tokio::test]
    async fn the_next_episode_starts_when_one_has_ended() {
        let stand_in = StandIn::new("episodes").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        let episodes = ["spotify:episode:1", "spotify:episode:2"];
        let play = Command::Play {
            list: "spotify:show:s".into(),
            songs: episodes
                .map(|uri| Track {
                    uri: uri.into(),
                    duration_ms: 100_000,
                    ..Track::default()
                })
                .to_vec(),
            index: 0,
        };
        assert!(commands.send(play).is_ok());
        soloist.expect_play(episodes[0]).await;
        let idle = json!({
            "type": "playback_state",
            "status": "idle",
            "is_active": true,
            "volume": 65,
            "item": {"uri": "", "decorations": {}},
        });
        // It is longer than the library says, so this is not its end yet.
        let state = |position: u64| {
            json!({
                "type": "playback_state",
                "status": "playing",
                "is_active": true,
                "volume": 65,
                "item": {
                    "uri": episodes[0],
                    "decorations": {"playback": {"duration_ms": 200_000}},
                },
                "position": {"position_ms": position},
            })
        };
        soloist.say(state(99_000)).await;
        soloist.say(idle.clone()).await;
        assert!(commands.send(Command::Volume(7)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");

        soloist.say(state(199_000)).await;
        soloist.say(idle).await;
        assert_eq!(soloist.command().await["uri"], episodes[1]);
        let chosen = events.try_iter().find_map(|event| match event {
            Event::Chosen { track, .. } => Some(track.uri),
            _ => None,
        });
        assert_eq!(chosen.as_deref(), Some(episodes[1]));
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn a_song_goes_on_where_it_was_and_so_does_its_list() {
        let stand_in = StandIn::new("goes-on").await;
        let (commands, sound, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        let told = stand_in.told();
        assert!(!told.contains("--volume-normalization"), "{told}");
        assert!(told.contains("--initial-volume 20"), "{told}");
        assert!(told.contains("--cache-size 2000"), "{told}");
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 90_000).await;
        shown_at(&events, 90, true).await;

        sound.send_replace(louder());
        let mut second = stand_in.connection().await;
        let told = stand_in.told();
        assert!(told.contains("--volume-normalization loud"), "{told}");
        assert!(told.contains("--initial-volume 65"), "{told}");
        shown_at(&events, 90, false).await;
        second.sign_in().await;
        second.expect_play("b").await;
        second.plays("b", 0).await;
        let seek = second.command().await;
        assert_eq!(seek["command"], "seek");
        assert!((90_000..95_000).contains(&seek["position_ms"].as_u64().unwrap()));
        shown_at(&events, 90, true).await;

        assert!(commands.send(Command::Next).is_ok());
        let next = second.command().await;
        assert_eq!(
            (&next["command"], &next["uri"]),
            (&json!("play"), &json!("c"))
        );
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn a_paused_song_stays_paused_until_it_is_resumed() {
        let stand_in = StandIn::new("stays-paused").await;
        let (commands, sound, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 90_000).await;
        shown_at(&events, 90, true).await;

        sound.send_replace(louder());
        // The old one is gone, and the new one is not signed in.
        shown_at(&events, 90, false).await;
        assert!(commands.send(Command::Pause).is_ok());
        assert!(
            commands
                .send(Command::Seek(Duration::from_secs(30)))
                .is_ok()
        );
        let mut second = stand_in.connection().await;
        shown_at(&events, 30, false).await;
        second.sign_in().await;
        assert!(commands.send(Command::Volume(10)).is_ok());
        assert_eq!(second.command().await["command"], "set_volume", "no play");

        assert!(commands.send(Command::Resume).is_ok());
        second.expect_play("b").await;
        second.plays("b", 0).await;
        assert_eq!(second.command().await["position_ms"], 30_000);
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    /// Waits for the player to have saved what plays, and closed.
    async fn close(commands: UnboundedSender<Command>, events: &Receiver<Event>) {
        drop(commands);
        let closed = async {
            while !matches!(events.try_recv(), Err(TryRecvError::Disconnected)) {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(LONGEST_WAIT, closed).await.expect("it is open");
    }

    #[tokio::test]
    async fn the_last_song_and_its_list_are_there_when_the_app_opens_again() {
        let stand_in = StandIn::new("opens-again").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 90_000).await;
        shown_at(&events, 90, true).await;
        close(commands, &events).await;

        let (commands, _wanted, events) = start(&stand_in);
        shown_at(&events, 90, false).await;
        let mut second = stand_in.connection().await;
        second.sign_in().await;
        close(commands, &events).await;

        let (commands, _wanted, events) = start(&stand_in);
        shown_at(&events, 90, false).await;
        let mut third = stand_in.connection().await;
        third.sign_in().await;
        assert!(commands.send(Command::Resume).is_ok());
        third.expect_play("b").await;
        third.plays("b", 0).await;
        let seek = third.command().await;
        assert_eq!(seek["command"], "seek");
        assert!((90_000..95_000).contains(&seek["position_ms"].as_u64().unwrap()));
        assert!(commands.send(Command::Previous).is_ok());
        assert_eq!(third.command().await["uri"], "a");
        third.plays("a", 0).await;
        assert!(commands.send(Command::Next).is_ok());
        assert_eq!(third.command().await["uri"], "b");
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn the_songs_of_a_list_are_only_written_when_they_change() {
        let stand_in = StandIn::new("written-once").await;
        let store = Store::open(stand_in.directory.join("store")).unwrap();
        let list = stand_in.directory.join("store/lists/last-played-list.json");
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        play(&commands);
        soloist.expect_play("b").await;
        soloist.plays("b", 0).await;
        song_shown_at(&events, "b", 0, true).await;
        assert!(list.exists());

        fs::remove_file(&list).unwrap();
        assert!(commands.send(Command::Next).is_ok());
        assert_eq!(soloist.command().await["uri"], "c");
        soloist.plays("c", 0).await;
        song_shown_at(&events, "c", 0, true).await;
        let played: LastPlayed = store.read(LAST_PLAYED).unwrap();
        assert!(played.songs.is_none());
        assert!(!list.exists(), "the same songs in the same order");

        let more = Command::Extend {
            list: "abc".into(),
            songs: vec![track("d")],
        };
        assert!(commands.send(more).is_ok());
        assert!(commands.send(Command::Previous).is_ok());
        assert_eq!(soloist.command().await["uri"], "b");
        soloist.plays("b", 0).await;
        song_shown_at(&events, "b", 0, true).await;
        let last: LastList = store.read(LAST_PLAYED_LIST).unwrap();
        let uris: Vec<&str> = last.songs.iter().map(|song| song.uri.as_str()).collect();
        assert_eq!(uris, ["a", "b", "c", "d"]);
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn what_played_last_is_read_from_before_the_songs_had_their_own_file() {
        let stand_in = StandIn::new("older-file").await;
        let store = Store::open(stand_in.directory.join("store")).unwrap();
        let songs = ["a", "b", "c"].map(track);
        let older = json!({
            "list": "abc",
            "songs": songs,
            "queue": {"order": [2, 0, 1], "place": 1, "playing_queued": null, "queued": []},
            "position": {"secs": 90, "nanos": 0},
        });
        store.write(LAST_PLAYED, &older).unwrap();
        let (commands, _wanted, events) = start(&stand_in);
        song_shown_at(&events, "a", 90, false).await;
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        assert!(commands.send(Command::Resume).is_ok());
        soloist.expect_play("a").await;
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn the_next_song_plays_once_though_the_app_was_closed_just_before_it() {
        let stand_in = StandIn::new("plays-once").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 190_000).await;
        let hand_over = first.command().await;
        assert_eq!(
            (&hand_over["command"], &hand_over["uri"]),
            (&json!("add_to_queue"), &json!("c"))
        );
        close(commands, &events).await;

        let (commands, _wanted, events) = start(&stand_in);
        let mut second = stand_in.connection().await;
        second.queue = vec!["c"];
        second.sign_in().await;
        assert!(commands.send(Command::Resume).is_ok());
        second.expect_play("b").await;
        second.plays("b", 0).await;
        assert_eq!(second.command().await["command"], "seek");
        sleep(3 * HAND_OVER_CHECK).await;
        second.plays("c", 0).await;
        song_shown_at(&events, "c", 0, true).await;
        assert!(commands.send(Command::Previous).is_ok());
        let previous = second.command().await;
        assert_eq!(
            (&previous["command"], &previous["uri"]),
            (&json!("play"), &json!("b")),
            "nothing was added before that"
        );
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn a_song_does_not_play_again_from_the_queue_soloist_kept() {
        let stand_in = StandIn::new("not-again").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 188_000).await;
        shown_at(&events, 188, true).await;
        close(commands, &events).await;

        let (commands, _wanted, _events) = start(&stand_in);
        let mut second = stand_in.connection().await;
        second.queue = vec!["b", "c"];
        second.sign_in().await;
        assert!(commands.send(Command::Resume).is_ok());
        second.expect_play("b").await;
        second.plays("b", 0).await;
        // The answer takes a while, and nothing is added until then.
        sleep(3 * HAND_OVER_CHECK).await;
        let mut heard = [second.command().await, second.command().await];
        heard.sort_by_key(|command| command["command"].to_string());
        assert_eq!(heard[0]["command"], "seek");
        assert_eq!(heard[1]["command"], "skip_next");

        second.queue = vec!["c"];
        second.tell_queue().await;
        // It may say only this when the same song plays again.
        second
            .say(json!({"type": "position_sync", "position": {"position_ms": 0}}))
            .await;
        let seek = second.command().await;
        assert_eq!(seek["command"], "seek");
        assert!((188_000..195_000).contains(&seek["position_ms"].as_u64().unwrap()));

        assert!(commands.send(Command::Previous).is_ok());
        assert_eq!(second.command().await["uri"], "a", "nothing else was sent");
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn a_song_that_was_about_to_begin_and_is_chosen_plays_once() {
        let stand_in = StandIn::new("chosen").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        assert!(commands.send(Command::Repeat(Repeat::All)).is_ok());
        play(&commands);
        soloist.expect_play("b").await;
        soloist.plays("b", 190_000).await;
        assert_eq!(soloist.command().await["command"], "add_to_queue");
        soloist.queue = vec!["c"];
        soloist.tell_queue().await;
        let start_from_it = Command::Play {
            list: "abc".into(),
            songs: ["a", "b", "c"].map(track).into(),
            index: 2,
        };
        assert!(commands.send(start_from_it).is_ok());
        assert_eq!(soloist.command().await["command"], "play");
        soloist.plays("c", 0).await;
        assert_eq!(soloist.command().await["command"], "skip_next");

        soloist.queue.clear();
        soloist.tell_queue().await;
        soloist.plays("c", 0).await;
        assert_eq!(soloist.command().await["command"], "seek");
        soloist.plays("c", 190_000).await;
        let hand_over = soloist.command().await;
        assert_eq!(
            (&hand_over["command"], &hand_over["uri"]),
            (&json!("add_to_queue"), &json!("a"))
        );
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    /// The overlap of the next playback that is shown at `seconds`.
    async fn overlap_shown_at(events: &Receiver<Event>, seconds: u64) -> Option<Duration> {
        let shown = async {
            loop {
                match events.try_recv() {
                    Ok(Event::Playback(playback)) if playback.clock.now().as_secs() == seconds => {
                        return playback.overlap;
                    }
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, shown).await.expect("it is not shown")
    }

    #[tokio::test]
    async fn soloist_is_asked_whether_the_next_song_overlaps_once_it_has_it() {
        let stand_in = StandIn::new("overlap").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        play(&commands);
        soloist.expect_play("b").await;
        soloist.plays_for("b", 150_000, 200_000).await;
        assert_eq!(overlap_shown_at(&events, 150).await, None);
        soloist.plays_for("b", 190_000, 200_000).await;
        assert_eq!(soloist.command().await["uri"], "c", "handed over");
        soloist.queue = vec!["c"];
        soloist.tell_queue().await;
        assert_eq!(soloist.next_command().await["command"], "get_state");

        // The two go on without a gap, as on an album that is mixed that way.
        soloist.plays_for("b", 191_000, 200_000).await;
        assert_eq!(overlap_shown_at(&events, 191).await, None);
        soloist
            .say(json!({"type": "position_sync", "position": {"position_ms": 192_000}}))
            .await;
        let asked_again = soloist.next_command().await;
        assert_eq!(asked_again["command"], "get_state", "it may tell later");

        soloist.plays_for("b", 193_000, 195_000).await;
        let five_seconds = Some(Duration::from_secs(5));
        assert_eq!(overlap_shown_at(&events, 193).await, five_seconds);
        soloist
            .say(json!({"type": "position_sync", "position": {"position_ms": 194_000}}))
            .await;
        assert_eq!(overlap_shown_at(&events, 194).await, five_seconds, "kept");
        assert!(commands.send(Command::Volume(7)).is_ok());
        let next = soloist.next_command().await;
        assert_eq!(next["command"], "set_volume", "it is not asked again");
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[test]
    fn a_song_overlaps_the_next_by_what_soloist_leaves_out_of_its_length() {
        let song = |uri: &str| Track {
            uri: uri.into(),
            duration_ms: 281_693,
            ..Track::default()
        };
        let overlap = |uri: &str, plays_for_ms: u64| {
            overlap(&song(uri), Duration::from_millis(plays_for_ms)).map(|it| it.as_millis())
        };
        assert_eq!(overlap("spotify:track:a", 276_693), Some(5000));
        assert_eq!(overlap("spotify:track:a", 269_693), Some(12_000));
        assert_eq!(overlap("spotify:track:a", 280_693), Some(1000));
        assert_eq!(overlap("spotify:track:a", 281_693), None, "without a gap");
        assert_eq!(overlap("spotify:track:a", 281_200), None, "rounded");
        assert_eq!(overlap("spotify:track:a", 290_000), None, "longer");
        assert_eq!(overlap("spotify:track:a", u64::MAX), None);
        assert_eq!(overlap("spotify:track:a", 0), None, "Soloist does not know");
        assert_eq!(overlap("spotify:episode:a", 276_693), None, "adverts");
    }

    /// Plays "b" until "c" waits in Soloist's queue.
    async fn c_waits(
        commands: &UnboundedSender<Command>,
        events: &Receiver<Event>,
        soloist: &mut Connection,
    ) {
        soloist.sign_in().await;
        play(commands);
        soloist.expect_play("b").await;
        soloist.plays("b", 190_000).await;
        assert_eq!(soloist.command().await["uri"], "c");
        soloist.queue = vec!["c"];
        soloist.tell_queue().await;
        soloist.plays("b", 191_000).await;
        shown_at(events, 191, true).await;
    }

    #[tokio::test]
    async fn a_song_that_was_left_in_the_queue_makes_way_for_another_list() {
        let stand_in = StandIn::new("makes-way").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        c_waits(&commands, &events, &mut soloist).await;
        let another_list = Command::Play {
            list: "xyz".into(),
            songs: ["x", "y"].map(track).into(),
            index: 0,
        };
        assert!(commands.send(another_list).is_ok());
        assert_eq!(soloist.command().await["command"], "skip_next");
        assert_eq!(soloist.command().await["uri"], "x");
        soloist.queue.clear();
        soloist.tell_queue().await;
        soloist.plays("c", 0).await;
        soloist.plays("x", 190_000).await;
        let hand_over = soloist.command().await;
        assert_eq!(
            (&hand_over["command"], &hand_over["uri"]),
            (&json!("add_to_queue"), &json!("y"))
        );
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    async fn up_next(events: &Receiver<Event>, follows: bool) -> UpNext {
        let told = async {
            loop {
                match events.try_recv() {
                    Ok(Event::UpNext(up_next)) if up_next.follows == follows => return up_next,
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, told).await.expect("it is not told")
    }

    fn play_list(commands: &UnboundedSender<Command>, songs: &[&str]) {
        let play = Command::Play {
            list: "list".into(),
            songs: songs.iter().copied().map(track).collect(),
            index: 0,
        };
        assert!(commands.send(play).is_ok());
    }

    /// Soloist plays `song` from its start, and no longer has it in its queue.
    async fn begins(soloist: &mut Connection, song: &'static str) {
        soloist.queue.retain(|queued| *queued != song);
        soloist.tell_queue().await;
        soloist.plays_for(song, 0, 200_000).await;
    }

    /// `song` is about to end, and Riddim hands `next` over to follow it.
    async fn hands_over(soloist: &mut Connection, song: &str, next: &'static str) {
        soloist.plays_for(song, 190_000, 200_000).await;
        let handed_over = soloist.command().await;
        assert_eq!(
            (&handed_over["command"], &handed_over["uri"]),
            (&json!("add_to_queue"), &json!(next)),
            "after {song}"
        );
        soloist.queue.push(next);
        soloist.tell_queue().await;
    }

    #[tokio::test]
    async fn a_song_that_was_to_play_next_plays_once_and_the_list_goes_on() {
        let stand_in = StandIn::new("play-next-once").await;
        let (commands, _wanted, _events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        play_list(&commands, &["a", "b", "c", "d"]);
        soloist.expect_play("a").await;
        begins(&mut soloist, "a").await;
        assert!(commands.send(Command::PlayNext(track("q"))).is_ok());

        hands_over(&mut soloist, "a", "q").await;
        begins(&mut soloist, "q").await;
        hands_over(&mut soloist, "q", "b").await;
        begins(&mut soloist, "b").await;
        hands_over(&mut soloist, "b", "c").await;
        begins(&mut soloist, "c").await;
        hands_over(&mut soloist, "c", "d").await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn a_song_chosen_to_play_next_just_before_the_end_plays_once() {
        let stand_in = StandIn::new("play-next-late").await;
        let (commands, _wanted, _events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        play_list(&commands, &["a", "b", "c", "d"]);
        soloist.expect_play("a").await;
        begins(&mut soloist, "a").await;
        hands_over(&mut soloist, "a", "b").await;
        // Too late for Soloist, which cannot take b out of its queue again.
        assert!(commands.send(Command::PlayNext(track("q"))).is_ok());
        assert!(commands.send(Command::Volume(7)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");

        begins(&mut soloist, "b").await;
        let instead = soloist.command().await;
        assert_eq!(
            (&instead["command"], &instead["uri"]),
            (&json!("play"), &json!("q"))
        );
        begins(&mut soloist, "q").await;
        hands_over(&mut soloist, "q", "b").await;
        begins(&mut soloist, "b").await;
        hands_over(&mut soloist, "b", "c").await;
        begins(&mut soloist, "c").await;
        hands_over(&mut soloist, "c", "d").await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    async fn volume_shown(events: &Receiver<Event>, volume: u8) {
        let shown = async {
            loop {
                match events.try_recv() {
                    Ok(Event::Playback(playback)) if playback.volume == volume => return,
                    Ok(Event::Playback(playback)) => panic!("{} is shown", playback.volume),
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, shown).await.expect("it is not shown");
    }

    #[tokio::test]
    async fn the_volume_that_was_chosen_stays_when_soloist_tells_where_the_song_is() {
        let stand_in = StandIn::new("volume-stays").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        soloist.plays("x", 0).await;
        volume_shown(&events, 65).await;

        assert!(commands.send(Command::Volume(7)).is_ok());
        loop {
            if soloist.next_command().await["command"] == "set_volume" {
                break;
            }
        }
        while events.try_recv().is_ok() {}
        // As after every click on repeat.
        for position_ms in [1000, 2000] {
            let position = json!({"position_ms": position_ms});
            soloist
                .say(json!({"type": "position_sync", "position": position}))
                .await;
            volume_shown(&events, 7).await;
        }

        // The device changes it by itself, or what is told is no volume.
        soloist
            .say(json!({"type": "volume_changed", "volume": 30}))
            .await;
        volume_shown(&events, 30).await;
        for odd in [json!(null), json!("loud"), json!(-4), json!({})] {
            soloist
                .say(json!({"type": "volume_changed", "volume": odd}))
                .await;
        }
        soloist
            .say(json!({"type": "volume_changed", "volume": 5000}))
            .await;
        volume_shown(&events, 100).await;
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    async fn followed_options(events: &Receiver<Event>) -> Options {
        let told = async {
            loop {
                match events.try_recv() {
                    Ok(Event::FollowedOptions(options)) => return options,
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, told)
            .await
            .expect("they are not told")
    }

    #[tokio::test]
    async fn music_from_elsewhere_is_shuffled_repeated_and_added_to_in_soloist() {
        let stand_in = StandIn::new("follows-controls").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        let options = |shuffle: bool, repeat: &str| json!({"shuffle": shuffle, "repeat": repeat});
        let changed = |options: Value| json!({"type": "options_changed", "options": options});

        // Riddim leads: how Soloist repeats is Riddim's own doing, and not shown.
        soloist.say(changed(options(true, "track"))).await;
        // A phone chose the music.
        soloist.plays("x", 0).await;
        soloist.say(changed(options(true, "context"))).await;
        let told = followed_options(&events).await;
        assert_eq!(
            told,
            Options {
                shuffle: true,
                repeat: Repeat::All
            }
        );
        // What is no answer changes nothing, and what is told twice is told once.
        for odd in [
            json!(null),
            json!({}),
            json!({"shuffle": "yes", "repeat": 3}),
        ] {
            soloist.say(changed(odd)).await;
        }
        soloist.say(changed(options(true, "context"))).await;
        soloist.say(changed(options(false, "something new"))).await;
        let told = followed_options(&events).await;
        assert_eq!(told, Options::default());

        let sent = |command: Value| {
            let name = command["command"].as_str().unwrap().to_owned();
            (name, command["enabled"].clone(), command["uri"].clone())
        };
        let switch = |name: &str, is_on: bool| (name.to_owned(), json!(is_on), json!(null));
        assert!(commands.send(Command::Shuffle(true)).is_ok());
        assert_eq!(sent(soloist.command().await), switch("set_shuffle", true));
        assert!(commands.send(Command::Repeat(Repeat::One)).is_ok());
        let off_first = switch("set_repeat_context", false);
        assert_eq!(sent(soloist.command().await), off_first);
        assert_eq!(
            sent(soloist.command().await),
            switch("set_repeat_track", true)
        );
        assert!(commands.send(Command::Repeat(Repeat::All)).is_ok());
        assert_eq!(
            sent(soloist.command().await),
            switch("set_repeat_track", false)
        );
        assert_eq!(
            sent(soloist.command().await),
            switch("set_repeat_context", true)
        );
        assert!(commands.send(Command::Repeat(Repeat::Off)).is_ok());
        soloist.command().await;
        soloist.command().await;

        let queued = |uri: &str| ("add_to_queue".to_owned(), json!(null), json!(uri));
        assert!(
            commands
                .send(Command::PlayNext(track("spotify:track:n")))
                .is_ok()
        );
        assert_eq!(sent(soloist.command().await), queued("spotify:track:n"));
        let last = Command::AddToQueue {
            song: track("spotify:track:q"),
            before: Some(7),
        };
        assert!(commands.send(last).is_ok());
        assert_eq!(sent(soloist.command().await), queued("spotify:track:q"));
        // Soloist takes no episode. Nothing is sent for it.
        assert!(
            commands
                .send(Command::PlayNext(track("spotify:episode:e")))
                .is_ok()
        );
        assert!(commands.send(Command::Volume(7)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn steps_from_outside_go_where_riddims_own_buttons_would() {
        let stand_in = StandIn::new("outside-steps").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        let loads = json!({"type": "playback_changed", "status": "buffering"});
        let plays = json!({"type": "playback_changed", "status": "playing"});
        let played = |command: Value| (command["command"].clone(), command["uri"].clone());
        let play = |uri: &str| (json!("play"), json!(uri));
        // Soloist loads the song Riddim asked for, and tells its queue.
        async fn begun(soloist: &mut Connection, song: &'static str, loads: &Value, plays: &Value) {
            soloist.say(loads.clone()).await;
            soloist.tell_queue().await;
            soloist.plays_for(song, 0, 200_000).await;
            soloist.say(plays.clone()).await;
        }
        // A skip from outside: Soloist has no other song, and stops.
        let stopped = |position_ms: u64| {
            json!({
                "type": "playback_state",
                "status": "idle",
                "is_active": true,
                "item": {"uri": ""},
                "position": {"position_ms": position_ms},
            })
        };
        play_list(&commands, &["a", "b", "c", "d"]);
        soloist.expect_play("a").await;
        begun(&mut soloist, "a", &loads, &plays).await;
        soloist.plays_for("a", 50_000, 200_000).await;
        plays_at(&events, "a", 50).await;

        // A step back late in a song: it begins anew, and that is all. So it
        // does at the first song, however early.
        soloist.say(loads.clone()).await;
        soloist.plays_for("a", 0, 200_000).await;
        soloist.say(plays.clone()).await;
        plays_at(&events, "a", 0).await;
        soloist.say(loads.clone()).await;
        soloist.plays_for("a", 0, 200_000).await;
        soloist.say(plays.clone()).await;
        assert!(commands.send(Command::Volume(7)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");

        // Forward goes to the next song, also right after one began.
        soloist.say(stopped(300)).await;
        assert_eq!(played(soloist.command().await), play("b"));
        begun(&mut soloist, "b", &loads, &plays).await;
        plays_at(&events, "b", 0).await;
        soloist.say(stopped(200)).await;
        assert_eq!(played(soloist.command().await), play("c"));
        begun(&mut soloist, "c", &loads, &plays).await;
        soloist.plays_for("c", 30_000, 200_000).await;
        plays_at(&events, "c", 30).await;

        // Back late in a song begins it anew. Back again within its first
        // second goes to the song before, and so on.
        soloist.say(loads.clone()).await;
        soloist.plays_for("c", 0, 200_000).await;
        soloist.say(plays.clone()).await;
        plays_at(&events, "c", 0).await;
        soloist.say(loads.clone()).await;
        soloist.plays_for("c", 0, 200_000).await;
        assert_eq!(played(soloist.command().await), play("b"));
        begun(&mut soloist, "b", &loads, &plays).await;
        plays_at(&events, "b", 0).await;
        soloist.say(loads.clone()).await;
        soloist.plays_for("b", 0, 200_000).await;
        assert_eq!(played(soloist.command().await), play("a"));
        begun(&mut soloist, "a", &loads, &plays).await;
        soloist.plays_for("a", 100_000, 200_000).await;
        plays_at(&events, "a", 100).await;

        // Soloist is kept from repeating what it plays, which another device
        // may have switched on: it would begin the song anew for a skip too.
        let repeats =
            json!({"type": "options_changed", "options": {"shuffle": false, "repeat": "context"}});
        soloist.say(repeats.clone()).await;
        let asked = soloist.command().await;
        assert_eq!(
            (&asked["command"], &asked["enabled"]),
            (&json!("set_repeat_context"), &json!(false))
        );
        // Asked once, until Soloist says that it no longer does.
        soloist.say(repeats).await;
        assert!(commands.send(Command::Volume(8)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");

        // About to end, the next song is in Soloist's queue, and a skip goes
        // there by itself: a Soloist that stops then has come to the end.
        hands_over(&mut soloist, "a", "b").await;
        soloist.say(loads).await;
        soloist.plays_for("a", 0, 200_000).await;
        assert!(commands.send(Command::Volume(9)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    /// Waits until the window is told that `uri` plays at `seconds`.
    async fn plays_at(events: &Receiver<Event>, uri: &str, seconds: u64) {
        let shown = async {
            loop {
                match events.try_recv() {
                    Ok(Event::Playback(playback))
                        if playback.track.uri == uri
                            && playback.clock.now().as_secs() == seconds =>
                    {
                        return;
                    }
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, shown).await.expect("it is not shown");
    }

    #[tokio::test]
    async fn music_that_was_started_elsewhere_is_followed_until_riddim_plays_its_own() {
        let stand_in = StandIn::new("follows").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;

        // A phone chose a playlist, and Soloist plays it.
        soloist.queue = vec!["y", "z"];
        soloist.plays("x", 0).await;
        let asked = soloist.next_command().await;
        assert_eq!(asked["command"], "get_queue");
        assert_eq!(asked["limit"], 20, "more than Soloist tells by itself");
        soloist.tell_queue().await;
        loop {
            let coming = up_next(&events, true).await;
            assert!(coming.queued.is_empty());
            let songs: Vec<&str> = coming.list.iter().map(|it| it.song.uri.as_str()).collect();
            if !songs.is_empty() {
                assert_eq!(songs, ["y", "z"], "what Soloist will play");
                break;
            }
        }

        assert!(commands.send(Command::Next).is_ok());
        assert_eq!(soloist.command().await["command"], "skip_next");
        assert!(commands.send(Command::Previous).is_ok());
        assert_eq!(soloist.command().await["command"], "skip_prev");

        // Soloist tells ten of them when they change, and is asked for the rest.
        soloist.queue = vec!["z"];
        soloist.tell_queue().await;
        assert_eq!(soloist.next_command().await["limit"], 20);
        soloist.tell_queue().await;
        soloist.plays("y", 0).await;
        loop {
            let coming = up_next(&events, true).await;
            if coming.list.len() == 1 {
                assert_eq!(coming.list[0].song.uri, "z");
                break;
            }
        }

        // Riddim leads again as soon as something is played in it.
        play(&commands);
        let chosen = soloist.command().await;
        assert_eq!(
            (&chosen["command"], &chosen["uri"]),
            (&json!("play"), &json!("b"))
        );
        soloist.plays("b", 0).await;
        let own = up_next(&events, false).await;
        assert_eq!(own.source.as_deref(), Some("abc"));
        assert!(commands.send(Command::Next).is_ok());
        let next = soloist.command().await;
        assert_ne!(next["command"], "skip_prev");
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn the_queue_goes_on_after_a_song_that_was_left_in_soloist() {
        let stand_in = StandIn::new("left-over").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        c_waits(&commands, &events, &mut soloist).await;
        let queued = Command::AddToQueue {
            song: track("q"),
            before: None,
        };
        assert!(commands.send(queued).is_ok());
        assert!(commands.send(Command::Volume(7)).is_ok());
        assert_eq!(soloist.command().await["command"], "set_volume");

        // Soloist tells that it took the song before it tells that it plays.
        soloist.queue.clear();
        soloist.tell_queue().await;
        soloist.plays("c", 0).await;
        let next = soloist.command().await;
        assert_eq!(
            (&next["command"], &next["uri"]),
            (&json!("play"), &json!("q"))
        );
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[test]
    fn only_queued_songs_wait_in_soloist() {
        let entry = |source: &str, uri: &str| json!({"source": source, "item": {"uri": uri}});
        let upcoming = json!([
            entry("queue", "a"),
            entry("context", "b"),
            entry("autoplay", "c"),
            {"source": "queue"},
        ]);
        assert_eq!(waiting(&upcoming), ["a"]);
        assert!(waiting(&Value::Null).is_empty());
    }

    #[tokio::test]
    async fn a_song_that_waits_is_shown_where_it_was() {
        let stand_in = StandIn::new("waits").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 90_000).await;
        shown_at(&events, 90, true).await;
        close(commands, &events).await;

        let (_commands, _wanted, events) = start(&stand_in);
        shown_at(&events, 90, false).await;
        let mut second = stand_in.connection().await;
        second
            .say(json!({"type": "position_sync", "position": {"position_ms": 0}}))
            .await;
        // The answer to this one tells that the position has been heard.
        second
            .say(json!({"type": "auth_state", "logged_in": false}))
            .await;
        let heard = async {
            loop {
                match events.try_recv() {
                    Ok(Event::Playback(playback)) => {
                        assert_eq!(playback.clock.now().as_secs(), 90);
                    }
                    Ok(Event::PlayerProblem(Some(_))) => return,
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, heard).await.expect("it is not heard");
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn the_list_goes_on_after_a_switch_to_a_phone_and_back() {
        let stand_in = StandIn::new("switch").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut soloist = stand_in.connection().await;
        soloist.sign_in().await;
        play(&commands);
        soloist.expect_play("b").await;
        soloist.plays("b", 6_000).await;
        // As Soloist 2.1.1 does while the phone takes over.
        soloist.plays("b, another release", 6_000).await;
        soloist.plays("b", 9_000).await;
        shown_at(&events, 9, true).await;

        assert!(commands.send(Command::Next).is_ok());
        assert_eq!(soloist.command().await["uri"], "c");
        close(commands, &events).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn a_song_on_another_device_is_shown_instead_of_the_last_one() {
        let stand_in = StandIn::new("elsewhere").await;
        let (commands, _wanted, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 90_000).await;
        shown_at(&events, 90, true).await;
        close(commands, &events).await;

        let (commands, _wanted, events) = start(&stand_in);
        let mut second = stand_in.connection().await;
        second.sign_in().await;
        second
            .say(json!({
                "type": "playback_state",
                "status": "playing",
                "is_active": false,
                "item": {"uri": "phone"},
                "position": {"position_ms": 5_000},
            }))
            .await;
        song_shown_at(&events, "phone", 5, true).await;
        assert!(commands.send(Command::Volume(10)).is_ok());
        assert_eq!(second.command().await["command"], "set_volume", "no pause");
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn another_device_helps_when_soloist_does_not_start() {
        let stand_in = StandIn::new("does-not-start").await;
        let (commands, sound, events) = start(&stand_in);
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        first.plays("b", 90_000).await;
        shown_at(&events, 90, true).await;

        sound.send_replace(sounding(Sound {
            device: Some(crate::sound::Device {
                id: "broken".into(),
                name: String::new(),
            }),
            ..Sound::default()
        }));
        let problem = async {
            while !matches!(events.try_recv(), Ok(Event::PlayerProblem(Some(_)))) {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(LONGEST_WAIT, problem).await.expect("no problem");
        sound.send_replace(Wanted::default());
        let mut second = stand_in.connection().await;
        second.sign_in().await;
        second.expect_play("b").await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    /// Waits for the player to report a problem that says `text`.
    async fn told_of(events: &Receiver<Event>, text: &str) {
        let told = async {
            loop {
                match events.try_recv() {
                    Ok(Event::PlayerProblem(Some(problem))) if problem.contains(text) => return,
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        timeout(LONGEST_WAIT, told).await.expect("it is not told");
    }

    /// Waits for the player to tell whether Soloist has a key.
    async fn told_of_key(events: &Receiver<Event>, expected: bool) {
        let told = async {
            loop {
                match events.try_recv() {
                    Ok(Event::ApiKey(has_key)) => return has_key,
                    Ok(_) => {}
                    Err(_) => sleep(Duration::from_millis(5)).await,
                }
            }
        };
        let told = timeout(LONGEST_WAIT, told).await.expect("it is not told");
        assert_eq!(told, expected);
    }

    #[tokio::test]
    async fn soloist_starts_as_soon_as_it_gets_its_key() {
        let stand_in = StandIn::new("gets-key").await;
        let port = stand_in.listener.local_addr().unwrap().port();
        let key_file = stand_in.directory.join("key");
        let needs_key = format!(
            "[ \"$1\" = setup-api-key ] && exec cat >> '{key}'\n\
             [ -e '{key}' ] || {{ echo 'Error: API key setup is incomplete. Run soloist' >&2; exit 1; }}\n{script}",
            key = key_file.display(),
            script = script(&stand_in.directory, port),
        );
        stand_in.remove_soloist();
        put_soloist(&stand_in.directory, 1, &needs_key);
        let (commands, wanted, events) = start(&stand_in);
        told_of_key(&events, false).await;
        told_of(&events, "API key in Options").await;

        wanted.send_modify(|wanted| wanted.new_key = ApiKey::read("secret"));
        let mut first = stand_in.connection().await;
        first.sign_in().await;
        play(&commands);
        first.expect_play("b").await;
        told_of_key(&events, true).await;

        wanted.send_modify(|wanted| wanted.sound = louder().sound);
        stand_in.connection().await;
        assert_eq!(fs::read_to_string(&key_file).unwrap(), "secret\n", "once");
        wanted.send_modify(|wanted| wanted.new_key = ApiKey::read("other"));
        stand_in.connection().await;
        assert_eq!(fs::read_to_string(&key_file).unwrap(), "secret\nother\n");

        drop(commands);
        let (_commands, _wanted, events) = start(&stand_in);
        stand_in.connection().await;
        told_of_key(&events, true).await;
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn soloist_is_downloaded_when_it_is_missing_or_expired() {
        let stand_in = StandIn::new("downloads").await;
        for expired in [false, true] {
            stand_in.remove_soloist();
            if expired {
                put_soloist(&stand_in.directory, 90, "exit 10");
            }
            let installation = stand_in.installation("200 OK", stand_in.packed()).await;
            let (commands, _sound, events) = start_from(installation);
            told_of(&events, "Downloading").await;
            play(&commands);
            let mut connection = stand_in.connection().await;
            connection.sign_in().await;
            connection.expect_play("b").await;
        }
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }

    #[tokio::test]
    async fn the_app_closes_at_once_though_soloist_cannot_be_downloaded() {
        let stand_in = StandIn::new("no-download").await;
        stand_in.remove_soloist();
        let installation = stand_in.installation("404 Not Found", Vec::new()).await;
        let (commands, received) = unbounded_channel();
        let (_sound, wanted) = watch::channel(Wanted::default());
        let (sender, events) = std::sync::mpsc::channel();
        let last_time = LastTime {
            store: Store::open(stand_in.directory.join("store")).unwrap(),
            options: Options::default(),
            volume: None,
        };
        let events_to = Events::to(sender);
        let player = tokio::spawn(run(
            installation,
            received,
            events_to,
            last_time,
            None,
            wanted,
            watch::channel(Tone::default()).1,
        ));
        told_of(&events, "could not be downloaded").await;
        drop::<UnboundedSender<Command>>(commands);
        let ended = timeout(Duration::from_secs(2), player).await;
        ended.expect("it is still waiting").unwrap();
        fs::remove_dir_all(&stand_in.directory).unwrap();
    }
}
