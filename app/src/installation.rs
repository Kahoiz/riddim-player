//! Gets Soloist from Spotify, and a newer one before it expires.
//! https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates

use std::{
    env, fmt, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime},
};

use anyhow::{Context, Result, bail, ensure};
use tokio::process::Command;

use crate::soloist::{self, EXECUTABLE, without_window};

/// Many times a Soloist or a Riddim.
pub const LARGEST_DOWNLOAD: usize = 512 * 1024 * 1024;

const DOWNLOADS: &str = "https://soloist-builds.spotifycdn.com";
const ARCHIVE: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("soloist_release_windows_x86_64.zip")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("soloist_release_osx_arm64.tar.gz")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("soloist_release_x86_64.tar.gz")
} else {
    None
};
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Without anything arriving.
const LONGEST_SILENCE: Duration = Duration::from_secs(30);

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Set by Spotify, and counted from when it was built.
const LIFETIME: Duration = DAY.saturating_mul(90);
/// Leaves a month in which Spotify can be reached.
const RENEWED_AFTER: Duration = DAY.saturating_mul(60);

/// Holds a newer Soloist until the next start.
const NEXT: &str = "next";
const DOWNLOAD: &str = "download";

#[derive(Debug)]
pub struct NotDownloaded;

impl fmt::Display for NotDownloaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Soloist, which makes the sound, could not be downloaded")
    }
}

/// The folder Soloist is in, and where a newer one comes from.
#[derive(Clone)]
pub struct Installation {
    directory: PathBuf,
    /// `None` when Spotify makes none for this kind of computer.
    address: Option<String>,
}

impl Installation {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            address: ARCHIVE.map(|archive| format!("{DOWNLOADS}/{archive}")),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn is_missing(&self) -> bool {
        !self.directory.join(EXECUTABLE).exists()
    }

    /// Replaces Soloist with the newer one, if there is one. It must not run.
    pub fn switch_to_next(&self) -> Result<()> {
        let next = self.directory.join(NEXT);
        let files = match fs::read_dir(&next) {
            Ok(files) => files,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error).context("reading the newer Soloist"),
        };
        for file in files {
            let file = file?;
            fs::rename(file.path(), self.directory.join(file.file_name()))
                .with_context(|| format!("replacing {}", file.file_name().display()))?;
        }
        fs::remove_dir(&next).context("removing the folder of the newer Soloist")
    }

    /// Downloads a Soloist for the next start.
    pub async fn download(&self) -> Result<()> {
        self.prepare_next().await.context(NotDownloaded)
    }

    /// Downloads a newer one if this one is getting old.
    pub async fn renew(&self) -> Result<()> {
        if self.directory.join(NEXT).exists() {
            return Ok(());
        }
        if age(soloist::built(&self.directory).await?) < RENEWED_AFTER {
            return Ok(());
        }
        self.download().await?;
        log::info!("a newer Soloist is ready for the next start");
        Ok(())
    }

    async fn prepare_next(&self) -> Result<()> {
        let address = self
            .address
            .as_ref()
            .context("Spotify has none for this kind of computer")?;
        let download = self.directory.join(DOWNLOAD);
        let files = download.join("files");
        // An earlier one may have been cut off.
        remove_folder(&download)?;
        fs::create_dir_all(&files).with_context(|| format!("creating {}", files.display()))?;

        let archive = download.join("archive");
        tokio::fs::write(&archive, fetch(address).await?)
            .await
            .with_context(|| format!("writing {}", archive.display()))?;
        unpack(&archive, &files).await?;
        if age(soloist::built(&files).await?) >= LIFETIME {
            bail!("Spotify only has one that has expired");
        }

        let next = self.directory.join(NEXT);
        remove_folder(&next)?;
        fs::rename(&files, &next).context("keeping the newer Soloist")?;
        remove_folder(&download)
    }
}

