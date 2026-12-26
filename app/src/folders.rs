//! The user's folders of playlists, the same as in Spotify's own apps.

use serde::{Deserialize, Serialize};

use crate::rootlist::{FolderChange, SpotifyFolder};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Folders {
    created: u64,
    folders: Vec<Folder>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    /// Never reused, as the folder's songs are saved under it.
    pub uri: String,
    /// In Spotify. None if it is from before folders were synced.
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    /// Playlists. Each is in one folder at most.
    pub items: Vec<String>,
    /// Shows its items in the sidebar.
    #[serde(default)]
    pub open: bool,
}

impl Folders {
    pub fn iter(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter()
    }

    pub fn get(&self, uri: &str) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.uri == uri)
    }

    fn get_mut(&mut self, uri: &str) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|folder| folder.uri == uri)
    }

    pub fn holding(&self, item: &str) -> Option<&Folder> {
        self.folders
            .iter()
            .find(|folder| folder.items.iter().any(|held| held == item))
    }

    pub fn create(&mut self) -> String {
        let uri = self.new_uri();
        self.folders.push(Folder {
            uri: uri.clone(),
            id: Some(new_id()),
            name: "New folder".into(),
            items: Vec::new(),
            open: false,
        });
        uri
    }

    fn new_uri(&mut self) -> String {
        self.created += 1;
        format!("folder-{}", self.created)
    }

    /// Takes over the folders of Spotify. Gives what is to change there: folders
    /// from before they were synced go there as the user arranged them here.
    pub fn follow(&mut self, found: Vec<SpotifyFolder>) -> Vec<FolderChange> {
        let mut known = std::mem::take(&mut self.folders);
        let mut changes = Vec::new();
        for found in found {
            let folder = match counterpart(&mut known, &found) {
                Some(folder) if folder.id.is_some() => Folder {
                    id: Some(found.id),
                    name: found.name,
                    items: found.playlists,
                    ..folder
                },
                Some(folder) => {
                    changes.extend(differences(&folder, &found));
                    let mut items = found.playlists;
                    let only_here = folder.items.iter().filter(|item| !items.contains(item));
                    let only_here: Vec<String> = only_here.cloned().collect();
                    items.extend(only_here);
                    Folder {
                        id: Some(found.id),
                        items,
                        ..folder
                    }
                }
                None => Folder {
                    uri: self.new_uri(),
                    id: Some(found.id),
                    name: found.name,
                    items: found.playlists,
                    open: false,
                },
            };
            self.folders.push(folder);
        }
        // Those with an id were removed in Spotify.
        for mut folder in known.into_iter().filter(|folder| folder.id.is_none()) {
            let id = new_id();
            changes.push(FolderChange::Create {
                id: id.clone(),
                name: folder.name.clone(),
                playlists: folder.items.clone(),
            });
            folder.id = Some(id);
            self.folders.push(folder);
        }
        for change in &changes {
            if let FolderChange::Create { id, playlists, .. }
            | FolderChange::Place { id, playlists, .. } = change
            {
                self.keep_only_in(id, playlists);
            }
        }
        changes
    }

    fn keep_only_in(&mut self, id: &str, playlists: &[String]) {
        for folder in &mut self.folders {
            if folder.id.as_deref() != Some(id) {
                folder.items.retain(|item| !playlists.contains(item));
            }
        }
    }

    /// A blank name leaves the old one.
    pub fn rename(&mut self, uri: &str, name: &str) {
        let name = name.trim();
        if let (Some(folder), false) = (self.get_mut(uri), name.is_empty()) {
            name.clone_into(&mut folder.name);
        }
    }

    /// Moves `items` into a folder, in front of `before` or last for `None`.
    pub fn place(&mut self, items: &[String], uri: &str, before: Option<&str>) {
        let Some(folder) = self.get(uri) else {
            return;
        };
        let next = first_staying(folder.items.iter(), before, |item| items.contains(item));
        let next = next.cloned();
        for folder in &mut self.folders {
            folder.items.retain(|held| !items.contains(held));
        }
        if let Some(folder) = self.get_mut(uri) {
            let held = &mut folder.items;
            let at = held.iter().position(|item| Some(item) == next.as_ref());
            let at = at.unwrap_or(held.len());
            held.splice(at..at, items.iter().cloned());
        }
    }

    /// Moves a folder in front of `before`, or last for `None`.
    pub fn place_folder(&mut self, uri: &str, before: Option<&str>) {
        let Some(from) = self.folders.iter().position(|folder| folder.uri == uri) else {
            return;
        };
        let uris = self.folders.iter().map(|folder| &folder.uri);
        let next = first_staying(uris, before, |other| other == uri).cloned();
        let moved = self.folders.remove(from);
        let at = self
            .folders
            .iter()
            .position(|folder| Some(&folder.uri) == next.as_ref());
        self.folders.insert(at.unwrap_or(self.folders.len()), moved);
    }

    pub fn open_or_close(&mut self, uri: &str) {
        if let Some(folder) = self.get_mut(uri) {
            folder.open = !folder.open;
        }
    }

    /// Its playlists go back to the main list.
    pub fn remove(&mut self, uri: &str) {
        self.folders.retain(|folder| folder.uri != uri);
    }

    /// Moves `item` from wherever it is, or out of every folder for `None`.
    pub fn put(&mut self, item: &str, uri: Option<&str>) {
        if self.holding(item).map(|folder| folder.uri.as_str()) == uri {
            return;
        }
        for folder in &mut self.folders {
            folder.items.retain(|held| held != item);
        }
        if let Some(folder) = uri.and_then(|uri| self.get_mut(uri)) {
            folder.items.push(item.to_owned());
        }
    }
}

