//! Which albums and playlists are picked, as in a file manager.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Only,
    Toggle,
    /// Everything from the last one picked to this one.
    Range,
}

#[derive(Default)]
pub struct Selection {
    uris: Vec<String>,
    last: Option<String>,
}

impl Selection {
    pub fn contains(&self, uri: &str) -> bool {
        self.uris.iter().any(|picked| picked == uri)
    }

    pub fn len(&self) -> usize {
        self.uris.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// `shown` is what is on screen, in order.
    pub fn pick(&mut self, uri: &str, pick: Pick, shown: &[String]) {
        if pick == Pick::Range
            && let Some(range) = self.range_to(uri, shown)
        {
            self.uris = range;
            return;
        }
        if pick == Pick::Toggle && self.contains(uri) {
            self.uris.retain(|picked| picked != uri);
        } else {
            if pick == Pick::Only {
                self.uris.clear();
            }
            self.uris.push(uri.to_owned());
        }
        self.last = Some(uri.to_owned());
    }

    fn range_to(&self, uri: &str, shown: &[String]) -> Option<Vec<String>> {
        let last = self.last.as_ref()?;
        let from = shown.iter().position(|shown| shown == last)?;
        let to = shown.iter().position(|shown| shown == uri)?;
        Some(shown[from.min(to)..=from.max(to)].to_vec())
    }

    /// What a drag or menu on `uri` is about: everything picked, or only
    /// `uri` when it is not among them.
    pub fn around(&self, uri: &str) -> Vec<String> {
        if self.contains(uri) {
            self.uris.clone()
        } else {
            vec![uri.to_owned()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown() -> Vec<String> {
        ["a", "b", "c", "d"].map(String::from).to_vec()
    }

    #[test]
    fn a_range_runs_both_ways_from_the_last_pick() {
        let mut selection = Selection::default();
        selection.pick("c", Pick::Only, &shown());
        selection.pick("a", Pick::Range, &shown());
        assert_eq!(selection.uris, ["a", "b", "c"]);
        selection.pick("d", Pick::Range, &shown());
        assert_eq!(selection.uris, ["c", "d"]);
    }

    #[test]
    fn a_range_with_nothing_to_start_from_picks_one() {
        let mut selection = Selection::default();
        selection.pick("b", Pick::Range, &shown());
        assert_eq!(selection.uris, ["b"]);

        selection.pick("elsewhere", Pick::Only, &shown());
        selection.pick("d", Pick::Range, &shown());
        assert_eq!(selection.uris, ["elsewhere", "d"]);
    }

    #[test]
    fn toggling_adds_and_removes() {
        let mut selection = Selection::default();
        for uri in ["a", "c", "a"] {
            selection.pick(uri, Pick::Toggle, &shown());
        }
        assert_eq!(selection.uris, ["c"]);
    }

    #[test]
    fn dragging_something_unpicked_leaves_the_rest_behind() {
        let mut selection = Selection::default();
        selection.pick("a", Pick::Only, &shown());
        selection.pick("b", Pick::Toggle, &shown());
        assert_eq!(selection.around("b"), ["a", "b"]);
        assert_eq!(selection.around("d"), ["d"]);
    }
}
