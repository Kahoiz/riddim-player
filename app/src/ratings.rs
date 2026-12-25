//! The user's own star ratings. Spotify has none, so they are kept on this
//! computer.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use serde::{Deserialize, Serialize};

use crate::model::Track;

pub const STARS: u8 = 5;

/// Counted in half stars, from 1 to 10.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Rating(u8);

impl Rating {
    /// The nearest rating there is.
    pub fn from_half_stars(half_stars: u8) -> Self {
        Self(half_stars.clamp(1, 2 * STARS))
    }

    pub fn stars(self) -> f32 {
        f32::from(self.0) / 2.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ratings {
    songs: BTreeMap<String, Rating>,
    /// Lists shown with the best songs first.
    sorted: BTreeSet<String>,
}

impl Ratings {
    pub fn get(&self, song: &str) -> Option<Rating> {
        self.songs.get(song).copied()
    }

    /// `None` removes the rating.
    pub fn rate(&mut self, song: &str, rating: Option<Rating>) {
        match rating {
            Some(rating) => self.songs.insert(song.to_owned(), rating),
            None => self.songs.remove(song),
        };
    }

    pub fn sorts(&self, list: &str) -> bool {
        self.sorted.contains(list)
    }

    pub fn set_sorted(&mut self, list: &str, sorted: bool) {
        if sorted {
            self.sorted.insert(list.to_owned());
        } else {
            self.sorted.remove(list);
        }
    }

    /// The best first and unrated songs last. Equals keep their order.
    pub fn sort(&self, tracks: &mut [Track]) {
        tracks.sort_by_key(|track| Reverse(self.get(&track.uri)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_saved_by_an_earlier_version_are_kept() {
        let saved = r#"{"songs":{"song":9},"sorted":["rock"],"imported":true}"#;
        let ratings: Ratings = serde_json::from_str(saved).unwrap();
        assert_eq!(ratings.get("song"), Some(Rating::from_half_stars(9)));
        assert!(ratings.sorts("rock"));
    }

    #[test]
    fn a_rating_can_be_changed_and_removed() {
        let mut ratings = Ratings::default();
        ratings.rate("song", Some(Rating::from_half_stars(7)));
        ratings.rate("song", Some(Rating::from_half_stars(9)));
        assert_eq!(ratings.get("song").unwrap().stars(), 4.5);
        ratings.rate("song", None);
        assert_eq!(ratings, Ratings::default());
    }

    #[test]
    fn ratings_stay_between_half_a_star_and_five() {
        assert_eq!(Rating::from_half_stars(0).stars(), 0.5);
        assert_eq!(Rating::from_half_stars(200).stars(), 5.0);
    }

    #[test]
    fn sorting_puts_the_best_first_and_unrated_last() {
        let mut ratings = Ratings::default();
        for (song, half_stars) in [("good", 8), ("bad", 1), ("best", 10), ("as good", 8)] {
            ratings.rate(song, Some(Rating::from_half_stars(half_stars)));
        }
        let mut tracks = ["new", "bad", "good", "best", "newer", "as good"].map(|uri| Track {
            uri: uri.into(),
            ..Track::default()
        });
        ratings.sort(&mut tracks);
        assert_eq!(
            tracks.map(|track| track.uri),
            ["best", "good", "as good", "bad", "new", "newer"]
        );
    }

    #[test]
    fn each_list_is_sorted_on_its_own() {
        let mut ratings = Ratings::default();
        ratings.set_sorted("rock", true);
        assert!(ratings.sorts("rock") && !ratings.sorts("jazz"));
        ratings.set_sorted("rock", false);
        assert!(!ratings.sorts("rock"));
    }
}