/// As Spotify's own apps make them.
fn new_id() -> String {
    format!("{:016x}", fastrand::u64(..))
}

/// The same folder, taken out of `known`. One from before they were synced goes by
/// its name, or by what is in it.
fn counterpart(known: &mut Vec<Folder>, found: &SpotifyFolder) -> Option<Folder> {
    let has_id = |folder: &Folder| folder.id.as_deref() == Some(found.id.as_str());
    let has_name = |folder: &Folder| folder.id.is_none() && folder.name == found.name;
    let holds_the_same = |folder: &Folder| {
        folder.id.is_none()
            && !folder.items.is_empty()
            && folder.items.len() == found.playlists.len()
            && folder.items.iter().all(|it| found.playlists.contains(it))
    };
    let index = known
        .iter()
        .position(has_id)
        .or_else(|| known.iter().position(has_name))
        .or_else(|| known.iter().position(holds_the_same))?;
    Some(known.remove(index))
}

/// What the user changed here since the folder came from Spotify.
fn differences(folder: &Folder, found: &SpotifyFolder) -> Vec<FolderChange> {
    let id = &found.id;
    let mut changes = Vec::new();
    if folder.name != found.name {
        changes.push(FolderChange::Rename {
            id: id.clone(),
            name: folder.name.clone(),
        });
    }
    let mut playlists = folder.items.clone();
    playlists.retain(|playlist| !found.playlists.contains(playlist));
    if !playlists.is_empty() {
        changes.push(FolderChange::Place {
            playlists,
            id: id.clone(),
            before: None,
        });
    }
    changes
}

