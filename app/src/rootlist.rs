//! The list Spotify keeps of the user's playlists. It has a mark where a folder
//! starts and one where it ends.

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::folders::first_staying;

pub const PLAYLIST: &str = "spotify:playlist:";
/// Its id and name follow.
const FOLDER_START: &str = "spotify:start-group:";
const FOLDER_END: &str = "spotify:end-group:";

#[derive(Clone, Debug, PartialEq)]
pub struct SpotifyFolder {
    pub id: String,
    pub name: String,
    pub playlists: Vec<String>,
}

/// Folders are told apart by their ids in Spotify.
#[derive(Clone, Debug, PartialEq)]
pub enum FolderChange {
    Create {
        id: String,
        name: String,
        playlists: Vec<String>,
    },
    Rename {
        id: String,
        name: String,
    },
    /// Its playlists stay.
    Remove {
        id: String,
    },
    /// Into a folder, in front of another playlist or last for `None`.
    Place {
        playlists: Vec<String>,
        id: String,
        before: Option<String>,
    },
    TakeOut {
        playlists: Vec<String>,
    },
    /// In front of another folder, or last for `None`.
    PlaceFolder {
        id: String,
        before: Option<String>,
    },
}

impl FolderChange {
    /// Gives what was moved, put in or taken away. That is nothing if the folder
    /// is no longer there.
    pub fn apply(&self, list: &mut Vec<String>) -> Vec<String> {
        let changed = match self {
            Self::Create {
                id,
                name,
                playlists,
            } => create(list, id, name, playlists),
            Self::Rename { id, name } => rename(list, id, name),
            Self::Remove { id } => remove(list, id),
            Self::Place {
                playlists,
                id,
                before,
            } => place(list, playlists, id, before.as_deref()),
            Self::TakeOut { playlists } => Some(take_out(list, playlists)),
            Self::PlaceFolder { id, before } => place_folder(list, id, before.as_deref()),
        };
        changed.unwrap_or_default()
    }
}

fn create(
    list: &mut Vec<String>,
    id: &str,
    name: &str,
    playlists: &[String],
) -> Option<Vec<String>> {
    if start_of(list, id).is_some() {
        return None;
    }
    let mut folder = vec![start_mark(id, name)];
    folder.extend(take(list, playlists));
    folder.push(end_mark(id));
    let last = after_last_folder(list);
    list.splice(last..last, folder.iter().cloned());
    Some(folder)
}

fn rename(list: &mut [String], id: &str, name: &str) -> Option<Vec<String>> {
    let start = start_of(list, id)?;
    let (_, own_name) = id_and_name(&list[start])?;
    let shown = folders_in(list).into_iter().find(|it| it.id == id)?.name;
    // The names of the folders around it are not its own.
    let around = shown.strip_suffix(own_name.as_str())?;
    let mark = start_mark(id, name.strip_prefix(around).unwrap_or(name));
    let old = std::mem::replace(&mut list[start], mark.clone());
    (old != mark).then(|| vec![old, mark])
}

fn remove(list: &mut Vec<String>, id: &str) -> Option<Vec<String>> {
    let (start, end) = span(list, id)?;
    let end = list.remove(end);
    let start = list.remove(start);
    Some(vec![start, end])
}

fn place(
    list: &mut Vec<String>,
    playlists: &[String],
    id: &str,
    before: Option<&str>,
) -> Option<Vec<String>> {
    span(list, id)?;
    let folder = folders_in(list).into_iter().find(|it| it.id == id)?;
    let moves = |uri: &String| playlists.contains(uri);
    let next = first_staying(folder.playlists.iter(), before, moves).cloned();
    let next = next.unwrap_or_else(|| end_mark(id));
    let moved = take(list, playlists);
    let at = list.iter().position(|uri| *uri == next)?;
    list.splice(at..at, moved.iter().cloned());
    Some(moved)
}