/// Nothing for what was built in the future, as then the clock is wrong.
fn age(built: SystemTime) -> Duration {
    built.elapsed().unwrap_or_default()
}

async fn fetch(address: &str) -> Result<Vec<u8>> {
    let answer = client()?.get(address).send().await?.error_for_status()?;
    body(answer, LARGEST_DOWNLOAD).await
}

/// All of an answer, which is kept in memory: one that goes on and on is
/// given up at `most` bytes.
pub async fn body(mut answer: reqwest::Response, most: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        ensure!(
            body.len() + chunk.len() <= most,
            "the download is larger than {most} bytes"
        );
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub fn client() -> Result<reqwest::Client> {
    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(LONGEST_SILENCE);
    Ok(client.build()?)
}

/// Windows and macOS both come with a tar that reads zip files too.
pub async fn unpack(archive: &Path, into: &Path) -> Result<()> {
    let output = without_window(Command::new(tar()?))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .context("starting tar")?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        bail!("unpacking failed ({}): {}", output.status, reason.trim());
    }
    Ok(())
}

/// By its full path on Windows, as another tar may come first there.
pub fn tar() -> Result<PathBuf> {
    if !cfg!(windows) {
        return Ok("tar".into());
    }
    let windows = env::var_os("SystemRoot").context("SystemRoot is not set")?;
    Ok(Path::new(&windows).join("System32").join("tar.exe"))
}

