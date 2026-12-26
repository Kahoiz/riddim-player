//! The user's own folders of playlists. They are kept on this computer.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Folders {
    created: u64,
    folders: Vec<Folder>,
    /// The ids of the folders from Spotify that have been here.
    #[serde(default)]
    imported: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    /// Never reused, as the folder's songs are saved under it.
    pub uri: String,
    pub name: String,
    /// Playlists. Each is in one folder at most.
    pub items: Vec<String>,
    /// Shows its items in the sidebar.
    #[serde(default)]
    pub open: bool,
}

/// A folder of Spotify's own apps.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotifyFolder {
    pub id: String,
    pub name: String,
    pub playlists: Vec<String>,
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
        self.created += 1;
        let uri = format!("folder-{}", self.created);
        self.folders.push(Folder {
            uri: uri.clone(),
            name: "New folder".into(),
            items: Vec::new(),
            open: false,
        });
        uri
    }

    /// Each comes only once, as it is the user's to change from then on. Playlists
    /// that are in a folder already stay there. True if any was new.
    pub fn import(&mut self, found: Vec<SpotifyFolder>) -> bool {
        let known = self.imported.len();
        for folder in found {
            if folder.playlists.is_empty() || self.imported.contains(&folder.id) {
                continue;
            }
            self.imported.push(folder.id);
            let mut loose = folder.playlists;
            loose.retain(|playlist| self.holding(playlist).is_none());
            if loose.is_empty() {
                continue;
            }
            let uri = self.create();
            self.rename(&uri, &folder.name);
            self.place(&loose, &uri, None);
        }
        self.imported.len() > known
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

/// `before`, or what follows it when that is itself on the move.
fn first_staying<'a>(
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
    fn folders_from_spotify_leave_the_users_own_alone() {
        let mut folders = Folders::default();
        let own = folders.create();
        folders.put("a", Some(&own));
        let found = vec![
            from_spotify("rock", &["a", "b", "c"]),
            from_spotify("sorted", &["a"]),
            from_spotify("empty", &[]),
        ];
        assert!(folders.import(found));
        let expected = [("New folder", "a".into()), ("ROCK", "bc".into())];
        assert_eq!(listed(&folders), expected);
    }

    #[test]
    fn a_folder_from_spotify_comes_only_once() {
        let mut folders = Folders::default();
        let found = || vec![from_spotify("rock", &["a"]), from_spotify("jazz", &["b"])];
        assert!(folders.import(found()));
        let rock = folders.holding("a").unwrap().uri.clone();
        folders.remove(&rock);
        folders.put("b", None);
        assert!(!folders.import(found()));
        assert_eq!(listed(&folders), [("JAZZ", String::new())]);

        assert!(!folders.import(vec![from_spotify("new", &[])]));
        assert!(folders.import(vec![from_spotify("new", &["a"])]), "filled");
        assert_eq!(folders.holding("a").unwrap().name, "NEW");
    }

    #[test]
    fn folders_saved_before_the_import_are_still_read() {
        let saved = r#"{"created":1,"folders":[{"uri":"folder-1","name":"Mood","items":["a"]}]}"#;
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
