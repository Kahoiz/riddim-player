//! What is new in this Riddim, told once after an update.

use crate::store::Store;

/// The version whose notes were last shown, or that Riddim was first opened as.
const SEEN: &str = "seen-version";

/// What to ask for when Riddim opens.
#[derive(Debug, PartialEq)]
pub enum AtStart {
    Nothing,
    /// The notes of every version after this one, or only those of the one that
    /// runs when it is not known which one ran before.
    NotesAfter(Option<String>),
}

/// A line of the notes of a release, which are written in Markdown.
#[derive(Debug, PartialEq)]
pub enum Line<'a> {
    /// Such as **New**.
    Heading(&'a str),
    Point(&'a str),
    Text(&'a str),
}

/// `was_used` tells a Riddim that was used before from one that is opened for
/// the first time, which has nothing new to tell.
pub fn at_start(store: &Store, current: &str, was_used: bool) -> AtStart {
    let seen: Option<String> = store.read(SEEN);
    let at_start = match seen {
        Some(seen) if seen == current => return AtStart::Nothing,
        Some(seen) => AtStart::NotesAfter(Some(seen)),
        None if was_used => AtStart::NotesAfter(None),
        None => AtStart::Nothing,
    };
    if at_start == AtStart::Nothing {
        remember(store, current);
    }
    at_start
}

/// The notes of `current` and of those before it need not be shown again.
pub fn remember(store: &Store, current: &str) {
    if let Err(error) = store.write(SEEN, &current) {
        log::warn!("the version that was seen: {error:#}");
    }
}

pub fn lines(notes: &str) -> impl Iterator<Item = Line<'_>> {
    notes.lines().filter_map(|line| {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let heading = line
            .strip_prefix("**")
            .and_then(|rest| rest.strip_suffix("**"));
        let point = ["- ", "* "].iter().find_map(|mark| line.strip_prefix(mark));
        Some(match (heading, point) {
            (Some(heading), _) if !heading.contains("**") => Line::Heading(heading.trim()),
            (_, Some(point)) => Line::Point(point.trim()),
            _ => Line::Text(line),
        })
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn store(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("riddim-new-{name}-{}", std::process::id()));
        Store::open(root).unwrap()
    }

    #[test]
    fn a_riddim_that_is_opened_for_the_first_time_has_nothing_new() {
        let store = store("first");
        assert_eq!(at_start(&store, "1.5.0", false), AtStart::Nothing);
        assert_eq!(at_start(&store, "1.5.0", true), AtStart::Nothing, "kept");
        let after = AtStart::NotesAfter(Some("1.5.0".into()));
        assert_eq!(at_start(&store, "1.5.1", true), after);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn the_notes_are_asked_for_until_they_have_been_shown() {
        let store = store("until-shown");
        let only_this = AtStart::NotesAfter(None);
        assert_eq!(at_start(&store, "1.5.0", true), only_this, "from before");
        assert_eq!(at_start(&store, "1.5.0", true), only_this, "not shown yet");
        remember(&store, "1.5.0");
        assert_eq!(at_start(&store, "1.5.0", true), AtStart::Nothing);

        let after = AtStart::NotesAfter(Some("1.5.0".into()));
        assert_eq!(at_start(&store, "1.6.2", true), after);
        assert_eq!(at_start(&store, "1.6.2", true), after);
        remember(&store, "1.6.2");
        assert_eq!(at_start(&store, "1.6.2", true), AtStart::Nothing);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_damaged_note_of_the_version_is_taken_for_none() {
        let store = store("damaged");
        fs::write(store.root().join("lists/seen-version.json"), "{1.5").unwrap();
        assert_eq!(at_start(&store, "1.5.0", false), AtStart::Nothing);
        assert_eq!(at_start(&store, "1.5.0", true), AtStart::Nothing);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn notes_are_read_as_headings_points_and_text() {
        let notes = "\r\n**New**\r\n- Added a thing. The **setting** is under Sound\r\n\r\n\
                     **Fixed**\n* Fixed an issue where it broke  \n  Thanks for reading\n\
                     **Bold** at the start is not a **heading**\n-no space\n****\n- \n";
        let read: Vec<Line> = lines(notes).collect();
        assert_eq!(
            read,
            [
                Line::Heading("New"),
                Line::Point("Added a thing. The **setting** is under Sound"),
                Line::Heading("Fixed"),
                Line::Point("Fixed an issue where it broke"),
                Line::Text("Thanks for reading"),
                Line::Text("**Bold** at the start is not a **heading**"),
                Line::Text("-no space"),
                Line::Heading(""),
                Line::Text("-"),
            ]
        );
        assert_eq!(lines("").count(), 0);
        assert_eq!(lines(" \n\t\n").count(), 0);
    }
}
