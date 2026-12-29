//! Replaces Riddim with a newer release from GitHub, which runs from the next
//! start on.

use std::{
    env, fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{
    StatusCode,
    header::{ACCEPT, USER_AGENT},
};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::installation::{LARGEST_DOWNLOAD, body, client, remove_folder, unpack};

pub const CHECKED_EVERY: Duration = Duration::from_secs(60 * 60);
const LATEST: &str = "https://api.github.com/repos/Kahoiz/riddim-player/releases/latest";
/// As many as GitHub lists at once. Notes of older ones are not shown.
const MOST_RELEASES: usize = 100;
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
/// The public half of the key that every release is signed with. Its other
/// half is with whoever releases Riddim, so that nobody else can make
/// installed Riddims run their program: not even with the account on GitHub.
const RELEASE_KEY: [u8; 32] = [
    231, 166, 127, 89, 51, 43, 232, 11, 162, 227, 6, 167, 124, 60, 143, 13, 1, 57, 186, 226, 135,
    18, 239, 80, 111, 11, 165, 84, 43, 71, 107, 100,
];
/// What the file with the signature of an archive is called after it.
const SIGNATURE: &str = ".sig";
/// An Ed25519 signature has 64 bytes.
const LARGEST_SIGNATURE: usize = 1024;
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
    /// Where all releases are listed, newest first.
    releases: String,
    archive: &'static str,
    program: &'static str,
    /// Whose signature an archive needs.
    key: Vec<u8>,
    running: PathBuf,
    /// The program itself, or on a Mac the app it is in.
    installed: PathBuf,
    folder: PathBuf,
    folder_beside: PathBuf,
    /// The release that could not be put in place of the program. It is not
    /// downloaded again every hour, as that only goes well after a restart.
    not_switched_to: Mutex<Option<String>>,
}

/// What runs from the next start on.
#[derive(Debug, PartialEq)]
pub struct Installed {
    pub version: String,
    pub program: PathBuf,
}

