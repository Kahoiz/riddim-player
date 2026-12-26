//! The record is flipped or swapped just before the next song begins, so that it
//! lies ready by then.

use super::App;
use crate::{
    crossfade::Crossfade,
    motion,
    player::Playback,
    queue::Repeat,
    spotify::is_episode,
    vinyl::{Change, Place},
};

/// In seconds. The record spins by the time the pickup is down.
const SPINS_BEFORE_PICKUP: f32 = motion::SWING + 0.25;
/// In seconds. The next song will not come if it is later than this.
const LATEST: f32 = 3.0;

pub struct SongAhead {
    pub change: Change,
    pub next: Playback,
    /// Until it begins.
    pub seconds: f32,
    pub until_landed: f32,
}

impl App {
    pub(super) fn song_ahead(&self) -> Option<SongAhead> {
        let shown = self.playback.as_ref().filter(|shown| shown.is_here)?;
        let crossfade = self.crossfade.filter(|crossfade| crossfade.is_long())?;
        let is_wanted = self.settings.changes_record && self.settings.animations;
        let is_repeated = self.options.repeat == Repeat::One;
        if !is_wanted || self.record_place() == Place::Off || is_repeated {
            return None;
        }
        let seconds = until_next(shown, crossfade);
        let queued = self.up_next.queued.first();
        let from_list = self.up_next.list.first();
        let (track, list) = match (queued, from_list) {
            (Some(queued), _) => (&queued.song, None),
            (None, Some(upcoming)) => (&upcoming.song, self.up_next.source.clone()),
            (None, None) => return None,
        };
        // Episodes do not overlap.
        let is_overlapped = !is_episode(&track.uri) && !is_episode(&shown.track.uri);
        if seconds < -LATEST || track.uri == shown.track.uri || !is_overlapped {
            return None;
        }
        let next = Playback {
            track: track.clone(),
            list,
            ..shown.clone()
        };
        let until_landed = if self.settings.shows_pickup {
            seconds - SPINS_BEFORE_PICKUP
        } else {
            seconds
        };
        Some(SongAhead {
            change: self.change_between(shown, &next),
            next,
            seconds,
            until_landed,
        })
    }

    fn change_between(&self, shown: &Playback, next: &Playback) -> Change {
        let lists = [shown, next].map(|playback| self.playlist_on_record(playback));
        let is_same = match lists {
            [None, None] => next.track.is_on_album_of(&shown.track),
            [before, after] => before == after,
        };
        if is_same { Change::Flip } else { Change::Swap }
    }
}

/// In seconds. Below 0 when it should have begun.
fn until_next(shown: &Playback, crossfade: Crossfade) -> f32 {
    let begins_at = shown.duration().as_secs_f32() - crossfade.duration().as_secs_f32();
    begins_at - shown.clock.now().as_secs_f32()
}