/// To right after the outermost folder around each.
fn take_out(list: &mut Vec<String>, playlists: &[String]) -> Vec<String> {
    let mut moved = Vec::new();
    for playlist in playlists.iter().rev() {
        let Some(from) = list.iter().position(|uri| uri == playlist) else {
            continue;
        };
        let outermost = folders_around(list, from).first().copied();
        let id = outermost.and_then(|start| id_and_name(&list[start]));
        let Some((_, end)) = id.and_then(|(id, _)| span(list, id)) else {
            continue;
        };
        let playlist = list.remove(from);
        list.insert(end, playlist.clone());
        moved.push(playlist);
    }
    moved
}

fn place_folder(list: &mut Vec<String>, id: &str, before: Option<&str>) -> Option<Vec<String>> {
    let (start, end) = span(list, id)?;
    let next = match before {
        Some(before) => {
            let next = start_of(list, before)?;
            if (start..=end).contains(&next) {
                return None;
            }
            let around = folders_around(list, next);
            let is_beside = around.last() == folders_around(list, start).last();
            // It must not end up in a folder that it was not in.
            let next = around.first().copied().filter(|_| !is_beside);
            Some(next.unwrap_or(start_of(list, before)?))
        }
        None => None,
    };
    let next = next.map(|next| list[next].clone());
    if next.as_ref() == list.get(start) {
        return None;
    }
    let moved: Vec<String> = list.drain(start..=end).collect();
    let at = next.and_then(|next| list.iter().position(|uri| *uri == next));
    let at = at.unwrap_or_else(|| after_last_folder(list));
    list.splice(at..at, moved.iter().cloned());
    Some(moved)
}

/// Those that are in the list, as others are no longer the user's.
fn take(list: &mut Vec<String>, playlists: &[String]) -> Vec<String> {
    let mut taken = playlists.to_vec();
    taken.retain(|playlist| list.contains(playlist));
    list.retain(|uri| !taken.contains(uri));
    taken
}

fn after_last_folder(list: &[String]) -> usize {
    let last = list.iter().rposition(|uri| uri.starts_with(FOLDER_END));
    last.map_or(0, |last| last + 1)
}

fn start_of(list: &[String], id: &str) -> Option<usize> {
    list.iter()
        .position(|uri| id_and_name(uri).is_some_and(|(found, _)| found == id))
}

/// Where its marks are.
fn span(list: &[String], id: &str) -> Option<(usize, usize)> {
    let start = start_of(list, id)?;
    let end = list.iter().position(|uri| *uri == end_mark(id))?;
    (start < end).then_some((start, end))
}

/// Where they start, from the outside in.
fn folders_around(list: &[String], index: usize) -> Vec<usize> {
    let mut around = Vec::new();
    for (start, uri) in list[..index].iter().enumerate() {
        if uri.starts_with(FOLDER_START) {
            around.push(start);
        } else if uri.starts_with(FOLDER_END) {
            around.pop();
        }
    }
    around
}

/// A folder in another one becomes a folder of its own, named after both.
pub fn folders_in(list: &[String]) -> Vec<SpotifyFolder> {
    let mut folders: Vec<SpotifyFolder> = Vec::new();
    let mut around = Vec::new();
    for uri in list {
        let innermost = around.last().copied();
        if let Some((id, name)) = id_and_name(uri) {
            around.push(folders.len());
            folders.push(SpotifyFolder {
                id: id.to_owned(),
                name: match innermost {
                    Some(outer) => format!("{} / {name}", folders[outer].name),
                    None => name,
                },
                playlists: Vec::new(),
            });
        } else if uri.starts_with(FOLDER_END) {
            around.pop();
        } else if let (Some(folder), true) = (innermost, uri.starts_with(PLAYLIST)) {
            folders[folder].playlists.push(uri.clone());
        }
    }
    folders
}

/// Of the mark where a folder starts.
fn id_and_name(uri: &str) -> Option<(&str, String)> {
    let folder = uri.strip_prefix(FOLDER_START)?;
    let (id, name) = folder.split_once(':').unwrap_or((folder, ""));
    // Written as in the address of a web page.
    let with_spaces = name.replace('+', " ");
    let name = percent_decode_str(&with_spaces).decode_utf8_lossy();
    Some((id, name.into_owned()))
}