/// What a release tells those who use Riddim.
#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    pub version: String,
    pub text: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    /// Its notes.
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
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
        let all = LATEST.trim_end_matches("/latest");
        Ok(Some(Self {
            latest: LATEST.to_owned(),
            releases: format!("{all}?per_page={MOST_RELEASES}"),
            archive,
            program,
            key: RELEASE_KEY.to_vec(),
            running,
            folder: data.join(FOLDER),
            folder_beside: installed.with_file_name(FOLDER_BESIDE),
            installed,
            not_switched_to: Mutex::new(None),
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
        self.put_back()?;
        remove_folder(&self.folder)?;
        remove_folder(&self.folder_beside)
    }

    /// A swap that was cut off between its two steps left no program, and the
    /// only one there is must not be removed with the folder it is in.
    fn put_back(&self) -> Result<()> {
        if self.installed.exists() {
            return Ok(());
        }
        let olds = [&self.folder, &self.folder_beside].map(|folder| folder.join("old"));
        let Some(old) = olds.iter().find(|old| old.exists()) else {
            return Ok(());
        };
        fs::rename(old, &self.installed)
            .with_context(|| format!("putting {} back", self.installed.display()))
    }

    pub async fn install_newer(&self, than: &str) -> Result<Option<Installed>> {
        self.put_back()?;
        let Some(release) = self.latest().await? else {
            return Ok(None);
        };
        let tag = &release.tag_name;
        let offered = version(tag).with_context(|| format!("{tag:?} is not a version"))?;
        let own = version(than).with_context(|| format!("{than:?} is not a version"))?;
        if offered <= own {
            return Ok(None);
        }
        if self.not_switched_to.lock().await.as_ref() == Some(tag) {
            return Ok(None);
        }
        let asset = release.assets.iter().find(|it| it.name == self.archive);
        let asset = asset.with_context(|| format!("{tag} has no {}", self.archive))?;
        let signature = format!("{}{SIGNATURE}", self.archive);
        let signature = release.assets.iter().find(|it| it.name == signature);
        let signature = signature.with_context(|| format!("{tag} is not signed"))?;
        let content = self.signed(asset, signature).await?;
        match self.install(tag, &content, &self.folder).await {
            Err(error) if is_on_another_drive(&error) => {
                remove_folder(&self.folder)?;
                self.install(tag, &content, &self.folder_beside).await?;
            }
            result => result?,
        }
        Ok(Some(Installed {
            version: tag.trim_start_matches('v').to_owned(),
            program: self.running.clone(),
        }))
    }

    /// Of every release after `after` up to `up_to`, newest first. Without
    /// `after`, or with one that is no version, only those of `up_to`.
    pub async fn notes(&self, after: Option<&str>, up_to: &str) -> Result<Vec<Notes>> {
        let newest = version(up_to).with_context(|| format!("{up_to:?} is not a version"))?;
        let after = after.and_then(version);
        let answer = self
            .ask(&self.releases, "application/vnd.github+json")
            .await?;
        let body = answer.error_for_status()?.bytes().await?;
        let releases: Vec<Release> =
            serde_json::from_slice(&body).context("reading the releases")?;
        let mut wanted: Vec<([u32; 3], String)> = releases
            .into_iter()
            .filter_map(|release| {
                let version = version(&release.tag_name)?;
                let text = release.body?.trim().to_owned();
                let is_wanted = match after {
                    Some(after) => after < version && version <= newest,
                    None => version == newest,
                };
                (is_wanted && !text.is_empty()).then_some((version, text))
            })
            .collect();
        wanted.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
        Ok(wanted
            .into_iter()
            .map(|([major, minor, patch], text)| Notes {
                version: format!("{major}.{minor}.{patch}"),
                text,
            })
            .collect())
    }

    /// The archive, once it is sure that it was made by who releases Riddim.
    async fn signed(&self, archive: &Asset, signature: &Asset) -> Result<Vec<u8>> {
        let content = self.download(archive, LARGEST_DOWNLOAD).await?;
        let signature = self.download(signature, LARGEST_SIGNATURE).await?;
        let is_signed = UnparsedPublicKey::new(&ED25519, &self.key).verify(&content, &signature);
        ensure!(
            is_signed.is_ok(),
            "{} is not signed with the key of Riddim's releases",
            archive.name
        );
        Ok(content)
    }

    async fn download(&self, asset: &Asset, most: usize) -> Result<Vec<u8>> {
        let answer = self.ask(&asset.url, "application/octet-stream").await?;
        body(answer.error_for_status()?, most).await
    }

    async fn install(&self, tag: &str, content: &[u8], folder: &Path) -> Result<()> {
        remove_folder(folder)?;
        let files = folder.join("files");
        fs::create_dir_all(&files).with_context(|| format!("creating {}", files.display()))?;
        let archive = folder.join(self.archive);
        tokio::fs::write(&archive, content)
            .await
            .with_context(|| format!("writing {}", archive.display()))?;
        unpack(&archive, &files).await?;
        let switched = self.switch_to(&files.join(self.program), &folder.join("old"));
        // From another drive it is tried again from beside the program.
        if matches!(&switched, Err(error) if !is_on_another_drive(error)) {
            *self.not_switched_to.lock().await = Some(tag.to_owned());
        }
        switched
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

    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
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
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let signature = key.sign(&tar.stdout).as_ref().to_vec();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let release = serde_json::json!({
            "tag_name": tag,
            "assets": [
                {"name": "licences.txt", "url": "elsewhere"},
                {"name": "Riddim.tar.gz", "url": format!("{address}/file")},
                {"name": "Riddim.tar.gz.sig", "url": format!("{address}/signature")},
                {"name": "Riddim-Unsigned.tar.gz", "url": format!("{address}/file")},
            ],
        });
        let release = release.to_string().into_bytes();
        let all = serde_json::json!([
            {"tag_name": "nightly", "body": "**New**\n- Not a version"},
            {"tag_name": "v0.10.0", "body": "\r\n**New**\r\n- Ten\r\n"},
            {"tag_name": "v0.9.1", "body": "**Fixed**\n- Nine point one", "assets": []},
            {"tag_name": "v0.9.0", "body": null},
            {"tag_name": "v0.8.0", "body": "   "},
            {"tag_name": "v0.7.0", "body": "**New**\n- Seven"},
            {"tag_name": "v0.11.0", "body": "**New**\n- Eleven"},
        ]);
        let all = all.to_string().into_bytes();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let length = stream.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
                let (status, body) = if request.starts_with("get /latest ") {
                    ("200 OK", release.clone())
                } else if request.starts_with("get /releases ") {
                    ("200 OK", all.clone())
                } else if request.starts_with("get /signature ") {
                    ("200 OK", signature.clone())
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
            releases: format!("{address}/releases"),
            archive: "Riddim.tar.gz",
            program: "riddim",
            key: key.public_key().as_ref().to_vec(),
            running: directory.join("riddim"),
            installed: directory.join("riddim"),
            folder: directory.join("data/update"),
            folder_beside: directory.join("riddim-update"),
            not_switched_to: Mutex::new(None),
        }
    }

    fn installed(updates: &Updates) -> String {
        fs::read_to_string(&updates.installed).unwrap()
    }

    fn remove(updates: &Updates) {
        fs::remove_dir_all(updates.installed.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_release_that_is_not_signed_with_the_key_is_not_installed() {
        let mut updates = github("forged", "v0.10.0", "riddim").await;
        let own = std::mem::take(&mut updates.key);
        let mut others = own.clone();
        others[0] ^= 1;
        for key in [others, Vec::new(), RELEASE_KEY.to_vec()] {
            updates.key = key;
            let refused = updates.install_newer("0.9.1").await.unwrap_err();
            assert!(format!("{refused:#}").contains("not signed with the key"));
            assert_eq!(installed(&updates), "old");
            assert!(!updates.folder.exists(), "nothing of it is kept");
        }

        updates.key = own;
        updates.archive = "Riddim-Unsigned.tar.gz";
        let refused = updates.install_newer("0.9.1").await.unwrap_err();
        assert!(format!("{refused:#}").contains("is not signed"));
        assert_eq!(installed(&updates), "old");
        remove(&updates);
    }

    #[test]
    fn the_key_of_the_releases_is_one_that_signatures_are_checked_with() {
        // What sign.sh made of a file that holds "Riddim".
        let signature = [
            255, 157, 115, 145, 160, 148, 254, 85, 210, 92, 135, 213, 78, 42, 4, 214, 2, 29, 171,
            104, 115, 147, 210, 240, 75, 126, 15, 32, 21, 78, 6, 221, 149, 135, 98, 33, 168, 46,
            179, 226, 54, 83, 16, 102, 88, 53, 206, 170, 182, 163, 193, 93, 177, 184, 67, 168, 15,
            73, 245, 156, 114, 196, 160, 0,
        ];
        let key = UnparsedPublicKey::new(&ED25519, RELEASE_KEY);
        assert!(key.verify(b"Riddim", &signature).is_ok());
        assert!(key.verify(b"riddim", &signature).is_err());
        assert!(key.verify(b"", &[0; 64]).is_err());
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
    async fn the_notes_are_those_of_every_release_since_the_one_that_ran_before() {
        let updates = github("notes", "v0.10.0", "riddim").await;
        let told = |notes: Vec<Notes>| -> Vec<(String, String)> {
            let told = notes.into_iter().map(|notes| (notes.version, notes.text));
            told.collect()
        };
        let ten = ("0.10.0".to_owned(), "**New**\r\n- Ten".to_owned());
        let nine = ("0.9.1".to_owned(), "**Fixed**\n- Nine point one".to_owned());
        let seven = ("0.7.0".to_owned(), "**New**\n- Seven".to_owned());

        let since = updates.notes(Some("0.9.0"), "0.10.0").await.unwrap();
        assert_eq!(told(since), [ten.clone(), nine.clone()], "newest first");
        let since = updates.notes(Some("v0.6.9"), "0.10.0").await.unwrap();
        assert_eq!(told(since), [ten.clone(), nine.clone(), seven]);
        let only = updates.notes(None, "0.10.0").await.unwrap();
        assert_eq!(told(only), std::slice::from_ref(&ten));
        for odd in [
            "",
            "ten",
            "1.2",
            "1.2.3.4",
            "-1.0.0",
            "9".repeat(40).as_str(),
        ] {
            let only = updates.notes(Some(odd), "0.10.0").await.unwrap();
            assert_eq!(told(only), std::slice::from_ref(&ten), "{odd:?}");
        }

        for (after, up_to) in [("0.10.0", "0.10.0"), ("0.11.0", "0.10.0")] {
            let none = updates.notes(Some(after), up_to).await.unwrap();
            assert_eq!(none, [], "{after} to {up_to}");
        }
        assert_eq!(updates.notes(None, "0.9.0").await.unwrap(), [], "none");
        assert_eq!(updates.notes(None, "0.8.0").await.unwrap(), [], "blank");
        assert_eq!(updates.notes(None, "0.5.0").await.unwrap(), [], "unknown");
        assert!(updates.notes(None, "soon").await.is_err());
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

    #[tokio::test]
    async fn a_program_that_a_cut_off_swap_moved_away_is_put_back() {
        let updates = github("cut-off", "v0.9.1", "riddim").await;
        for folder in [&updates.folder, &updates.folder_beside] {
            fs::create_dir_all(folder.join("files")).unwrap();
            fs::rename(&updates.installed, folder.join("old")).unwrap();
            updates.clean_up().await.unwrap();
            assert_eq!(installed(&updates), "old", "{}", folder.display());
            assert!(!folder.exists(), "what else it held goes");
        }

        fs::remove_file(&updates.installed).unwrap();
        fs::create_dir_all(&updates.folder).unwrap();
        fs::create_dir_all(&updates.folder_beside).unwrap();
        fs::write(updates.folder.join("old"), "among the data").unwrap();
        fs::write(updates.folder_beside.join("old"), "beside").unwrap();
        updates.clean_up().await.unwrap();
        assert_eq!(installed(&updates), "among the data", "only one is needed");
        assert!(!updates.folder.exists() && !updates.folder_beside.exists());

        fs::remove_file(&updates.installed).unwrap();
        fs::create_dir_all(updates.folder.join("files")).unwrap();
        updates.clean_up().await.unwrap();
        assert!(!updates.installed.exists(), "there is none to put back");
        assert!(!updates.folder.exists());
        remove(&updates);
    }

    #[tokio::test]
    async fn a_program_that_is_there_is_not_replaced_by_an_older_one() {
        let updates = github("there", "v0.9.1", "riddim").await;
        fs::create_dir_all(&updates.folder).unwrap();
        fs::write(updates.folder.join("old"), "older").unwrap();
        updates.clean_up().await.unwrap();
        assert_eq!(installed(&updates), "old");
        assert!(!updates.folder.exists());
        remove(&updates);
    }

    /// The Riddim that could not put it back itself still runs.
    #[tokio::test]
    async fn a_program_that_was_moved_away_is_put_back_before_the_next_update() {
        let updates = github("moved", "v0.10.0", "riddim").await;
        fs::create_dir_all(&updates.folder).unwrap();
        fs::rename(&updates.installed, updates.folder.join("old")).unwrap();
        assert_eq!(updates.install_newer("0.10.0").await.unwrap(), None);
        assert_eq!(installed(&updates), "old");

        fs::rename(&updates.installed, updates.folder.join("old")).unwrap();
        updates.install_newer("0.9.1").await.unwrap().unwrap();
        assert_eq!(installed(&updates), "new");
        let old = fs::read_to_string(updates.folder.join("old")).unwrap();
        assert_eq!(old, "old", "and not removed with the folder");
        remove(&updates);
    }

    #[tokio::test]
    async fn a_release_that_cannot_be_switched_to_is_downloaded_once() {
        let mut updates = github("stuck", "v2.0.0", "riddim").await;
        let newer = github("stuck-newer", "v2.0.1", "riddim").await;
        // Stands in for a program that may not be moved.
        fs::remove_file(&updates.installed).unwrap();
        let failed = updates.install_newer("0.1.0").await.unwrap_err();
        assert!(format!("{failed:#}").contains("moving"), "{failed:#}");
        assert!(updates.folder.exists());

        remove_folder(&updates.folder).unwrap();
        fs::write(&updates.installed, "old").unwrap();
        for _ in 0..2 {
            assert_eq!(updates.install_newer("0.1.0").await.unwrap(), None);
            assert!(!updates.folder.exists(), "nothing is downloaded");
            assert_eq!(installed(&updates), "old");
        }

        updates.latest = newer.latest.clone();
        updates.key = newer.key.clone();
        let ready = updates.install_newer("0.1.0").await.unwrap().unwrap();
        assert_eq!(ready.version, "2.0.1", "a newer one is tried");
        assert_eq!(installed(&updates), "new");
        remove(&updates);
        remove(&newer);
    }

    #[tokio::test]
    async fn a_release_without_the_program_is_downloaded_once() {
        let updates = github("empty", "v2.0.0", "something-else").await;
        assert!(updates.install_newer("0.1.0").await.is_err());
        remove_folder(&updates.folder).unwrap();
        assert_eq!(updates.install_newer("0.1.0").await.unwrap(), None);
        assert!(!updates.folder.exists());
        assert_eq!(installed(&updates), "old");
        remove(&updates);
    }

    #[tokio::test]
    async fn what_could_not_be_downloaded_is_tried_again() {
        let mut updates = github("again", "v2.0.0", "riddim").await;
        let address = std::mem::take(&mut updates.latest);
        let key = std::mem::take(&mut updates.key);
        updates.latest = "http://127.0.0.1:1/latest".into();
        assert!(updates.install_newer("0.1.0").await.is_err(), "no network");
        updates.latest = address;
        let refused = updates.install_newer("0.1.0").await.unwrap_err();
        assert!(format!("{refused:#}").contains("not signed with the key"));

        updates.key = key;
        updates.install_newer("0.1.0").await.unwrap().unwrap();
        assert_eq!(installed(&updates), "new");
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
