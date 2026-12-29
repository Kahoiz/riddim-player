//! The play queue. The app owns it, because Soloist can add to its own queue
//! but cannot remove or reorder: the next song is handed over just before the
//! current one ends.
//!
//! Songs the user queued play before the rest of the list a song was started
//! from. The list then goes on where it was.

use std::{collections::VecDeque, mem};

use serde::{Deserialize, Serialize};

use crate::{model::Track, spotify::is_episode};

#[derive(Debug, PartialEq)]
pub enum Action {
    Play(String),
    AddToQueue(String),
    /// Moves on to the song already handed over.
    SkipNext,
    Pause,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub shuffle: bool,
    pub repeat: Repeat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// A song the user queued.
#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    /// The same song may be queued twice.
    pub id: u64,
    pub song: Track,
}

/// What can play after the current song.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Next {
    /// The first song the user queued.
    Queued,
    /// A place in `order`.
    Place(usize),
}

/// What it takes to go on with a list another time, besides its songs.
#[derive(Serialize, Deserialize)]
pub struct SavedQueue {
    order: Vec<usize>,
    place: usize,
    playing_queued: Option<Track>,
    queued: Vec<Track>,
}

impl SavedQueue {
    /// It is as long as the list, so it is kept with that, and not written
    /// again with every song.
    pub fn take_order(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.order)
    }

    pub fn put_order(&mut self, order: Vec<usize>) {
        self.order = order;
    }
}

/// A list that was left when another song was reported.
struct SetAside {
    songs: Vec<String>,
    order: Vec<usize>,
    place: usize,
    playing_queued: Option<Queued>,
    goes_on_elsewhere: bool,
}

#[derive(Default)]
pub struct Queue {
    options: Options,
    queued: VecDeque<Queued>,
    last_id: u64,
    /// The current song, when it was queued.
    playing_queued: Option<Queued>,
    /// As the user sees them.
    songs: Vec<String>,
    /// Positions in `songs`, in the order they play.
    order: Vec<usize>,
    /// The current song's position in `order`. While a queued song plays, that
    /// of the last song before it.
    place: usize,
    /// The next song is in Soloist's queue.
    handed_over: bool,
    /// A handed over song that is no longer wanted, still in Soloist's queue.
    leftover: bool,
    /// The song asked for has not been reported yet.
    awaiting: bool,
    /// It was asked for by skipping to it.
    skipping: bool,
    /// What Soloist last said it plays.
    reported: Option<String>,
    /// Another device chose the songs that go on once ours are played.
    goes_on_elsewhere: bool,
    /// Comes back when its song does: while another device takes over, Soloist
    /// reports another release of the same song for a moment.
    set_aside: Option<SetAside>,
}

impl Queue {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    /// Goes on with songs queued before Soloist had to start again.
    pub fn with_queued(options: Options, queued: Vec<Queued>) -> Self {
        Self {
            last_id: queued.iter().map(|queued| queued.id).max().unwrap_or(0),
            queued: queued.into(),
            ..Self::new(options)
        }
    }

    pub fn to_saved(&self) -> SavedQueue {
        SavedQueue {
            order: self.order.clone(),
            place: self.place,
            playing_queued: self.playing_queued().cloned(),
            queued: self.queued().map(|queued| queued.song.clone()).collect(),
        }
    }

    /// `None` if it does not fit the songs of the list.
    pub fn from_saved(options: Options, songs: Vec<String>, saved: SavedQueue) -> Option<Self> {
        let mut positions = saved.order.clone();
        positions.sort_unstable();
        let has_every_song = positions.into_iter().eq(0..songs.len());
        if !has_every_song || (saved.place >= songs.len() && !songs.is_empty()) {
            return None;
        }
        let mut queue = Self {
            songs,
            order: saved.order,
            place: saved.place,
            playing_queued: saved.playing_queued.map(|song| Queued { id: 0, song }),
            goes_on_elsewhere: true,
            ..Self::new(options)
        };
        for song in saved.queued {
            queue.add(song, None);
        }
        Some(queue)
    }

    /// Soloist started again, and knows nothing of what it was told before.
    pub fn player_restarted(&mut self) {
        self.handed_over = false;
        self.leftover = false;
        self.awaiting = false;
        self.skipping = false;
        self.reported = None;
        // Until ours is played again.
        self.goes_on_elsewhere = true;
    }

    /// Plays the current song from its start.
    pub fn replay(&mut self) -> Option<Action> {
        let song = self.current()?.to_owned();
        self.awaiting = true;
        self.skipping = false;
        self.goes_on_elsewhere = false;
        Some(Action::Play(song))
    }

    pub fn queued(&self) -> impl Iterator<Item = &Queued> {
        self.queued.iter()
    }

    /// The places of the songs that follow in the list, and their positions in
    /// it. Goes on from the start when the list repeats.
    pub fn rest_of_list(&self) -> impl Iterator<Item = (usize, usize)> {
        let next = (self.place + 1).min(self.order.len());
        let again = if self.options.repeat == Repeat::Off {
            0
        } else {
            next
        };
        (next..self.order.len())
            .chain(0..again)
            .map(|place| (place, self.order[place]))
    }

    pub fn options(&self) -> Options {
        self.options
    }

    pub fn start(&mut self, songs: Vec<String>, index: usize) -> Option<Action> {
        songs.get(index)?;
        self.songs = songs;
        self.put_in_order(index);
        self.play(Next::Place(self.place))
    }

