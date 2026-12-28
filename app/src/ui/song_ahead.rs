//! What follows the song that plays, and when. The pickup lands on the record
//! as the next song begins. The record is flipped or swapped just before that,
//! so that it lies ready by then, but only when Soloist lets the two songs
//! overlap: it does not where one goes on into the other without a gap.

use super::App;
use crate::{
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

/// The song that follows by itself, which is the same one when it repeats.
pub struct NextSong {
    pub next: Playback,
    /// Until it begins. Below 0 when it should have begun.
    pub seconds: f32,
}

/// Known well before the record is changed, as its pictures take a while to come.
pub struct SongAhead {
    pub change: Change,
    pub next: Playback,
    /// In seconds. `None` when the record is not changed: the next song begins
    /// only once this one has ended, or Soloist has not told yet.
    pub until_landed: Option<f32>,
}

impl App {
    pub(super) fn next_song(&self) -> Option<NextSong> {
        let shown = self.playback.as_ref().filter(|shown| shown.is_here)?;
        let next = if self.options.repeat == Repeat::One {
            shown.clone()
        } else {
            self.upcoming(shown)?
        };
        let seconds = until_next(shown)?;
        (seconds >= -LATEST).then_some(NextSong { next, seconds })
    }

    fn upcoming(&self, shown: &Playback) -> Option<Playback> {
        let queued = self.up_next.queued.first();
        let from_list = self.up_next.list.first();
        let (track, list) = match (queued, from_list) {
            (Some(queued), _) => (&queued.song, None),
            (None, Some(upcoming)) => (&upcoming.song, self.up_next.source.clone()),
            (None, None) => return None,
        };
        Some(Playback {
            track: track.clone(),
            list,
            ..shown.clone()
        })
    }

    pub(super) fn song_ahead(&self) -> Option<SongAhead> {
        self.crossfade.filter(|crossfade| crossfade.is_long())?;
        let is_wanted = self.settings.changes_record && self.settings.animations;
        let is_repeated = self.options.repeat == Repeat::One;
        if !is_wanted || self.record_place() == Place::Off || is_repeated {
            return None;
        }
        let NextSong { next, seconds } = self.next_song()?;
        let shown = self.playback.as_ref()?;
        // Episodes do not overlap.
        let is_overlapped = !is_episode(&next.track.uri) && !is_episode(&shown.track.uri);
        if next.track.uri == shown.track.uri || !is_overlapped {
            return None;
        }
        let lead = if self.settings.shows_pickup {
            SPINS_BEFORE_PICKUP
        } else {
            0.0
        };
        Some(SongAhead {
            change: self.change_between(shown, &next),
            next,
            until_landed: shown.overlap.map(|_| seconds - lead),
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

/// In seconds, and `None` for a song of unknown length. The next one begins
/// when this one has ended, or earlier by what Soloist lets them overlap.
fn until_next(shown: &Playback) -> Option<f32> {
    let length = Some(shown.duration()).filter(|length| !length.is_zero())?;
    let begins_at = length.saturating_sub(shown.overlap.unwrap_or_default());
    Some(begins_at.as_secs_f32() - shown.clock.now().as_secs_f32())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{crossfade::Crossfade, player::HAND_OVER_BEFORE_END};

    #[test]
    fn an_overlap_is_told_before_the_record_has_to_change_for_it() {
        // Soloist tells once it has the next song. A second for its answer.
        let told = HAND_OVER_BEFORE_END.as_secs_f32() - 1.0;
        let longest = Crossfade::all().last().unwrap().duration().as_secs_f32();
        let until_landed = told - longest - SPINS_BEFORE_PICKUP;
        assert!(Change::is_early(until_landed), "{until_landed}");
    }
}
