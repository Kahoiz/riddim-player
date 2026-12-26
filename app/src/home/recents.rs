//! What was played last, of each kind.

use super::{Item, Kind};

const MOST: usize = 40;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recents {
    lists: [Vec<Item>; Self::KINDS.len()],
}

impl Recents {
    pub const KINDS: [Kind; 5] = [
        Kind::Songs,
        Kind::Albums,
        Kind::Artists,
        Kind::Playlists,
        Kind::Podcasts,
    ];

    pub fn read(saved: impl Fn(&str) -> Option<Vec<Item>>) -> Self {
        Self {
            lists: Self::KINDS.map(|kind| saved(&Self::file(kind)).unwrap_or_default()),
        }
    }

    pub fn file(kind: Kind) -> String {
        format!("recent-{}", kind.name().to_lowercase())
    }

    pub fn of(&self, kind: Kind) -> &[Item] {
        Self::index(kind).map_or(&[], |index| &self.lists[index])
    }

    pub fn of_mut(&mut self, kind: Kind) -> &mut [Item] {
        Self::index(kind).map_or(&mut [], |index| &mut self.lists[index])
    }

    /// The last one played comes first. Tells whether that changed anything.
    pub fn remember(&mut self, played: Item) -> bool {
        let Some(index) = Self::index(played.kind()) else {
            return false;
        };
        let list = &mut self.lists[index];
        if list.first() == Some(&played) {
            return false;
        }
        list.retain(|item| item.uri() != played.uri());
        list.insert(0, played);
        list.truncate(MOST);
        true
    }

    fn index(kind: Kind) -> Option<usize> {
        Self::KINDS.iter().position(|other| *other == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Album, Track};

    fn album(name: &str) -> Item {
        Item::from(&Album {
            uri: format!("spotify:album:{name}"),
            name: name.into(),
            ..Album::default()
        })
    }

    fn albums(recents: &Recents) -> String {
        recents.of(Kind::Albums).iter().map(Item::name).collect()
    }

    #[test]
    fn what_is_played_again_comes_first_and_the_oldest_is_forgotten() {
        let mut recents = Recents::default();
        assert!(recents.remember(album("a")));
        assert!(recents.remember(album("b")));
        assert!(!recents.remember(album("b")));
        assert!(recents.remember(album("a")));
        assert_eq!(albums(&recents), "ab");
        for number in 0..MOST {
            recents.remember(album(&number.to_string()));
        }
        assert_eq!(recents.of(Kind::Albums).len(), MOST);
        assert!(!albums(&recents).contains('a'));
    }

    #[test]
    fn one_kind_does_not_push_out_another() {
        let mut recents = Recents::default();
        recents.remember(album("a"));
        for number in 0..2 * MOST {
            recents.remember(Item::Song(Track {
                uri: number.to_string(),
                ..Track::default()
            }));
        }
        assert_eq!(albums(&recents), "a");
        assert_eq!(recents.of(Kind::Songs).len(), MOST);
        assert!(recents.of(Kind::Recents).is_empty());
    }
}