    /// More songs for the end of the list, or anywhere after the current one
    /// when they are shuffled.
    pub fn extend(&mut self, songs: Vec<String>) {
        self.change_what_is_next(|queue| {
            let known = queue.songs.len();
            queue.songs.extend(songs);
            queue.order.extend(known..queue.songs.len());
            if queue.options.shuffle {
                fastrand::shuffle(&mut queue.order[queue.place + 1..]);
            }
        });
    }

    /// Else another device chose what plays, or nothing was played yet.
    pub fn has_list(&self) -> bool {
        !self.songs.is_empty()
    }

    pub fn current(&self) -> Option<&str> {
        match &self.playing_queued {
            Some(queued) => Some(&queued.song.uri),
            None => self.song_at(self.place),
        }
    }

    /// The current song, when the user queued it.
    pub fn playing_queued(&self) -> Option<&Track> {
        self.playing_queued.as_ref().map(|queued| &queued.song)
    }

    /// The current song is from the list, and not queued by the user.
    pub fn plays_from_list(&self) -> bool {
        self.playing_queued.is_none() && self.current().is_some()
    }

    /// In front of the queued song `before`, or last for `None`.
    pub fn add(&mut self, song: Track, before: Option<u64>) {
        self.last_id += 1;
        let id = self.last_id;
        self.change_what_is_next(|queue| queue.insert(Queued { id, song }, before));
    }

    pub fn add_first(&mut self, song: Track) {
        let first = self.queued.front().map(|queued| queued.id);
        self.add(song, first);
    }

    pub fn remove(&mut self, id: u64) {
        self.change_what_is_next(|queue| queue.queued.retain(|queued| queued.id != id));
    }

    /// Puts a queued song in front of another, or last for `None`.
    pub fn move_queued(&mut self, id: u64, before: Option<u64>) {
        if before == Some(id) {
            return;
        }
        self.change_what_is_next(|queue| {
            if let Some(queued) = queue.take(id) {
                queue.insert(queued, before);
            }
        });
    }

    pub fn remove_several(&mut self, ids: &[u64]) {
        self.change_what_is_next(|queue| queue.queued.retain(|queued| !ids.contains(&queued.id)));
    }

    /// Puts queued songs together in front of another, or last for `None`.
    /// They stay in the order they had.
    pub fn move_several(&mut self, ids: &[u64], before: Option<u64>) {
        self.change_what_is_next(|queue| {
            let before = queue.first_staying_from(before, ids);
            let (moved, mut staying): (Vec<Queued>, Vec<Queued>) =
                std::mem::take(&mut queue.queued)
                    .into_iter()
                    .partition(|queued| ids.contains(&queued.id));
            let at = match before {
                // One that is gone was the first, and plays by now.
                Some(id) => staying.iter().position(|other| other.id == id),
                None => Some(staying.len()),
            };
            let after = staying.split_off(at.unwrap_or(0));
            queue.queued = staying.into_iter().chain(moved).chain(after).collect();
        });
    }

    /// One of those that move is no place to go to: the next one that stays
    /// is, or the end.
    fn first_staying_from(&self, before: Option<u64>, moved: &[u64]) -> Option<u64> {
        let Some(from) = self.queued.iter().position(|it| Some(it.id) == before) else {
            return before;
        };
        let mut ids = self.queued.iter().skip(from).map(|queued| queued.id);
        ids.find(|id| !moved.contains(id))
    }

    pub fn clear(&mut self) {
        self.change_what_is_next(|queue| queue.queued.clear());
    }

    /// Plays a queued song now. Those in front of it stay.
    pub fn play_queued(&mut self, id: u64) -> Option<Action> {
        if self.queued.front()?.id == id {
            return self.next();
        }
        let queued = self.take(id)?;
        self.queued.push_front(queued);
        self.play(Next::Queued)
    }

    /// Goes to a place in the list, if `song` is still there.
    pub fn play_in_list(&mut self, place: usize, song: &str) -> Option<Action> {
        if self.song_at(place) != Some(song) {
            return None;
        }
        if self.what_is_next() == Some(Next::Place(place)) {
            return self.next();
        }
        self.play(Next::Place(place))
    }

    /// Soloist plays what another device or app chose, and none of ours.
    pub fn follows(&self) -> bool {
        self.reported.is_some() && self.current().is_none() && !self.awaiting
    }

    /// What Soloist last said it plays, which may be another release of the
    /// current song.
    pub fn last_reported(&self) -> Option<&str> {
        self.reported.as_deref()
    }

    pub fn is_awaiting(&self) -> bool {
        self.awaiting
    }

    /// Soloist repeats the current song by itself, without a gap.
    pub fn repeats_current(&self) -> bool {
        match self.options.repeat {
            Repeat::Off => false,
            Repeat::All => {
                self.songs.len() == 1 && self.queued.is_empty() && self.playing_queued.is_none()
            }
            Repeat::One => true,
        }
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        self.options.shuffle = shuffle;
        // It is in the order from before.
        self.set_aside = None;
        self.change_what_is_next(|queue| {
            if let Some(&current) = queue.order.get(queue.place) {
                queue.put_in_order(current);
            }
        });
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.change_what_is_next(|queue| queue.options.repeat = repeat);
    }

