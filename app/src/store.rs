//! What the app remembers between runs, so it opens with the library in place.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};

#[cfg(test)]
thread_local! {
    /// For the tests that count how often a file is written.
    static WRITTEN: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        for directory in [root.clone(), root.join("lists"), root.join("covers")] {
            fs::create_dir_all(&directory)
                .with_context(|| format!("creating {}", directory.display()))?;
        }
        keep_to_the_user(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Ids come from Spotify's answers, and one that is no plain name could
    /// lead to a file elsewhere.
    pub fn cover_path(&self, id: &str) -> Result<PathBuf> {
        ensure!(is_plain_name(id), "{id:?} is no id of a cover");
        Ok(self.root.join("covers").join(id))
    }

    /// The saved list, or `None` when there is none or it cannot be used.
    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let path = self.list_path(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            Err(error) => {
                log::warn!("reading {}: {error}", path.display());
                return None;
            }
        };
        serde_json::from_slice(&bytes)
            .inspect_err(|error| log::warn!("ignoring damaged {}: {error}", path.display()))
            .ok()
    }

    /// For what exists nowhere else: a damaged file is set aside, so that
    /// writing a new one does not destroy it.
    pub fn read_own<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        let path = self.list_path(name);
        let value = self.read(name);
        if value.is_none() && path.exists() {
            let aside = path.with_extension("damaged");
            fs::rename(&path, &aside)
                .with_context(|| format!("setting {} aside", path.display()))?;
        }
        Ok(value)
    }

    /// Whether anything is saved under `name`, readable or not.
    pub fn has(&self, name: &str) -> bool {
        self.list_path(name).exists()
    }

    pub fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        let path = self.list_path(name);
        #[cfg(test)]
        WRITTEN.with_borrow_mut(|written| written.push(path.clone()));
        write_whole(&path, &serde_json::to_vec(value)?)
    }

    /// How often this thread has written what is saved under `name`.
    #[cfg(test)]
    pub fn writes_of(&self, name: &str) -> usize {
        let path = self.list_path(name);
        WRITTEN.with_borrow(|written| written.iter().filter(|it| **it == path).count())
    }

    /// Whatever is no part of a plain name is replaced, so that an id from
    /// Spotify's answers never leads to a file elsewhere.
    fn list_path(&self, name: &str) -> PathBuf {
        let id = name.rsplit(':').next().unwrap_or(name);
        let id: String = id
            .chars()
            .map(|letter| if is_plain(letter) { letter } else { '_' })
            .collect();
        self.root.join("lists").join(format!("{id}.json"))
    }
}

fn is_plain(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '-' || letter == '_'
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(is_plain)
}

/// The folder has the sign-in to Spotify, which other users of the computer
/// could read otherwise. Windows and macOS keep their folders to the user.
#[cfg(unix)]
fn keep_to_the_user(root: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(root, fs::Permissions::from_mode(0o700))
        .with_context(|| format!("keeping {} to its user", root.display()))
}

#[cfg(not(unix))]
fn keep_to_the_user(_: &Path) -> Result<()> {
    Ok(())
}

/// Replaces the file in one step, so a crash never leaves half of it.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension("new");
    fs::write(&temporary, bytes)
        .and_then(|()| fs::rename(&temporary, path))
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("riddim-{name}-{}", std::process::id()));
        Store::open(root).unwrap()
    }

    #[test]
    fn a_name_from_spotify_never_leads_out_of_the_folder() {
        let store = store("plain-names");
        let lists = store.root().join("lists");
        for name in [
            "spotify:album:../../x",
            "..",
            "/etc/passwd",
            "C:\\Users\\x",
            "\\\\host\\share\\x",
            "a/b",
            "",
            "東",
        ] {
            let path = store.list_path(name);
            assert_eq!(path.parent(), Some(lists.as_path()), "{name}");
            assert!(store.cover_path(name).is_err(), "{name}");
        }
        let cover = store.cover_path("ab67616d00004851387a").unwrap();
        assert_eq!(cover.parent(), Some(store.root().join("covers").as_path()));
        assert_eq!(
            store.list_path("spotify:playlist:a-B_9"),
            lists.join("a-B_9.json")
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_is_kept_to_its_user() {
        use std::os::unix::fs::PermissionsExt;
        let store = store("private");
        let mode = fs::metadata(store.root()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_saved_list_reads_back() {
        let store = store("round-trip");
        store
            .write("spotify:playlist:abc", &vec!["æ", "東"])
            .unwrap();
        assert_eq!(
            store.read::<Vec<String>>("spotify:playlist:abc").unwrap(),
            ["æ", "東"]
        );
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_damaged_file_of_the_users_own_is_kept() {
        let store = store("own");
        assert!(store.read_own::<Vec<String>>("own").unwrap().is_none());
        fs::write(store.list_path("own"), b"[\"cut off").unwrap();
        assert!(store.read_own::<Vec<String>>("own").unwrap().is_none());
        store.write("own", &["new"]).unwrap();
        let aside = store.list_path("own").with_extension("damaged");
        assert_eq!(fs::read(aside).unwrap(), b"[\"cut off");
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_missing_or_damaged_list_is_ignored() {
        let store = store("damaged");
        assert!(store.read::<Vec<String>>("absent").is_none());
        fs::write(store.list_path("broken"), b"[\"cut off").unwrap();
        assert!(store.read::<Vec<String>>("broken").is_none());
        fs::remove_dir_all(store.root()).unwrap();
    }
}
