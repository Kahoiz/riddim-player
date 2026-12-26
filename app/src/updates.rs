//! Replaces Riddim with a newer release from GitHub, which runs from the next
//! start on.

use std::{
    env, fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use reqwest::{
    StatusCode,
    header::{ACCEPT, USER_AGENT},
};
use serde::Deserialize;

use crate::installation::{client, remove_folder, unpack};

pub const CHECKED_EVERY: Duration = Duration::from_secs(60 * 60);
const LATEST: &str = "https://api.github.com/repos/Kahoiz/riddim-player/releases/latest";
/// The file in a release for this kind of computer, and what is in it.
const PACKAGE: Option<(&str, &str)> = if cfg!(debug_assertions) {
    None
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some(("Riddim-Windows.zip", "riddim.exe"))
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(("Riddim-Mac.zip", "Riddim.app"))
} else {
    None
};
/// Among the data of Riddim, where nobody comes across it.
const FOLDER: &str = "update";
/// Beside a program that is on another drive than the data, as only on the same
/// one it can be swapped in one step. Riddim 1.2.2 and older always used it.
const FOLDER_BESIDE: &str = "riddim-update";
/// The Riddim before this one may still be closing.
const CLEAN_UPS: usize = 10;
const BETWEEN_CLEAN_UPS: Duration = Duration::from_secs(3);

pub struct Updates {
    latest: String,
    archive: &'static str,
    program: &'static str,
    running: PathBuf,
    /// The program itself, or on a Mac the app it is in.
    installed: PathBuf,
    folder: PathBuf,
    folder_beside: PathBuf,
}

/// What runs from the next start on.
#[derive(Debug, PartialEq)]
pub struct Installed {
    pub version: String,
    pub program: PathBuf,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    url: String,
}

impl Updates {
    /// `None` when there are no releases for this kind of computer, and for a
    /// Riddim that is still being worked on.
    pub fn new(data: &Path) -> Result<Option<Self>> {
        let Some((archive, program)) = PACKAGE else {
            return Ok(None);
        };
        let running = env::current_exe().context("finding the program that runs")?;
        let installed = if cfg!(target_os = "macos") {
            let app = running
                .ancestors()
                .find(|path| path.extension().is_some_and(|extension| extension == "app"));
            app.context("Riddim is not in an app")?.to_owned()
        } else {
            running.clone()
        };
        Ok(Some(Self {
            latest: LATEST.to_owned(),
            archive,
            program,
            running,
            folder: data.join(FOLDER),
            folder_beside: installed.with_file_name(FOLDER_BESIDE),
            installed,
        }))
    }

    /// What an earlier update left behind, as a program cannot remove itself.
    pub async fn clean_up(&self) -> Result<()> {
        for _ in 1..CLEAN_UPS {
            if self.remove_folders().is_ok() {
                return Ok(());
            }
            tokio::time::sleep(BETWEEN_CLEAN_UPS).await;
        }
        self.remove_folders()
    }

    fn remove_folders(&self) -> Result<()> {
        remove_folder(&self.folder)?;
        remove_folder(&self.folder_beside)
    }

    pub async fn install_newer(&self, than: &str) -> Result<Option<Installed>> {
        let Some(release) = self.latest().await? else {
            return Ok(None);
        };
        let tag = &release.tag_name;
        let offered = version(tag).with_context(|| format!("{tag:?} is not a version"))?;
        let own = version(than).with_context(|| format!("{than:?} is not a version"))?;
        if offered <= own {
            return Ok(None);
        }
        let asset = release.assets.iter().find(|it| it.name == self.archive);
        let asset = asset.with_context(|| format!("{tag} has no {}", self.archive))?;
        match self.install(asset, &self.folder).await {
            Err(error) if is_on_another_drive(&error) => {
                remove_folder(&self.folder)?;
                self.install(asset, &self.folder_beside).await?;
            }
            result => result?,
        }
        Ok(Some(Installed {
            version: tag.trim_start_matches('v').to_owned(),
            program: self.running.clone(),
        }))
    }

    async fn install(&self, asset: &Asset, folder: &Path) -> Result<()> {
        remove_folder(folder)?;
        let files = folder.join("files");
        fs::create_dir_all(&files).with_context(|| format!("creating {}", files.display()))?;
        let archive = folder.join(self.archive);
        let answer = self.ask(&asset.url, "application/octet-stream").await?;
        let content = answer.error_for_status()?.bytes().await?;
        tokio::fs::write(&archive, content)
            .await
            .with_context(|| format!("writing {}", archive.display()))?;
        unpack(&archive, &files).await?;
        self.switch_to(&files.join(self.program), &folder.join("old"))
    }

    /// `None` when nothing has been released.
    async fn latest(&self) -> Result<Option<Release>> {
        let answer = self
            .ask(&self.latest, "application/vnd.github+json")
            .await?;
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let body = answer.error_for_status()?.bytes().await?;
        let release = serde_json::from_slice(&body).context("reading the latest release")?;
        Ok(Some(release))
    }

    async fn ask(&self, address: &str, wanted: &str) -> Result<reqwest::Response> {
        let request = client()?
            .get(address)
            .header(USER_AGENT, "Riddim")
            .header(ACCEPT, wanted);
        Ok(request.send().await?)
    }

    /// A program that runs can be moved, but not overwritten.
    fn switch_to(&self, new: &Path, old: &Path) -> Result<()> {
        if !new.exists() {
            bail!("there is no {} in the release", self.program);
        }
        fs::rename(&self.installed, old)
            .with_context(|| format!("moving {} away", self.installed.display()))?;
        if let Err(error) = fs::rename(new, &self.installed) {
            fs::rename(old, &self.installed).context("putting the old Riddim back")?;
            return Err(error).context("putting the new Riddim in place");
        }
        Ok(())
    }
}

fn is_on_another_drive(error: &anyhow::Error) -> bool {
    let cause = error.downcast_ref::<io::Error>();
    cause.is_some_and(|cause| cause.kind() == ErrorKind::CrossesDevices)
}

/// Of a tag such as v1.2.3.
fn version(tag: &str) -> Option<[u32; 3]> {
    let numbers = tag.trim_start_matches('v').split('.');
    let numbers: Option<Vec<u32>> = numbers.map(|number| number.parse().ok()).collect();
    numbers?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use std::process::{self, Command};

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::installation::tar;

    /// Stands in for GitHub with one release, whose file holds `program`.
    async fn github(name: &str, tag: &str, program: &str) -> Updates {
        let directory = env::temp_dir().join(format!("riddim-updates-{name}-{}", process::id()));
        let packed = directory.join("packed");
        fs::create_dir_all(&packed).unwrap();
        fs::write(directory.join("riddim"), "old").unwrap();
        fs::write(packed.join(program), "new").unwrap();
        let tar = Command::new(tar().unwrap())
            .args(["-czf", "-", "-C"])
            .arg(&packed)
            .arg(program)
            .output()
            .unwrap();
        assert!(tar.status.success());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let release = serde_json::json!({
            "tag_name": tag,
            "assets": [
                {"name": "licences.txt", "url": "elsewhere"},
                {"name": "Riddim.tar.gz", "url": format!("{address}/file")},
            ],
        });
        let release = release.to_string().into_bytes();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let length = stream.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
                let (status, body) = if request.starts_with("get /latest ") {
                    ("200 OK", release.clone())
                } else if request.starts_with("get /file ") {
                    ("200 OK", tar.stdout.clone())
                } else {
                    ("404 Not Found", Vec::new())
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(&body).await.unwrap();
            }
        });
        Updates {
            latest: format!("{address}/latest"),
            archive: "Riddim.tar.gz",
            program: "riddim",
            running: directory.join("riddim"),
            installed: directory.join("riddim"),
            folder: directory.join("data/update"),
            folder_beside: directory.join("riddim-update"),
        }
    }

    fn installed(updates: &Updates) -> String {
        fs::read_to_string(&updates.installed).unwrap()
    }

    fn remove(updates: &Updates) {
        fs::remove_dir_all(updates.installed.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_newer_release_replaces_the_program_and_the_old_one_goes_later() {
        let updates = github("newer", "v0.10.0", "riddim").await;
        let ready = updates.install_newer("0.9.1").await.unwrap().unwrap();
        assert_eq!(ready.version, "0.10.0");
        assert_eq!(ready.program, updates.installed);
        assert_eq!(installed(&updates), "new");
        let old = updates.folder.join("old");
        assert_eq!(fs::read_to_string(old).unwrap(), "old", "it still runs");
        assert!(!updates.folder_beside.exists(), "nothing is in the way");

        updates.clean_up().await.unwrap();
        assert!(!updates.folder.exists());
        assert_eq!(installed(&updates), "new");
        updates.clean_up().await.unwrap();
        remove(&updates);
    }

    #[tokio::test]
    async fn the_folder_an_older_riddim_left_beside_the_program_goes() {
        let updates = github("left", "v0.9.1", "riddim").await;
        fs::create_dir_all(updates.folder_beside.join("files")).unwrap();
        fs::write(updates.folder_beside.join("old"), "older").unwrap();
        updates.clean_up().await.unwrap();
        assert!(!updates.folder_beside.exists());
        assert_eq!(installed(&updates), "old");
        remove(&updates);
    }

    /// As one that is still closing on Windows.
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn what_cannot_be_removed_yet_is_tried_again() {
        let updates = github("closing", "v0.9.1", "riddim").await;
        // Nothing can be removed from within a file.
        let in_the_way = updates.folder.parent().unwrap().to_owned();
        fs::write(&in_the_way, "").unwrap();
        assert!(updates.remove_folders().is_err());
        let closing = tokio::spawn(async move {
            tokio::time::sleep(2 * BETWEEN_CLEAN_UPS).await;
            fs::remove_file(in_the_way).unwrap();
        });
        updates.clean_up().await.unwrap();
        closing.await.unwrap();
        remove(&updates);
    }

    /// The shared memory of Linux counts as another drive.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_program_on_another_drive_is_replaced_from_beside_it() {
        let mut updates = github("drive", "v2.0.0", "riddim").await;
        let elsewhere = PathBuf::from(format!("/dev/shm/riddim-updates-{}", process::id()));
        updates.folder = elsewhere.join("update");
        updates.install_newer("0.1.0").await.unwrap().unwrap();
        assert_eq!(installed(&updates), "new");
        assert!(!updates.folder.exists());
        assert!(updates.folder_beside.join("old").exists());
        updates.clean_up().await.unwrap();
        assert!(!updates.folder_beside.exists());
        fs::remove_dir_all(elsewhere).unwrap();
        remove(&updates);
    }

    #[tokio::test]
    async fn the_same_or_an_older_release_changes_nothing() {
        let updates = github("older", "v0.9.1", "riddim").await;
        for own in ["0.9.1", "0.10.0", "1.0.0"] {
            assert_eq!(updates.install_newer(own).await.unwrap(), None, "{own}");
        }
        assert_eq!(installed(&updates), "old");
        assert!(!updates.folder.exists());
        remove(&updates);
    }

    #[tokio::test]
    async fn what_cannot_be_used_leaves_the_program_alone() {
        let without_program = github("other", "v2.0.0", "something-else").await;
        let mut without_file = github("no-file", "v2.0.0", "riddim").await;
        without_file.archive = "Riddim-Amiga.zip";
        let odd = github("odd", "nightly", "riddim").await;
        for updates in [without_program, without_file, odd] {
            assert!(updates.install_newer("0.1.0").await.is_err());
            assert_eq!(installed(&updates), "old");
            remove(&updates);
        }
        let mut without_release = github("no-release", "v2.0.0", "riddim").await;
        without_release.latest += "-one";
        assert_eq!(without_release.install_newer("0.1.0").await.unwrap(), None);
        remove(&without_release);
    }

    #[test]
    fn versions_are_numbers() {
        assert_eq!(version("v1.20.3"), Some([1, 20, 3]));
        assert_eq!(version("0.1.0"), Some([0, 1, 0]));
        for odd in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "v1.2.x",
            "1.2.3-beta",
            "1..3",
            "-1.0.0",
        ] {
            assert_eq!(version(odd), None, "{odd:?}");
        }
    }
}