/// `before`, or what follows it when that is itself on the move.
pub fn first_staying<'a>(
    order: impl Iterator<Item = &'a String>,
    before: Option<&str>,
    moves: impl Fn(&String) -> bool,
) -> Option<&'a String> {
    let before = before?;
    order
        .skip_while(|uri| *uri != before)
        .find(|uri| !moves(uri))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_is_in_one_folder_at_a_time() {
        let mut folders = Folders::default();
        let (rock, jazz) = (folders.create(), folders.create());
        folders.put("playlist", Some(&rock));
        folders.put("playlist", Some(&jazz));
        assert!(folders.get(&rock).unwrap().items.is_empty());
        assert_eq!(folders.holding("playlist").unwrap().uri, jazz);

        folders.put("playlist", None);
        assert!(folders.holding("playlist").is_none());
    }

    fn from_spotify(id: &str, playlists: &[&str]) -> SpotifyFolder {
        SpotifyFolder {
            id: id.into(),
            name: id.to_uppercase(),
            playlists: playlists.iter().map(|uri| (*uri).to_owned()).collect(),
        }
    }

    fn listed(folders: &Folders) -> Vec<(&str, String)> {
        let folders = folders.iter();
        folders
            .map(|folder| (folder.name.as_str(), folder.items.concat()))
            .collect()
    }

    #[test]
    fn folders_follow_those_of_spotify() {
        let mut folders = Folders::default();
        let found = vec![from_spotify("rock", &["a", "b"]), from_spotify("jazz", &[])];
        assert!(folders.follow(found).is_empty());
        assert_eq!(
            listed(&folders),
            [("ROCK", "ab".into()), ("JAZZ", String::new())]
        );
        let rock = folders.holding("a").unwrap().uri.clone();
        folders.open_or_close(&rock);

        let renamed = SpotifyFolder {
            name: "Loud".into(),
            ..from_spotify("rock", &["b", "c"])
        };
        let found = vec![from_spotify("new", &["a"]), renamed];
        assert!(folders.follow(found).is_empty());
        assert_eq!(
            listed(&folders),
            [("NEW", "a".into()), ("Loud", "bc".into())]
        );
        let loud = folders.holding("b").unwrap();
        assert!(loud.uri == rock && loud.open, "it is the same one");
        assert_ne!(folders.holding("a").unwrap().uri, rock);
    }

    fn from_before(folders: &[(&str, &[&str])]) -> Folders {
        let mut before = Folders::default();
        for (name, items) in folders {
            let uri = before.create();
            before.rename(&uri, name);
            for item in *items {
                before.put(item, Some(&uri));
            }
            before.get_mut(&uri).unwrap().id = None;
        }
        before
    }

    #[test]
    fn folders_from_before_go_to_spotify_once() {
        let mut folders = from_before(&[("Mood", &["a", "x"]), ("ROCK", &["b", "d"])]);
        let found = vec![from_spotify("rock", &["a", "b", "c"])];
        let changes = folders.follow(found);
        let expected = [("ROCK", "bcd".into()), ("Mood", "ax".into())];
        assert_eq!(listed(&folders), expected);
        let mood = folders.holding("a").unwrap().id.clone().unwrap();
        assert_eq!(mood.len(), 16);
        let owned = |uris: &[&str]| uris.iter().map(|uri| (*uri).to_owned()).collect();
        assert_eq!(
            changes,
            [
                FolderChange::Place {
                    playlists: owned(&["d"]),
                    id: "rock".into(),
                    before: None,
                },
                FolderChange::Create {
                    id: mood.clone(),
                    name: "Mood".into(),
                    playlists: owned(&["a", "x"]),
                },
            ]
        );
        let now = vec![
            from_spotify("rock", &["b", "c", "d"]),
            from_spotify(&mood, &["a", "x"]),
        ];
        assert!(folders.follow(now).is_empty());
    }

    #[test]
    fn a_folder_that_was_renamed_before_is_renamed_in_spotify() {
        let mut folders = from_before(&[("Loud", &["b", "a"])]);
        let changes = folders.follow(vec![from_spotify("rock", &["a", "b"])]);
        assert_eq!(
            changes,
            [FolderChange::Rename {
                id: "rock".into(),
                name: "Loud".into(),
            }]
        );
        assert_eq!(listed(&folders), [("Loud", "ab".into())]);
    }

    #[test]
    fn folders_from_before_they_were_synced_are_still_read() {
        let saved = r#"{"created":1,"folders":[{"uri":"folder-1","name":"Mood","items":["a"]}],"imported":["1"]}"#;
        let folders: Folders = serde_json::from_str(saved).unwrap();
        assert_eq!(listed(&folders), [("Mood", "a".into())]);
    }

    #[test]
    fn dropping_a_playlist_where_it_already_is_keeps_the_order() {
        let mut folders = Folders::default();
        let rock = folders.create();
        folders.put("first", Some(&rock));
        folders.put("second", Some(&rock));
        folders.put("first", Some(&rock));
        assert_eq!(folders.get(&rock).unwrap().items, ["first", "second"]);
    }

    #[test]
    fn items_are_placed_in_front_of_another_or_last() {
        let owned =
            |uris: &[&str]| -> Vec<String> { uris.iter().map(|uri| (*uri).to_owned()).collect() };
        let mut folders = Folders::default();
        let (rock, jazz) = (folders.create(), folders.create());
        folders.place(&owned(&["a", "b", "c", "d"]), &rock, None);
        let items = |folders: &Folders, uri: &str| folders.get(uri).unwrap().items.concat();

        folders.place(&owned(&["d"]), &rock, Some("b"));
        assert_eq!(items(&folders, &rock), "adbc");
        folders.place(&owned(&["a"]), &rock, None);
        assert_eq!(items(&folders, &rock), "dbca");
        folders.place(&owned(&["b"]), &rock, Some("b"));
        assert_eq!(items(&folders, &rock), "dbca", "it is where it was");
        folders.place(&owned(&["d", "b"]), &rock, Some("b"));
        assert_eq!(items(&folders, &rock), "dbca");
        folders.place(&owned(&["d", "a"]), &rock, Some("c"));
        assert_eq!(items(&folders, &rock), "bdac");

        folders.place(&owned(&["x"]), &jazz, None);
        folders.place(&owned(&["c", "b"]), &jazz, Some("x"));
        assert_eq!(items(&folders, &rock), "da");
        assert_eq!(items(&folders, &jazz), "cbx");
        folders.place(&owned(&["x"]), "folder-9", None);
        assert_eq!(items(&folders, &jazz), "cbx", "never lost");
    }

    #[test]
    fn folders_change_places() {
        let mut folders = Folders::default();
        let (one, two, three) = (folders.create(), folders.create(), folders.create());
        let order = |folders: &Folders| -> Vec<String> {
            folders.iter().map(|folder| folder.uri.clone()).collect()
        };
        folders.place_folder(&three, Some(&one));
        assert_eq!(order(&folders), [&*three, &*one, &*two]);
        folders.place_folder(&three, None);
        assert_eq!(order(&folders), [&*one, &*two, &*three]);
        for before in [&two, &three] {
            folders.place_folder(&two, Some(before));
            assert_eq!(order(&folders), [&*one, &*two, &*three]);
        }
        folders.place_folder("folder-9", Some(&one));
        assert_eq!(order(&folders).len(), 3);
    }

    #[test]
    fn a_removed_folder_releases_its_playlists_and_its_uri_is_not_reused() {
        let mut folders = Folders::default();
        let first = folders.create();
        folders.put("playlist", Some(&first));
        folders.remove(&first);
        assert!(folders.holding("playlist").is_none());
        assert_ne!(folders.create(), first);
    }

    #[test]
    fn names_are_trimmed_and_never_blank() {
        let mut folders = Folders::default();
        let uri = folders.create();
        folders.rename(&uri, "  Blå 🎧/..\\ ");
        folders.rename(&uri, " \t ");
        folders.rename(&uri, "");
        assert_eq!(folders.get(&uri).unwrap().name, "Blå 🎧/..\\");
    }

    #[test]
    fn a_folder_that_is_gone_changes_nothing() {
        let mut folders = Folders::default();
        folders.rename("folder-9", "x");
        folders.put("playlist", Some("folder-9"));
        assert_eq!(folders, Folders::default());
    }
}