    pub fn next(&mut self) -> Option<Action> {
        let next = self.what_is_next()?;
        if self.handed_over {
            return Some(self.skip_to(next));
        }
        self.play(next)
    }

    /// The song Soloist should go on to by itself, or was told to skip to.
    pub fn expected(&self) -> Option<&str> {
        if self.handed_over {
            return self.song_of(self.what_is_next()?);
        }
        self.current().filter(|_| self.awaiting && self.skipping)
    }

    /// Called instead of `reported` with a song that is not the `expected` one.
    /// Soloist keeps its queue when it starts again, and plays that first.
    pub fn reported_unexpected(&mut self, song: &str) -> Option<Action> {
        if self.reported.as_deref() == Some(song) {
            return None;
        }
        self.reported = Some(song.to_owned());
        if self.handed_over {
            let next = self.what_is_next()?;
            return Some(self.skip_to(next));
        }
        // There are more of them. Ours stays behind them.
        self.skipping = false;
        self.leftover = true;
        self.current().map(|song| Action::Play(song.to_owned()))
    }

    /// From a queued song, back to the one before it in the list.
    pub fn previous(&mut self) -> Option<Action> {
        if self.playing_queued.is_some() {
            return self.play(Next::Place(self.place));
        }
        self.play(Next::Place(self.place.checked_sub(1)?))
    }

    /// Called when the current song is about to end.
    pub fn hand_over(&mut self) -> Option<Action> {
        // Soloist would play a leftover first, so `reported` sorts that out.
        if self.handed_over || self.leftover || self.repeats_current() {
            return None;
        }
        let next = self.song_of(self.what_is_next()?)?.to_owned();
        if is_episode(&next) {
            // Soloist takes only songs. `ended` goes on with it.
            return None;
        }
        self.handed_over = true;
        self.awaiting = false;
        Some(Action::AddToQueue(next))
    }

    /// Called when the current song has ended and Soloist has no other.
    pub fn ended(&mut self) -> Option<Action> {
        if self.handed_over || self.awaiting {
            return None;
        }
        self.play(self.what_is_next()?)
    }

    pub fn has_leftover(&self) -> bool {
        self.leftover
    }

    /// Soloist's queue is empty.
    pub fn nothing_is_left_over(&mut self) {
        self.leftover = false;
    }

    /// Soloist has the current song as the next one too.
    pub fn is_current_handed_over(&self) -> bool {
        let next = self.what_is_next().and_then(|next| self.song_of(next));
        self.handed_over && next == self.current()
    }

    /// Called when the current song begins again, which `reported` cannot tell.
    pub fn started_over(&mut self) {
        if self.is_current_handed_over()
            && let Some(next) = self.what_is_next()
        {
            self.move_on_to(next);
        }
    }

    /// Called with every song Soloist says it plays.
    pub fn reported(&mut self, song: &str) -> Option<Action> {
        if self.awaiting && self.current() == Some(song) {
            self.awaiting = false;
        }
        if self.reported.as_deref() == Some(song) {
            return None;
        }
        self.reported = Some(song.to_owned());
        self.bring_back(song);
        if self.awaiting || self.current() == Some(song) {
            return None;
        }

        let next = self.what_is_next();
        if let (true, Some(next)) = (self.handed_over, next) {
            // Spotify may report another release of the song we handed over.
            self.move_on_to(next);
            return None;
        }
        let was_ours = self.current().is_some();
        if let (true, true, Some(next)) = (was_ours, self.leftover, next) {
            self.leftover = false;
            return self.play(next);
        }
        self.leftover = false;
        self.put_aside();
        let is_autoplay = was_ours && next.is_none() && !self.goes_on_elsewhere;
        if is_autoplay {
            return Some(Action::Pause);
        }
        // Another device chose this song, and it may play on.
        self.goes_on_elsewhere = true;
        None
    }

    fn put_aside(&mut self) {
        if self.current().is_none() {
            return;
        }
        self.set_aside = Some(SetAside {
            songs: mem::take(&mut self.songs),
            order: mem::take(&mut self.order),
            place: mem::take(&mut self.place),
            playing_queued: self.playing_queued.take(),
            goes_on_elsewhere: self.goes_on_elsewhere,
        });
    }

    fn bring_back(&mut self, song: &str) {
        let is_its_song = |list: &mut SetAside| match &list.playing_queued {
            Some(queued) => queued.song.uri == song,
            None => list.songs[list.order[list.place]] == song,
        };
        if let Some(list) = self.set_aside.take_if(is_its_song) {
            self.songs = list.songs;
            self.order = list.order;
            self.place = list.place;
            self.playing_queued = list.playing_queued;
            self.goes_on_elsewhere = list.goes_on_elsewhere;
        }
    }

    fn song_at(&self, place: usize) -> Option<&str> {
        let index = *self.order.get(place)?;
        self.songs.get(index).map(String::as_str)
    }

    fn song_of(&self, next: Next) -> Option<&str> {
        match next {
            Next::Queued => self.queued.front().map(|queued| queued.song.uri.as_str()),
            Next::Place(place) => self.song_at(place),
        }
    }

    /// What Next goes to, also while one song repeats.
    fn what_is_next(&self) -> Option<Next> {
        if !self.queued.is_empty() {
            return Some(Next::Queued);
        }
        self.next_place().map(Next::Place)
    }

