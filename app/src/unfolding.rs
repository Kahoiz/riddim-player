//! Folders that show their playlists while a song is dragged over them.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

/// Long enough to pass over a folder without opening it.
const HOLD: Duration = Duration::from_millis(300);
/// How long folders stay open after a drop, to show what came of it.
const LINGER: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Unfolding {
    held_over: Option<(String, Instant)>,
    /// They stay open while the drag lasts: closing one would move the others
    /// away from the pointer.
    open: BTreeSet<String>,
    until: Option<Instant>,
}

impl Unfolding {
    pub fn is_open(&self, folder: &str) -> bool {
        self.open.contains(folder)
    }

    pub fn is_any_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// Every frame, with the folder a song is held over.
    pub fn update(&mut self, is_dragging: bool, folder: Option<&str>, now: Instant) {
        if !is_dragging {
            self.held_over = None;
            if self.until.is_none_or(|until| now >= until) {
                self.open.clear();
            }
            return;
        }
        self.linger(now);
        let Some(folder) = folder else {
            self.held_over = None;
            return;
        };
        match &self.held_over {
            Some((held, since)) if held == folder => {
                if now.duration_since(*since) >= HOLD {
                    self.open.insert(folder.to_owned());
                }
            }
            _ => self.held_over = Some((folder.to_owned(), now)),
        }
    }

    pub fn linger(&mut self, now: Instant) {
        self.until = Some(now + LINGER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_opens_when_held_over_and_closes_a_while_after_the_drop() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut unfolding = Unfolding::default();
        unfolding.update(true, Some("passed"), at(0));
        unfolding.update(true, Some("rock"), at(200));
        unfolding.update(true, Some("rock"), at(400));
        assert!(!unfolding.is_any_open());
        unfolding.update(true, Some("rock"), at(500));
        assert!(unfolding.is_open("rock") && !unfolding.is_open("passed"));

        unfolding.update(true, None, at(5_000));
        assert!(unfolding.is_open("rock"), "the pointer is on its playlists");
        unfolding.update(false, None, at(6_000));
        assert!(unfolding.is_open("rock"));
        unfolding.update(false, None, at(6_600));
        assert!(!unfolding.is_any_open());
    }
}