pub fn remove_folder(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(all(test, unix))]
pub mod tests {
    use std::{io::Write, process, time::UNIX_EPOCH};

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let name = format!("riddim-installation-{name}-{}", process::id());
        let directory = env::temp_dir().join(name);
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    pub fn built_days_ago(days: u32) -> u64 {
        let built = SystemTime::now() - DAY * days;
        built.duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    /// `script` runs for everything but the question for the version.
    pub fn put_soloist(directory: &Path, days_old: u32, script: &str) {
        let built = built_days_ago(days_old);
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --version ] && echo 'soloist 2 build {built}' && exit\n{script}\n"
        );
        write_program(&directory.join(EXECUTABLE), &script);
    }

    /// By another program. A file that is open for writing here is also open in
    /// what other tests start at that moment, and then it cannot be run.
    pub fn write_program(path: &Path, script: &str) {
        let mut shell = process::Command::new("sh")
            .args([
                "-c",
                "rm -f \"$1\" && cat > \"$1\" && chmod 700 \"$1\"",
                "sh",
            ])
            .arg(path)
            .stdin(process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = shell.stdin.take().unwrap();
        input.write_all(script.as_bytes()).unwrap();
        drop(input);
        assert!(shell.wait().unwrap().success());
    }

    /// Packed the way Spotify does it.
    pub fn packed(directory: &Path, days_old: u32, script: &str) -> Vec<u8> {
        let files = directory.join("to-pack");
        fs::create_dir_all(&files).unwrap();
        put_soloist(&files, days_old, script);
        fs::write(files.join("CHANGELOG.md"), "new").unwrap();
        let tar = process::Command::new("tar")
            // The tar of macOS otherwise adds so many zeros that half of the
            // archive has all the files.
            .args(["-b", "1", "-czf", "-", "-C"])
            .arg(&files)
            .args([EXECUTABLE, "CHANGELOG.md"])
            .output()
            .unwrap();
        assert!(tar.status.success());
        fs::remove_dir_all(files).unwrap();
        tar.stdout
    }

    /// Stands in for Spotify, and answers every request with `body`.
    pub async fn installation(directory: &Path, status: &str, body: Vec<u8>) -> Installation {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/soloist", listener.local_addr().unwrap());
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request).await.unwrap();
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(&body).await.unwrap();
            }
        });
        Installation {
            directory: directory.to_owned(),
            address: Some(address),
        }
    }

    async fn days_old(directory: &Path) -> u64 {
        age(soloist::built(directory).await.unwrap()).as_secs() / DAY.as_secs()
    }

    #[tokio::test]
    async fn a_missing_soloist_is_downloaded_and_keeps_what_is_beside_it() {
        let directory = folder("missing");
        fs::write(directory.join("data"), "the key").unwrap();
        let body = packed(&directory, 1, "");
        let installation = installation(&directory, "200 OK", body).await;
        installation.switch_to_next().unwrap();
        assert!(installation.is_missing());

        installation.download().await.unwrap();
        assert!(installation.is_missing(), "not before the switch");
        installation.switch_to_next().unwrap();
        assert!(!installation.is_missing());
        assert_eq!(days_old(&directory).await, 1);
        let kept = fs::read_to_string(directory.join("data")).unwrap();
        assert_eq!(kept, "the key");
        assert!(!directory.join(NEXT).exists());
        assert!(!directory.join(DOWNLOAD).exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn only_an_old_soloist_is_renewed_and_not_before_the_next_start() {
        let directory = folder("old");
        let body = packed(&directory, 1, "");
        let installation = installation(&directory, "200 OK", body).await;
        put_soloist(&directory, 59, "");
        installation.renew().await.unwrap();
        assert!(!directory.join(NEXT).exists());

        fs::remove_file(directory.join(EXECUTABLE)).unwrap();
        put_soloist(&directory, 61, "");
        installation.renew().await.unwrap();
        assert_eq!(days_old(&directory).await, 61);
        installation.switch_to_next().unwrap();
        assert_eq!(days_old(&directory).await, 1);
        let changes = fs::read_to_string(directory.join("CHANGELOG.md")).unwrap();
        assert_eq!(changes, "new");
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn what_cannot_be_used_does_not_replace_soloist() {
        let directory = folder("unusable");
        put_soloist(&directory, 61, "");
        let whole = packed(&directory, 1, "");
        let expired = packed(&directory, 90, "");
        // Half of it is enough for all the files with some versions of tar.
        let cut_off = whole[..whole.len() / 4].to_vec();
        let answers = [
            ("503 Service Unavailable", whole),
            ("200 OK", expired),
            ("200 OK", cut_off),
            ("200 OK", b"<html>Sign in to this network</html>".to_vec()),
            ("200 OK", Vec::new()),
        ];
        for (index, (status, body)) in answers.into_iter().enumerate() {
            let installation = installation(&directory, status, body).await;
            let error = installation.renew().await.unwrap_err();
            assert!(error.is::<NotDownloaded>(), "{index}: {error:#}");
            assert!(!directory.join(NEXT).exists(), "{index}");
            installation.switch_to_next().unwrap();
            assert_eq!(days_old(&directory).await, 61, "{index}");
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn a_computer_soloist_is_not_made_for_is_told_so() {
        let directory = folder("unknown");
        let installation = Installation {
            directory: directory.clone(),
            address: None,
        };
        let error = installation.download().await.unwrap_err();
        assert!(format!("{error:#}").contains("this kind of computer"));
        fs::remove_dir_all(directory).unwrap();
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use crate::soloist::{ApiKey, KeyMissing, Soloist, Wanted};

    #[tokio::test]
    #[ignore = "downloads Soloist from Spotify"]
    async fn spotifys_own_download_replaces_an_older_one_and_takes_a_key() {
        let name = format!("riddim-live-{}", std::process::id());
        let directory = env::temp_dir().join(name);
        let installation = Installation::new(directory.clone());
        for _ in 0..2 {
            installation.download().await.unwrap();
            installation.switch_to_next().unwrap();
            let built = soloist::built(&directory).await.unwrap();
            assert!(age(built) < LIFETIME);
        }
        installation.renew().await.unwrap();

        let started = Soloist::start(&directory, &Wanted::default(), None).await;
        assert!(started.err().unwrap().is::<KeyMissing>());
        let key = ApiKey::read("made-up").unwrap();
        soloist::save_key(&directory, &key).await.unwrap();
        fs::remove_dir_all(directory).unwrap();
    }
}