    fn next_place(&self) -> Option<usize> {
        if self.place + 1 < self.order.len() {
            Some(self.place + 1)
        } else if self.options.repeat != Repeat::Off && !self.order.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// Orders the songs with the one at `index` as the current one.
    fn put_in_order(&mut self, index: usize) {
        self.order = (0..self.songs.len()).collect();
        self.place = index;
        if self.options.shuffle {
            self.order.swap(0, index);
            fastrand::shuffle(&mut self.order[1..]);
            self.place = 0;
        }
    }

    fn take(&mut self, id: u64) -> Option<Queued> {
        let at = self.queued.iter().position(|queued| queued.id == id)?;
        self.queued.remove(at)
    }

    fn insert(&mut self, queued: Queued, before: Option<u64>) {
        let at = match before {
            // One that is gone was the first, and plays by now.
            Some(id) => self.queued.iter().position(|other| other.id == id),
            None => Some(self.queued.len()),
        };
        self.queued.insert(at.unwrap_or(0), queued);
    }

    fn change_what_is_next(&mut self, change: impl FnOnce(&mut Self)) {
        let next = |queue: &Self| {
            let next = queue.what_is_next();
            next.and_then(|next| queue.song_of(next)).map(str::to_owned)
        };
        let before = next(self);
        change(self);
        if self.handed_over && next(self) != before {
            self.handed_over = false;
            self.leftover = true;
        }
    }

    /// Makes `next` the current song.
    fn move_on_to(&mut self, next: Next) {
        self.set_aside = None;
        self.playing_queued = match next {
            Next::Queued => self.queued.pop_front(),
            Next::Place(place) => {
                self.place = place;
                None
            }
        };
        self.handed_over = false;
    }

    fn skip_to(&mut self, handed_over: Next) -> Action {
        self.move_on_to(handed_over);
        self.awaiting = true;
        self.skipping = true;
        Action::SkipNext
    }

    fn play(&mut self, next: Next) -> Option<Action> {
        let song = self.song_of(next)?.to_owned();
        self.leftover |= self.handed_over;
        self.move_on_to(next);
        self.awaiting = true;
        self.skipping = false;
        self.goes_on_elsewhere = false;
        Some(Action::Play(song))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn play(song: &str) -> Option<Action> {
        Some(Action::Play(song.to_owned()))
    }

    fn playing(names: &[&str], index: usize) -> Queue {
        let mut queue = Queue::default();
        assert_eq!(queue.start(songs(names), index), play(names[index]));
        assert_eq!(queue.reported(names[index]), None);
        queue
    }

    #[test]
    fn a_restarted_player_gets_the_song_and_what_follows_again() {
        let mut queue = playing(&["a", "b", "c"], 0);
        queue.add(
            Track {
                uri: "queued".into(),
                ..Track::default()
            },
            None,
        );
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("queued".into())));
        queue.player_restarted();
        assert_eq!(queue.replay(), play("a"));
        assert!(queue.is_awaiting());
        assert_eq!(queue.reported("a"), None);
        assert!(!queue.is_awaiting());
        assert_eq!(queue.next(), play("queued"), "not a skip to nothing");
        assert_eq!(queue.reported("queued"), None);
        assert_eq!(queue.next(), play("b"));
        assert_eq!(Queue::default().replay(), None);
    }

