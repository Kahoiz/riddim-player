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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Rating(u8);

/// Which rated songs belong together, as those of four stars and more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rule {
    pub stars: Rating,
    /// Not those with more stars.
    pub is_exact: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            stars: Rating(2 * STARS - 2),
            is_exact: false,
        }
    }
}

impl Rule {
    pub fn takes(self, rating: Rating) -> bool {
        if self.is_exact {
            rating == self.stars
        } else {
            rating >= self.stars
        }
    }

    /// Such as "4.5 stars and up".
    pub fn name(self) -> String {
        let stars = self.stars.stars();
        let counted = if stars == 1.0 { "star" } else { "stars" };
        let highest = self.stars.0 == 2 * STARS;
        if self.is_exact || highest {
            format!("{stars} {counted}")
        } else {
            format!("{stars} {counted} and up")
        }
    }
}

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

    pub fn rated(&self) -> impl Iterator<Item = &str> {
        self.songs.keys().map(String::as_str)
    }

    /// The songs `rule` takes, the best first.
    pub fn songs_by(&self, rule: Rule) -> Vec<&str> {
        let mut songs: Vec<(&str, Rating)> = self
            .songs
            .iter()
            .filter(|(_, rating)| rule.takes(**rating))
            .map(|(song, rating)| (song.as_str(), *rating))
            .collect();
        songs.sort_by_key(|(_, rating)| Reverse(*rating));
        songs.into_iter().map(|(song, _)| song).collect()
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
    fn a_rule_takes_the_songs_with_its_stars_or_more_the_best_first() {
        let mut ratings = Ratings::default();
        for (song, half_stars) in [("d", 8), ("a", 1), ("c", 10), ("b", 8), ("e", 9)] {
            ratings.rate(song, Some(Rating::from_half_stars(half_stars)));
        }
        let rule = |half_stars, is_exact| Rule {
            stars: Rating::from_half_stars(half_stars),
            is_exact,
        };
        assert_eq!(ratings.songs_by(Rule::default()), ["c", "e", "b", "d"]);
        assert_eq!(ratings.songs_by(rule(8, true)), ["b", "d"]);
        assert_eq!(ratings.songs_by(rule(10, false)), ["c"]);
        assert_eq!(ratings.songs_by(rule(1, false)).len(), 5);
        assert_eq!(ratings.songs_by(rule(1, true)), ["a"]);
        assert!(ratings.songs_by(rule(6, true)).is_empty());
        assert!(Ratings::default().songs_by(Rule::default()).is_empty());

        ratings.rate("c", None);
        assert_eq!(ratings.songs_by(rule(9, false)), ["e"], "it follows");
        let rated: Vec<&str> = ratings.rated().collect();
        assert_eq!(rated, ["a", "b", "d", "e"]);
    }

    #[test]
    fn a_rule_is_named_by_its_stars() {
        let name = |half_stars, is_exact| {
            let stars = Rating::from_half_stars(half_stars);
            Rule { stars, is_exact }.name()
        };
        assert_eq!(Rule::default().name(), "4 stars and up");
        assert_eq!(name(9, false), "4.5 stars and up");
        assert_eq!(name(9, true), "4.5 stars");
        assert_eq!(name(10, false), "5 stars", "there are no more");
        assert_eq!(name(2, true), "1 star");
        assert_eq!(name(1, false), "0.5 stars and up");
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
