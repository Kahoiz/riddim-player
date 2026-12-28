//! How often each song was played here, for the wear on its record.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const PLAYS: &str = "play-counts";
/// With fewer plays a record looks new.
const FIRST_WEAR: u32 = 5;
/// From this many on it gets no worse.
const WORN: u32 = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Plays(BTreeMap<String, u32>);

impl Plays {
    pub fn add(&mut self, song: &str) {
        let count = self.0.entry(song.to_owned()).or_default();
        *count = count.saturating_add(1);
    }

    pub fn of(&self, song: &str) -> u32 {
        self.0.get(song).copied().unwrap_or(0)
    }

    /// From 0 for a record that looks new to 1 for one that is worn.
    pub fn wear(&self, song: &str) -> f32 {
        let beyond_new = self.of(song).saturating_sub(FIRST_WEAR - 1);
        let share = beyond_new as f32 / (WORN - FIRST_WEAR + 1) as f32;
        share.min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_wears_with_its_plays_from_the_fifth_to_the_sixtieth() {
        let mut plays = Plays::default();
        let mut worn = Vec::new();
        for _ in 0..70 {
            plays.add("song");
            worn.push(plays.wear("song"));
        }
        assert!(worn[..4].iter().all(|wear| *wear == 0.0), "like new");
        assert!(worn[4] > 0.0 && worn[4] < 0.05, "{}", worn[4]);
        assert!(worn.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(worn[59], 1.0);
        assert_eq!(worn[69], 1.0, "no worse");
        assert_eq!(plays.of("song"), 70);
        assert_eq!((plays.of("other"), plays.wear("other")), (0, 0.0));
    }

    #[test]
    fn counts_are_kept_as_they_were_saved_and_never_overflow() {
        let saved = r#"{"a":3,"b":4294967295}"#;
        let mut plays: Plays = serde_json::from_str(saved).unwrap();
        plays.add("a");
        plays.add("b");
        plays.add("");
        assert_eq!(
            (plays.of("a"), plays.of("b"), plays.of("")),
            (4, u32::MAX, 1)
        );
        assert_eq!(plays.wear("b"), 1.0);
        let again: Plays = serde_json::from_str(&serde_json::to_string(&plays).unwrap()).unwrap();
        assert_eq!(again, plays);
        for odd in [r#"{"a":-1}"#, r#"{"a":"many"}"#, "[]", r#"{"a":1.5}"#] {
            assert!(serde_json::from_str::<Plays>(odd).is_err(), "{odd}");
        }
    }
}