    #[test]
    fn a_list_plays_through_and_then_pauses() {
        let mut queue = playing(&["a", "b"], 0);
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("b".into())));
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.reported("b"), None);
        assert_eq!(queue.current(), Some("b"));
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.reported("autoplay"), Some(Action::Pause));
    }

    #[test]
    fn next_uses_the_song_already_handed_over() {
        let mut queue = playing(&["a", "b", "c"], 0);
        queue.hand_over();
        assert_eq!(queue.next(), Some(Action::SkipNext));
        assert_eq!(queue.reported("b"), None);
        assert_eq!(queue.next(), play("c"));
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn a_leftover_song_is_replaced_by_the_right_one() {
        let mut queue = playing(&["a", "b"], 0);
        queue.hand_over();
        assert_eq!(queue.start(songs(&["x", "y", "z"]), 0), play("x"));
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.reported("b"), play("y"));
        assert_eq!(queue.reported("y"), None);
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("z".into())));
    }

    #[test]
    fn songs_from_before_a_restart_are_skipped() {
        let mut queue = playing(&["a", "b", "c"], 0);
        assert_eq!(queue.expected(), None);
        queue.hand_over();
        assert_eq!(queue.expected(), Some("b"));
        assert_eq!(queue.reported_unexpected("old"), Some(Action::SkipNext));
        assert_eq!(queue.current(), Some("b"));
        assert!(queue.is_awaiting(), "so that the old one is not shown");
        assert_eq!(queue.reported_unexpected("old"), None, "still the same one");
        assert_eq!(queue.reported("b"), None);
        assert!(!queue.is_awaiting());
        assert_eq!(queue.expected(), None);
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("c".into())));
    }

    #[test]
    fn many_songs_from_before_a_restart_are_not_skipped_one_by_one() {
        let mut queue = playing(&["a", "b", "c"], 0);
        queue.hand_over();
        assert_eq!(queue.next(), Some(Action::SkipNext));
        assert_eq!(queue.expected(), Some("b"));
        assert_eq!(queue.reported_unexpected("old"), play("b"));
        assert_eq!(queue.expected(), None);
        assert_eq!(queue.reported("b"), None);
        assert_eq!(queue.hand_over(), None, "it would come after older ones");
        assert_eq!(queue.reported("older"), play("c"));
        assert_eq!(queue.reported("c"), None);
        assert_eq!(queue.current(), Some("c"));
    }

    #[test]
    fn quick_clicks_ignore_songs_passed_over() {
        let mut queue = playing(&["a", "b", "c"], 0);
        queue.next();
        queue.next();
        assert_eq!(queue.reported("b"), None);
        assert_eq!(queue.current(), Some("c"));
        assert!(queue.is_awaiting());
        assert_eq!(queue.reported("c"), None);
        assert!(!queue.is_awaiting());
    }

    #[test]
    fn replaying_the_same_song_is_not_a_change() {
        let mut queue = playing(&["a", "b"], 0);
        assert_eq!(queue.start(songs(&["a", "b"]), 0), play("a"));
        assert_eq!(queue.reported("a"), None);
        assert!(!queue.is_awaiting());
    }

    #[test]
    fn the_list_goes_on_after_a_switch_to_another_device_and_back() {
        // Soloist reports another release of the song for a moment.
        let mut queue = playing(&["a", "b", "c"], 1);
        assert_eq!(queue.reported("b, another release"), None);
        assert_eq!(queue.reported("b"), None);
        assert_eq!(queue.current(), Some("b"));
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("c".into())));
        assert_eq!(queue.reported("c"), None);
        assert_eq!(queue.previous(), play("b"));
    }

    #[test]
    fn a_queued_song_goes_on_after_a_switch_too() {
        let mut queue = playing(&["a", "b"], 0);
        queue.add(song("x"), None);
        assert_eq!(queue.next(), play("x"));
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.reported("x, another release"), None);
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.current(), Some("x"));
        assert_eq!(queue.next(), play("b"));
    }

    #[test]
    fn a_list_that_was_left_does_not_come_back_once_another_one_plays() {
        let mut queue = playing(&["a", "b"], 0);
        assert_eq!(queue.reported("elsewhere"), None);
        assert_eq!(queue.start(songs(&["c", "d"]), 0), play("c"));
        assert_eq!(queue.reported("c"), None);
        assert_eq!(queue.reported("elsewhere"), None);
        assert_eq!(queue.reported("a"), None);
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn an_episode_waits_until_the_one_before_it_has_ended() {
        let (first, second) = ("spotify:episode:1", "spotify:episode:2");
        let mut queue = playing(&["a", first, second], 0);
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.ended(), play(first));
        assert_eq!(queue.ended(), None, "it has yet to begin");
        assert_eq!(queue.reported("a"), None, "Soloist goes back to its start");
        assert_eq!(queue.reported(first), None);
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.ended(), play(second));
        assert_eq!(queue.reported(second), None);
        assert_eq!(queue.ended(), None, "it was the last one");
        assert_eq!(queue.current(), Some(second));

        let mut queue = playing(&[first, "b"], 0);
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("b".into())));
        assert_eq!(queue.ended(), None, "Soloist goes on by itself");
    }

    #[test]
    fn another_device_choosing_a_song_ends_the_queue() {
        let mut queue = playing(&["a", "b"], 0);
        assert_eq!(queue.reported("elsewhere"), None);
        assert_eq!(queue.current(), None);
        assert_eq!(queue.next(), None);
    }

    fn song(uri: &str) -> Track {
        Track {
            uri: uri.to_owned(),
            ..Track::default()
        }
    }

    fn queued(queue: &Queue) -> String {
        queue.queued().map(|it| it.song.uri.as_str()).collect()
    }

    fn id(queue: &Queue, uri: &str) -> u64 {
        queue.queued().find(|it| it.song.uri == uri).unwrap().id
    }

    #[test]
    fn queued_songs_play_before_the_list_goes_on_where_it_was() {
        let mut queue = playing(&["a", "b"], 0);
        queue.add(song("x"), None);
        queue.add(song("y"), None);
        queue.add_first(song("z"));
        assert_eq!(queued(&queue), "zxy");
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("z".into())));
        assert_eq!(queue.reported("z"), None);
        assert_eq!((queue.current(), &*queued(&queue)), (Some("z"), "xy"));
        assert_eq!(queue.next(), play("x"));
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.previous(), play("a"), "the list was at a");
        assert_eq!(queue.reported("a"), None);
        assert_eq!(queue.next(), play("y"));
        assert_eq!(queue.next(), play("b"));
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn queued_songs_are_moved_removed_and_cleared() {
        let mut queue = playing(&["a", "b"], 0);
        for uri in ["x", "y", "z"] {
            queue.add(song(uri), None);
        }
        let (x, y, z) = (id(&queue, "x"), id(&queue, "y"), id(&queue, "z"));
        queue.move_queued(z, Some(x));
        assert_eq!(queued(&queue), "zxy");
        queue.move_queued(z, Some(z));
        assert_eq!(queued(&queue), "zxy");
        queue.move_queued(z, None);
        assert_eq!(queued(&queue), "xyz");
        queue.remove(y);
        assert_eq!(queued(&queue), "xz");
        queue.move_queued(y, None);
        assert_eq!(queued(&queue), "xz", "it is gone");
        queue.move_queued(z, Some(y));
        assert_eq!(queued(&queue), "zx", "y would play by now");
        queue.clear();
        assert_eq!(queue.next(), play("b"));
    }

    /// Five queued songs, `x` twice, and their ids.
    fn with_five_queued() -> (Queue, [u64; 5]) {
        let mut queue = playing(&["a", "b"], 0);
        for uri in ["v", "x", "y", "x", "z"] {
            queue.add(song(uri), None);
        }
        let ids: Vec<u64> = queue.queued().map(|it| it.id).collect();
        (queue, ids.try_into().unwrap())
    }

    #[test]
    fn several_queued_songs_move_together_in_their_order() {
        let (mut queue, [v, first_x, y, second_x, z]) = with_five_queued();
        queue.move_several(&[second_x, v], Some(z));
        assert_eq!(queued(&queue), "xyvxz", "as a block, in the order they had");
        assert_eq!(
            queue.queued().nth(3).unwrap().id,
            second_x,
            "not the other x"
        );
        queue.move_several(&[first_x, y], None);
        assert_eq!(queued(&queue), "vxzxy", "to the end");
        queue.move_several(&[z, y], Some(v));
        assert_eq!(queued(&queue), "zyvxx", "to the front");
        queue.move_several(&[y], Some(second_x));
        assert_eq!(queued(&queue), "zvyxx", "one alone moves as well");
    }

    #[test]
    fn songs_moved_onto_one_of_themselves_go_where_it_was() {
        let (mut queue, [v, first_x, y, second_x, z]) = with_five_queued();
        queue.move_several(&[first_x, second_x], Some(second_x));
        assert_eq!(queued(&queue), "vyxxz", "before the next one that stays");
        queue.move_several(&[v, first_x], Some(first_x));
        assert_eq!(queued(&queue), "yvxxz");
        queue.move_several(&[first_x, z], Some(z));
        assert_eq!(queued(&queue), "yvxxz", "none stays after it: the end");
        queue.move_several(&[y, v], Some(y));
        assert_eq!(queued(&queue), "yvxxz", "they are there already");
    }

    #[test]
    fn moving_several_leaves_out_what_is_not_there() {
        let (mut queue, [v, first_x, y, _, z]) = with_five_queued();
        queue.move_several(&[], Some(v));
        assert_eq!(queued(&queue), "vxyxz", "none to move");
        queue.remove(y);
        queue.move_several(&[z, y, 1234], Some(first_x));
        assert_eq!(queued(&queue), "vzxx", "y is gone");
        queue.move_several(&[y, 1234], None);
        assert_eq!(queued(&queue), "vzxx", "none of them is left");
        queue.move_several(&[first_x, z], Some(y));
        assert_eq!(queued(&queue), "zxvx", "y would play by now");
        queue.move_several(&[v, y], Some(y));
        assert_eq!(queued(&queue), "vzxx", "also when it was to move itself");
    }

    #[test]
    fn several_queued_songs_are_removed_at_once() {
        let (mut queue, [v, first_x, y, second_x, z]) = with_five_queued();
        queue.remove_several(&[]);
        assert_eq!(queued(&queue), "vxyxz");
        queue.remove_several(&[second_x, v]);
        assert_eq!(queued(&queue), "xyz");
        assert_eq!(id(&queue, "x"), first_x, "the other x stays");
        queue.remove_several(&[v, 1234]);
        assert_eq!(queued(&queue), "xyz", "they are gone already");
        queue.remove_several(&[z, v, y]);
        assert_eq!(queued(&queue), "x");
        queue.remove_several(&[first_x]);
        assert_eq!(queue.next(), play("b"), "the list goes on");
    }

    #[test]
    fn moving_the_next_song_away_replaces_the_one_handed_over() {
        let (mut queue, [v, first_x, ..]) = with_five_queued();
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("v".into())));
        queue.move_several(&[first_x], None);
        assert!(!queue.has_leftover(), "v is still next");
        queue.move_several(&[v, first_x], None);
        assert!(queue.has_leftover(), "y is next now");
    }

    #[test]
    fn shuffle_and_another_list_leave_queued_songs_as_they_are() {
        let mut queue = playing(&["a", "b", "c", "d"], 0);
        for uri in ["x", "y", "z"] {
            queue.add(song(uri), None);
        }
        queue.set_shuffle(true);
        assert_eq!(queued(&queue), "xyz");
        assert_eq!(queue.start(songs(&["e", "f"]), 1), play("f"));
        assert_eq!(queued(&queue), "xyz");
        assert_eq!(queue.next(), play("x"));
        assert_eq!(queue.next(), play("y"));
        queue.set_shuffle(false);
        assert_eq!(queue.next(), play("z"));
        assert_eq!(queue.next(), None, "f was the last");
    }

    #[test]
    fn a_change_after_the_hand_over_is_put_right_when_the_song_ends() {
        let mut queue = playing(&["a", "b"], 0);
        queue.hand_over();
        queue.add(song("x"), None);
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.reported("b"), play("x"));
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.next(), play("b"));

        let mut queue = playing(&["a", "b"], 0);
        queue.add(song("x"), None);
        queue.hand_over();
        queue.add(song("y"), None);
        assert_eq!(queue.next(), Some(Action::SkipNext), "x is still next");
        assert_eq!(queue.current(), Some("x"));
        queue.reported("x");
        queue.hand_over();
        queue.clear();
        assert_eq!(queue.reported("y"), play("b"));
    }

    #[test]
    fn the_song_that_plays_can_be_queued_too() {
        let mut queue = playing(&["a", "b"], 0);
        queue.add(song("a"), None);
        assert!(!queue.is_current_handed_over());
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("a".into())));
        assert_eq!(queue.reported("a"), None);
        assert!(queue.is_current_handed_over());
        assert_eq!(queued(&queue), "a");
        queue.started_over();
        assert_eq!(queued(&queue), "");
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("b".into())));
        queue.started_over();
        assert_eq!(queue.current(), Some("a"), "b is not the same song");
    }

    #[test]
    fn any_song_on_the_queue_page_can_be_played_now() {
        let mut queue = playing(&["a", "b", "c", "d"], 0);
        for uri in ["x", "y"] {
            queue.add(song(uri), None);
        }
        let rest: Vec<_> = queue.rest_of_list().collect();
        assert_eq!(rest, [(1, 1), (2, 2), (3, 3)]);
        assert_eq!(queue.play_in_list(2, "gone"), None);
        assert_eq!(queue.play_in_list(2, "c"), play("c"));
        assert_eq!(queued(&queue), "xy");
        assert_eq!(queue.play_queued(id(&queue, "y")), play("y"));
        assert_eq!(queued(&queue), "x");
        assert_eq!(queue.play_queued(99), None);

        queue.set_repeat(Repeat::All);
        let rest: Vec<_> = queue.rest_of_list().map(|(place, _)| place).collect();
        assert_eq!(rest, [3, 0, 1, 2]);
    }

    #[test]
    fn a_list_of_one_song_repeats_after_the_queued_songs() {
        let mut queue = playing(&["a"], 0);
        queue.set_repeat(Repeat::All);
        assert!(queue.repeats_current());
        queue.add(song("x"), None);
        assert!(!queue.repeats_current());
        assert_eq!(queue.next(), play("x"));
        assert!(!queue.repeats_current());
        queue.reported("x");
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("a".into())));
        queue.reported("a");
        assert!(queue.repeats_current());
    }

    #[test]
    fn queued_songs_play_without_a_list_and_then_it_pauses() {
        let mut queue = Queue::default();
        queue.add(song("x"), None);
        assert_eq!(queue.next(), play("x"));
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.previous(), None);
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.reported("autoplay"), Some(Action::Pause));
    }

    #[test]
    fn songs_another_device_chose_go_on_after_the_queued_ones() {
        let mut queue = playing(&["a", "b"], 0);
        queue.add(song("x"), None);
        assert_eq!(queue.reported("elsewhere"), None);
        assert_eq!((queue.current(), &*queued(&queue)), (None, "x"));
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("x".into())));
        assert_eq!(queue.reported("x"), None);
        assert_eq!(queue.current(), Some("x"));
        assert_eq!(queue.reported("elsewhere 2"), None);
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn queued_songs_survive_a_restart_of_soloist() {
        let mut queue = playing(&["a"], 0);
        queue.add(song("x"), None);
        let saved: Vec<Queued> = queue.queued().cloned().collect();
        let mut queue = Queue::with_queued(Options::default(), saved);
        queue.add(song("y"), None);
        assert_eq!(queued(&queue), "xy");
        assert_ne!(id(&queue, "x"), id(&queue, "y"));
    }

    fn saved_and_read(queue: &Queue, names: &[&str]) -> Option<Queue> {
        let saved = serde_json::to_string(&queue.to_saved()).unwrap();
        let saved = serde_json::from_str(&saved).unwrap();
        Queue::from_saved(queue.options(), songs(names), saved)
    }

    #[test]
    fn a_saved_queue_goes_on_in_the_same_order() {
        let names = ["a", "b", "c", "d", "e"];
        let mut before = playing(&names, 2);
        before.set_shuffle(true);
        before.next();
        before.add(song("x"), None);
        before.add(song("y"), None);
        before.next();
        let mut after = saved_and_read(&before, &names).unwrap();
        assert_eq!(after.current(), Some("x"));
        assert_eq!(queued(&after), "y");
        assert!(after.rest_of_list().eq(before.rest_of_list()));
        assert_eq!(after.replay(), play("x"));
        for _ in 0..3 {
            assert_eq!(after.next(), before.next());
        }
        for _ in 0..4 {
            assert_eq!(after.previous(), before.previous());
        }
        assert_eq!(after.current(), Some("c"));
    }

    #[test]
    fn a_saved_queue_that_does_not_fit_its_songs_is_refused() {
        let queue = playing(&["a", "b", "c"], 2);
        assert!(saved_and_read(&queue, &["a", "b", "c"]).is_some());
        for names in [&[] as &[&str], &["a", "b"], &["a", "b", "c", "d"]] {
            assert!(saved_and_read(&queue, names).is_none(), "{names:?}");
        }
        for (order, place) in [("[0,0]", 0), ("[0,2]", 0), ("[0,1]", 2)] {
            let saved =
                format!(r#"{{"order":{order},"place":{place},"playing_queued":null,"queued":[]}}"#);
            let saved = serde_json::from_str(&saved).unwrap();
            let queue = Queue::from_saved(Options::default(), songs(&["a", "b"]), saved);
            assert!(queue.is_none(), "{order} {place}");
        }
        assert!(saved_and_read(&Queue::default(), &[]).is_some());
    }

    #[test]
    fn another_device_is_not_paused_after_a_restart() {
        let mut queue = playing(&["a", "b"], 1);
        let mut saved = saved_and_read(&queue, &["a", "b"]).unwrap();
        assert_eq!(saved.reported("phone"), None);
        queue.player_restarted();
        assert_eq!(queue.reported("phone"), None);
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn a_position_outside_the_list_does_nothing() {
        let mut queue = Queue::default();
        assert_eq!(queue.start(Vec::new(), 0), None);
        assert_eq!(queue.start(songs(&["a"]), 5), None);
        assert_eq!(queue.previous(), None);
        assert_eq!(queue.hand_over(), None);
    }
    fn set(queue: &mut Queue, options: Options) {
        queue.set_shuffle(options.shuffle);
        queue.set_repeat(options.repeat);
    }

    const SHUFFLE: Options = Options {
        shuffle: true,
        repeat: Repeat::Off,
    };

    #[test]
    fn shuffle_plays_every_song_once_starting_with_the_chosen_one() {
        let names: Vec<String> = (0..50).map(|number| number.to_string()).collect();
        let mut queue = Queue::new(SHUFFLE);
        assert_eq!(queue.start(names.clone(), 7), play("7"));
        let mut played = vec!["7".to_owned()];
        while let Some(Action::Play(song)) = queue.next() {
            played.push(song);
        }
        assert_ne!(played[1..], names[8..], "50 songs stay in order by chance");
        played.sort_by_key(|song| song.parse::<u32>().unwrap());
        assert_eq!(played, names);
    }

    #[test]
    fn more_songs_follow_those_of_the_list() {
        let mut queue = playing(&["a", "b"], 1);
        assert_eq!(queue.hand_over(), None, "b is the last");
        queue.extend(songs(&["c", "d"]));
        assert_eq!(queue.current(), Some("b"));
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("c".into())));
        queue.extend(songs(&["e"]));
        assert_eq!(queue.reported("c"), None, "it was handed over before");
        assert_eq!(queue.next(), play("d"));
        assert_eq!(queue.next(), play("e"));
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn more_songs_are_shuffled_among_those_still_to_come() {
        let mut queue = Queue::new(SHUFFLE);
        queue.start(songs(&["a", "b", "c"]), 0);
        let Some(Action::Play(second)) = queue.next() else {
            panic!("nothing plays");
        };
        let more: Vec<String> = (0..50).map(|number| number.to_string()).collect();
        queue.extend(more.clone());
        assert_eq!(queue.current(), Some(second.as_str()));
        let mut played = vec!["a".to_owned(), second];
        while let Some(Action::Play(song)) = queue.next() {
            played.push(song);
        }
        assert_ne!(played[3..], more, "50 songs stay in order by chance");
        let mut expected = [songs(&["a", "b", "c"]), more].concat();
        expected.sort();
        played.sort();
        assert_eq!(played, expected);
    }

    #[test]
    fn switching_shuffle_off_goes_on_from_the_current_song() {
        let mut queue = playing(&["a", "b", "c", "d"], 1);
        queue.set_shuffle(true);
        assert_eq!(queue.current(), Some("b"));
        queue.set_shuffle(false);
        assert_eq!(queue.next(), play("c"));
        assert_eq!(queue.previous(), play("b"));
    }

    #[test]
    fn repeating_the_list_starts_over() {
        let mut queue = playing(&["a", "b"], 1);
        queue.set_repeat(Repeat::All);
        assert!(!queue.repeats_current());
        assert_eq!(queue.hand_over(), Some(Action::AddToQueue("a".into())));
        assert_eq!(queue.reported("a"), None);
        assert_eq!(queue.next(), play("b"));
        assert_eq!(queue.next(), play("a"));
    }

    #[test]
    fn a_repeating_song_is_left_to_soloist_until_next_is_pressed() {
        let mut queue = playing(&["a", "b"], 0);
        queue.set_repeat(Repeat::One);
        assert!(queue.repeats_current());
        assert_eq!(queue.hand_over(), None);
        assert_eq!(queue.reported("a"), None);
        assert_eq!(queue.next(), play("b"));

        let mut single = playing(&["a"], 0);
        single.set_repeat(Repeat::All);
        assert!(single.repeats_current());
        assert_eq!(single.hand_over(), None);
    }

    #[test]
    fn a_song_handed_over_before_the_options_changed_is_replaced() {
        let mut queue = playing(&["a", "b"], 1);
        queue.set_repeat(Repeat::All);
        queue.hand_over();
        queue.set_repeat(Repeat::Off);
        assert_eq!(queue.reported("a"), Some(Action::Pause));

        let mut queue = playing(&["a", "b", "c"], 0);
        queue.hand_over();
        queue.set_repeat(Repeat::All);
        assert_eq!(queue.next(), Some(Action::SkipNext), "b is still next");
    }

    #[test]
    fn options_can_change_while_nothing_plays() {
        let mut queue = Queue::default();
        for repeat in [Repeat::One, Repeat::All] {
            set(
                &mut queue,
                Options {
                    shuffle: true,
                    repeat,
                },
            );
            assert_eq!(queue.next(), None);
            assert_eq!(queue.hand_over(), None);
        }
        assert_eq!(queue.start(songs(&["a"]), 0), play("a"));
    }
}
