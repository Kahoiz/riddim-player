//! The songs the user rated, for modules that fill themselves by a rule. The
//! ratings only know which songs they are, so what there is to show of each is
//! kept here.

use std::collections::HashMap;

use super::Item;
use crate::{
    model::Track,
    ratings::{Ratings, Rule},
};

/// Where what is known of the rated songs is saved.
pub const RATED: &str = "rated-songs";
/// Where what the followed artists released last is saved.
pub const NEW_RELEASES: &str = "new-releases";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rated {
    songs: HashMap<String, Track>,
    lists: HashMap<Rule, Vec<Item>>,
}

impl Rated {
    pub fn new(saved: Vec<Track>) -> Self {
        let mut rated = Self::default();
        rated.learn(saved);
        rated
    }

    /// The rated songs nothing is known of yet.
    pub fn unknown(&self, ratings: &Ratings) -> Vec<String> {
        let unknown = ratings
            .rated()
            .filter(|song| !self.songs.contains_key(*song));
        unknown.map(str::to_owned).collect()
    }

    pub fn learn(&mut self, songs: impl IntoIterator<Item = Track>) {
        for song in songs {
            self.songs.insert(song.uri.clone(), song);
        }
    }

    /// To save. Only of songs that still have a rating.
    pub fn known(&self, ratings: &Ratings) -> Vec<&Track> {
        let known = ratings.rated().filter_map(|song| self.songs.get(song));
        known.collect()
    }

    /// Called when the ratings, the rules or what is known has changed.
    pub fn arrange(&mut self, ratings: &Ratings, rules: impl Iterator<Item = Rule>) {
        self.lists.clear();
        for rule in rules {
            let songs = ratings.songs_by(rule);
            let known = songs.into_iter().filter_map(|song| self.songs.get(song));
            let items = known.cloned().map(Item::Song).collect();
            self.lists.insert(rule, items);
        }
    }

    /// The songs that `rule` takes, the best first, as they were last arranged.
    pub fn of(&self, rule: Rule) -> &[Item] {
        self.lists.get(&rule).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ratings::Rating;

    fn song(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            title: uri.to_uppercase(),
            ..Track::default()
        }
    }

    fn rated(songs: &[(&str, u8)]) -> Ratings {
        let mut ratings = Ratings::default();
        for (song, half_stars) in songs {
            ratings.rate(song, Some(Rating::from_half_stars(*half_stars)));
        }
        ratings
    }

    fn names(items: &[Item]) -> Vec<&str> {
        items.iter().map(Item::name).collect()
    }

    #[test]
    fn a_list_holds_the_songs_of_its_rule_that_are_known() {
        let ratings = rated(&[("a", 10), ("b", 8), ("c", 5), ("d", 9)]);
        let mut rated = Rated::new(vec![song("a"), song("b"), song("c")]);
        assert_eq!(rated.unknown(&ratings), ["d"]);
        let four = Rule::default();
        let exactly_five = Rule {
            stars: Rating::from_half_stars(10),
            is_exact: true,
        };
        assert!(rated.of(four).is_empty(), "not arranged yet");

        rated.arrange(&ratings, [four, exactly_five, four].into_iter());
        assert_eq!(names(rated.of(four)), ["A", "B"]);
        assert_eq!(names(rated.of(exactly_five)), ["A"]);

        rated.learn([song("d"), song("unrated")]);
        assert!(rated.unknown(&ratings).is_empty());
        rated.arrange(&ratings, [four].into_iter());
        assert_eq!(names(rated.of(four)), ["A", "D", "B"]);
        assert!(rated.of(exactly_five).is_empty(), "no module has it now");
    }

    #[test]
    fn only_songs_that_are_still_rated_are_saved() {
        let mut ratings = rated(&[("a", 10), ("b", 8)]);
        let rated = Rated::new(vec![song("b"), song("a"), song("gone")]);
        let saved = |ratings: &Ratings| -> Vec<String> {
            let known = rated.known(ratings);
            known.into_iter().map(|song| song.uri.clone()).collect()
        };
        assert_eq!(saved(&ratings), ["a", "b"]);
        ratings.rate("a", None);
        assert_eq!(saved(&ratings), ["b"]);
        assert!(saved(&Ratings::default()).is_empty());
    }

    #[test]
    fn what_is_learned_later_replaces_what_was_known() {
        let ratings = rated(&[("a", 10)]);
        let mut rated = Rated::new(vec![song("a")]);
        let renamed = Track {
            title: "Renamed".into(),
            ..song("a")
        };
        rated.learn([renamed]);
        rated.arrange(&ratings, [Rule::default()].into_iter());
        assert_eq!(names(rated.of(Rule::default())), ["Renamed"]);
    }
}
