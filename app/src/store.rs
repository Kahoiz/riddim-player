//! What the app remembers between runs, so it opens with the library in place.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};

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
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn cover_path(&self, id: &str) -> PathBuf {
        self.root.join("covers").join(id)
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
        write_whole(&self.list_path(name), &serde_json::to_vec(value)?)
    }

    fn list_path(&self, name: &str) -> PathBuf {
        let id = name.rsplit(':').next().unwrap_or(name);
        self.root.join("lists").join(format!("{id}.json"))
    }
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