fn start_mark(id: &str, name: &str) -> String {
    let name = utf8_percent_encode(name, NON_ALPHANUMERIC).to_string();
    format!("{FOLDER_START}{id}:{}", name.replace("%20", "+"))
}

fn end_mark(id: &str) -> String {
    format!("{FOLDER_END}{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(uris: &[&str]) -> Vec<String> {
        uris.iter().map(|uri| (*uri).to_owned()).collect()
    }

    fn folders(uris: &[&str]) -> Vec<(String, String, String)> {
        let folders = folders_in(&owned(uris)).into_iter();
        folders
            .map(|folder| {
                let ids = folder.playlists.iter().map(|uri| &uri[PLAYLIST.len()..]);
                (folder.id, folder.name, ids.collect())
            })
            .collect()
    }

    fn folder(id: &str, name: &str, playlists: &str) -> (String, String, String) {
        (id.into(), name.into(), playlists.into())
    }

    #[test]
    fn folders_hold_what_is_between_their_marks() {
        let found = folders(&[
            "spotify:playlist:a",
            "spotify:start-group:1:Rock+%26+Roll",
            "spotify:playlist:b",
            "spotify:start-group:2:80%27s",
            "spotify:playlist:c",
            "spotify:end-group:2",
            "spotify:playlist:d",
            "spotify:end-group:1",
            "spotify:playlist:e",
            "spotify:start-group:3:R%C3%B8d%3A+gr%C3%B8d",
            "spotify:playlist:f",
            "spotify:end-group:3",
        ]);
        let expected = [
            folder("1", "Rock & Roll", "bd"),
            folder("2", "Rock & Roll / 80's", "c"),
            folder("3", "Rød: grød", "f"),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn odd_marks_of_folders_do_no_harm() {
        let found = folders(&[
            "spotify:end-group:0",
            "",
            "spotify:start-group:",
            "spotify:playlist:a",
            "spotify:end-group:",
            "spotify:start-group:1:a:b%",
            "spotify:show:x",
            "spotify:start-group:2:%FF",
            "spotify:playlist:b",
        ]);
        let expected = [
            folder("", "", "a"),
            folder("1", "a:b%", ""),
            folder("2", "a:b% / \u{fffd}", "b"),
        ];
        assert_eq!(found, expected);
    }

    /// Playlists are letters, and folders are numbers in brackets.
    fn list(short: &str) -> Vec<String> {
        let mut open = Vec::new();
        let mut signs = short.chars();
        let mut list = Vec::new();
        while let Some(sign) = signs.next() {
            list.push(match sign {
                '(' => {
                    let id = signs.next().unwrap().to_string();
                    open.push(id.clone());
                    start_mark(&id, &format!("Folder {id}"))
                }
                ')' => end_mark(&open.pop().unwrap()),
                playlist => uri(playlist),
            });
        }
        list
    }

    fn uri(playlist: char) -> String {
        format!("{PLAYLIST}{playlist}")
    }

    fn uris(playlists: &str) -> Vec<String> {
        playlists.chars().map(uri).collect()
    }

    fn check(change: &FolderChange, before: &str, after: &str) {
        let mut changed = list(before);
        let moved = change.apply(&mut changed);
        assert_eq!(changed, list(after), "{change:?}");
        let staying = |list: Vec<String>| -> Vec<String> {
            list.into_iter().filter(|it| !moved.contains(it)).collect()
        };
        assert_eq!(staying(list(before)), staying(changed), "{change:?}");
    }

    fn place(playlists: &str, id: &str, before: Option<char>) -> FolderChange {
        FolderChange::Place {
            playlists: uris(playlists),
            id: id.into(),
            before: before.map(uri),
        }
    }

    #[test]
    fn playlists_are_placed_in_folders() {
        check(&place("a", "1", None), "a(1b)c", "(1ba)c");
        check(&place("ca", "1", Some('b')), "a(1b)c", "(1cab)");
        check(&place("b", "1", Some('b')), "(1abc)", "(1abc)");
        check(&place("b", "2", None), "(1ab)(2)", "(1a)(2b)");
        check(&place("a", "1", None), "a(1b(2c))", "(1b(2c)a)");
        check(&place("a", "1", Some('c')), "a(1b(2c))", "(1b(2c)a)");
        check(&place("xa", "1", None), "a(1b)", "(1ba)");
        check(&place("a", "9", None), "a(1b)", "a(1b)");
    }

    #[test]
    fn playlists_are_taken_out_of_every_folder() {
        let take_out = |playlists| FolderChange::TakeOut {
            playlists: uris(playlists),
        };
        check(&take_out("bc"), "a(1bcd)e", "a(1d)bce");
        check(&take_out("c"), "(1a(2c)b)d", "(1a(2)b)cd");
        check(&take_out("ax"), "a(1b)", "a(1b)");
    }

    #[test]
    fn folders_change_places_with_all_that_is_in_them() {
        let place = |id: &str, before: Option<&str>| FolderChange::PlaceFolder {
            id: id.into(),
            before: before.map(str::to_owned),
        };
        check(&place("2", Some("1")), "a(1b)c(2d)", "a(2d)(1b)c");
        check(&place("1", None), "(1a(3b))(2c)d", "(2c)(1a(3b))d");
        check(&place("1", None), "(1a)b", "(1a)b");
        check(&place("1", Some("1")), "a(1b)", "a(1b)");
        check(&place("1", Some("3")), "(1a(3b))c", "(1a(3b))c");
        check(&place("3", Some("2")), "(1(2a)(3b))", "(1(3b)(2a))");
        check(&place("3", Some("2")), "(1(2a))b(3)", "(3)(1(2a))b");
        check(&place("2", Some("1")), "(1(2a))", "(2a)(1)");
        check(&place("9", Some("1")), "(1a)", "(1a)");
        check(&place("1", Some("9")), "(1a)(2b)", "(1a)(2b)");
    }

    #[test]
    fn a_new_folder_comes_after_the_others() {
        let create = |playlists| FolderChange::Create {
            id: "9".into(),
            name: "Folder 9".into(),
            playlists: uris(playlists),
        };
        check(&create("cx"), "a(1bc)d", "a(1b)(9c)d");
        check(&create(""), "ab", "(9)ab");
        check(&create("a"), "a(9b)", "a(9b)");
    }

    #[test]
    fn a_folder_goes_without_its_playlists() {
        let remove = |id: &str| FolderChange::Remove { id: id.into() };
        check(&remove("1"), "a(1b(2c))d", "ab(2c)d");
        check(&remove("9"), "(1a)", "(1a)");
    }

    #[test]
    fn a_folder_is_renamed_in_its_place() {
        let name_after = |id: &str, name: &str| {
            let mut changed = list("a(1b(2c))d");
            let change = FolderChange::Rename {
                id: id.into(),
                name: name.into(),
            };
            let moved = change.apply(&mut changed).len();
            let folders = folders_in(&changed);
            assert_eq!(changed.len(), list("a(1b(2c))d").len());
            let named = folders.into_iter().find(|folder| folder.id == id);
            (named.map(|folder| folder.name), moved)
        };
        for name in ["Rock & Roll", "Rød: 50% + 🎧", "a:b/c", "-_.*"] {
            assert_eq!(name_after("1", name), (Some(name.into()), 2));
        }
        assert_eq!(name_after("1", "Folder 1"), (Some("Folder 1".into()), 0));
        let inner = |name: &str| Some(format!("Folder 1 / {name}"));
        assert_eq!(name_after("2", "Folder 1 / New"), (inner("New"), 2));
        assert_eq!(name_after("2", "New"), (inner("New"), 2));
        assert_eq!(name_after("9", "New"), (None, 0));
    }

    #[test]
    fn a_folder_that_never_ends_is_left_alone() {
        let broken = owned(&["spotify:start-group:1:a", "spotify:playlist:b"]);
        for change in [
            place("b", "1", None),
            FolderChange::TakeOut {
                playlists: uris("b"),
            },
            FolderChange::Remove { id: "1".into() },
            FolderChange::PlaceFolder {
                id: "1".into(),
                before: None,
            },
        ] {
            let mut list = broken.clone();
            assert!(change.apply(&mut list).is_empty());
            assert_eq!(list, broken);
        }
    }
}
