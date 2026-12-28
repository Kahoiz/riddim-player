//! Runs Spotify's Soloist player and talks to its local control socket.
//! https://developer.spotify.com/documentation/soloist/reference/websocket-api

use std::{
    fmt,
    fs::{self, File},
    io::ErrorKind,
    path::Path,
    process::{ExitStatus, Stdio},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    io::AsyncWriteExt,
    net::TcpStream,
    process::{Child, Command},
    time::{sleep, timeout},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

use crate::{
    equalizer::Equalizer, process_group::ProcessGroup, song_cache::SongCache, sound::Sound,
    tone::Tone,
};

/// What every Riddim is called among the devices of the account, before
/// the name of its computer.
const DEVICE_NAME: &str = "Riddim";
const LONGEST_COMPUTER_NAME: usize = 40;

/// "Riddim (Desk)", so that the Riddims of an account can be told apart.
pub fn device_name() -> String {
    named_after(&gethostname::gethostname().to_string_lossy())
}

fn named_after(computer: &str) -> String {
    let letters = computer
        .trim()
        .chars()
        .filter(|letter| !letter.is_control());
    let computer: String = letters.take(LONGEST_COMPUTER_NAME).collect();
    if computer.is_empty() {
        DEVICE_NAME.to_owned()
    } else {
        format!("{DEVICE_NAME} ({computer})")
    }
}

/// Whether a device of that name is a Riddim. Those before 1.5.0 had no
/// computer in their name.
pub fn is_riddim(device: &str) -> bool {
    let after = device.strip_prefix(DEVICE_NAME);
    after.is_some_and(|rest| rest.is_empty() || (rest.starts_with(" (") && rest.ends_with(')')))
}
pub const EXECUTABLE: &str = if cfg!(windows) {
    "soloist.exe"
} else {
    "soloist"
};
const START_TIMEOUT: Duration = Duration::from_secs(20);
const PORT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const LOG: &str = "soloist.log";
const DATA: &str = "data";
/// What Soloist ends with 90 days after it was built.
const EXPIRED: i32 = 10;
/// The last words of a Soloist without a key, which it has no exit code for.
const NO_KEY: &str = "API key setup is incomplete";
/// Set by Spotify.
pub const LONGEST_KEY: usize = 4096;

/// Only a newer Soloist helps.
#[derive(Debug)]
pub struct Expired;

impl fmt::Display for Expired {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Soloist has expired")
    }
}

impl std::error::Error for Expired {}

/// The user can help.
#[derive(Debug)]
pub struct KeyMissing;

impl fmt::Display for KeyMissing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("No sound. Add your Soloist API key in Options.")
    }
}

impl std::error::Error for KeyMissing {}

/// Cannot be printed, so that it does not end up in the log.
#[derive(Clone, PartialEq)]
pub struct ApiKey(String);

impl ApiKey {
    /// `None` for what Soloist would not take.
    pub fn read(text: &str) -> Option<Self> {
        let key = text.trim();
        let is_key = (1..=LONGEST_KEY).contains(&key.len())
            && key.bytes().all(|letter| letter.is_ascii_graphic());
        is_key.then(|| Self(key.to_owned()))
    }
}

/// What Soloist is started with. A change that is announced restarts it.
#[derive(Clone, Default)]
pub struct Wanted {
    pub sound: Sound,
    pub song_cache: SongCache,
    /// To be saved. `None` leaves the key it has.
    pub new_key: Option<ApiKey>,
}

pub struct Soloist {
    // Before the player, which it still has to turn up again.
    equalizer: Option<Equalizer>,
    // Stops the player when dropped.
    process: Child,
    group: Arc<ProcessGroup>,
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

impl Soloist {
    /// `volume` is what Soloist starts with, or its own choice for `None`.
    pub async fn start(directory: &Path, wanted: &Wanted, volume: Option<u8>) -> Result<Self> {
        let data = directory.join(DATA);
        let port_file = data.join("ws.port");
        remove_if_present(&port_file)?;

        let log = File::create(directory.join(LOG))
            .with_context(|| format!("Soloist is not set up in {}", directory.display()))?;
        let mut command = program(directory);
        command
            .args(["--device-name", &device_name(), "--ws", "127.0.0.1:0"])
            .arg("--data-dir")
            .arg(&data)
            .arg("--cache-dir")
            .arg(directory.join("cache"))
            .args(["--cache-size", &wanted.song_cache.megabytes().to_string()])
            .args(wanted.sound.arguments())
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true);
        if let Some(volume) = volume {
            command.args(["--initial-volume", &volume.to_string()]);
        }
        #[cfg(unix)]
        command.process_group(0);
        let group = ProcessGroup::new()?;
        let mut process = command.spawn().context("starting Soloist")?;
        group.add(&process)?;

        let port = timeout(
            START_TIMEOUT,
            wait_for_port(&mut process, &port_file, directory),
        )
        .await
        .context("Soloist did not open its control socket in time")??;
        let (socket, _) = connect_async(format!("ws://127.0.0.1:{port}"))
            .await
            .context("connecting to Soloist")?;
        Ok(Self {
            equalizer: None,
            process,
            group: Arc::new(group),
            socket,
        })
    }

    pub fn equalize(&mut self, sound: &Sound, tone: Tone) -> Result<()> {
        let process = self.process.id().context("Soloist has stopped")?;
        let equalizer = Equalizer::start(process, self.group.clone(), sound, tone)?;
        self.equalizer = Some(equalizer);
        Ok(())
    }

    pub fn set_tone(&self, tone: Tone) {
        if let Some(equalizer) = &self.equalizer {
            equalizer.set(tone);
        }
    }

    /// Though the equalizer listens. That is normal while nothing plays.
    pub fn is_unheard(&self) -> bool {
        self.equalizer
            .as_ref()
            .is_some_and(Equalizer::hears_nothing)
    }

    /// Waits until it is gone: another one cannot use its files before that.
    pub async fn stop(mut self) -> Result<()> {
        self.equalizer = None;
        self.process.kill().await.context("stopping Soloist")
    }

    pub async fn send(&mut self, mut command: Value) -> Result<()> {
        command["type"] = json!("command");
        self.socket
            .send(Message::text(command.to_string()))
            .await
            .context("sending a command to Soloist")
    }

    /// Safe to cancel: an event is either returned or still waiting.
    pub async fn next_event(&mut self) -> Result<Value> {
        loop {
            let message = self.socket.next().await.context("Soloist stopped")??;
            if let Message::Text(text) = message {
                return serde_json::from_str(&text).context("reading an event from Soloist");
            }
        }
    }
}

fn program(directory: &Path) -> Command {
    without_window(Command::new(directory.join(EXECUTABLE)))
}

pub fn without_window(
    #[cfg_attr(not(windows), expect(unused_mut))] mut command: Command,
) -> Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Soloist keeps the key itself. It must not run meanwhile.
pub async fn save_key(directory: &Path, key: &ApiKey) -> Result<()> {
    timeout(START_TIMEOUT, hand_over_key(directory, key))
        .await
        .context("Soloist did not answer in time")
        .flatten()
        .context("The API key was not saved")
}

async fn hand_over_key(directory: &Path, key: &ApiKey) -> Result<()> {
    let mut process = program(directory)
        .arg("setup-api-key")
        .arg("--data-dir")
        .arg(directory.join(DATA))
        // Other programs can see arguments, but not this.
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("starting Soloist")?;
    let mut input = process.stdin.take().context("Soloist takes no input")?;
    let handed_over = input.write_all(format!("{}\n", key.0).as_bytes()).await;
    drop(input);
    let output = process.wait_with_output().await?;
    if !output.status.success() {
        return Err(reason(output.status, &output.stderr));
    }
    handed_over.context("handing the key to Soloist")
}

/// What Spotify knows the Soloist in `directory` by, once it has run.
pub async fn device_id(directory: &Path) -> Result<String> {
    let file = directory.join(DATA).join(".device_id");
    let id = tokio::fs::read_to_string(&file).await;
    let id = id.with_context(|| format!("reading {}", file.display()))?;
    let id = id.trim();
    ensure!(!id.is_empty(), "{} is empty", file.display());
    Ok(id.to_owned())
}

/// Of the Soloist in `directory`, which need not be running.
pub async fn version(directory: &Path) -> Result<String> {
    // "soloist 2.1.1.7 build …"
    let about = about(directory).await?;
    let version = about.split_whitespace().nth(1);
    version
        .map(str::to_owned)
        .with_context(|| format!("Soloist did not tell its version: {about:?}"))
}

/// When the Soloist in `directory` was built. It tells even once it expired.
pub async fn built(directory: &Path) -> Result<SystemTime> {
    // "soloist 2.1.1.7 build 1797962514 (20261222) …"
    let about = about(directory).await?;
    let mut words = about.split_whitespace().skip_while(|word| *word != "build");
    let seconds = words.nth(1).and_then(|seconds| seconds.parse().ok());
    seconds
        .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds)))
        .with_context(|| format!("Soloist did not tell when it was built: {about:?}"))
}

async fn about(directory: &Path) -> Result<String> {
    let output = program(directory)
        .arg("--version")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .context("asking Soloist for its version")?;
    if !output.status.success() {
        bail!("Soloist did not tell about itself ({})", output.status);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

async fn wait_for_port(process: &mut Child, port_file: &Path, directory: &Path) -> Result<u16> {
    loop {
        if let Some(status) = process.try_wait()? {
            return Err(why_stopped(status, &directory.join(LOG)));
        }
        if let Some(port) = read_port(port_file)? {
            return Ok(port);
        }
        sleep(PORT_POLL_INTERVAL).await;
    }
}

fn why_stopped(status: ExitStatus, log: &Path) -> anyhow::Error {
    reason(status, &fs::read(log).unwrap_or_default())
}

/// Soloist's last words say what is wrong.
fn reason(status: ExitStatus, said: &[u8]) -> anyhow::Error {
    if status.code() == Some(EXPIRED) {
        return Expired.into();
    }
    let said = String::from_utf8_lossy(said);
    match said.lines().rfind(|line| !line.trim().is_empty()) {
        Some(last) if last.contains(NO_KEY) => KeyMissing.into(),
        Some(last) => anyhow!("Soloist stopped: {last}"),
        None => anyhow!("Soloist stopped ({status})"),
    }
}

/// `None` until Soloist has written the file.
fn read_port(port_file: &Path) -> Result<Option<u16>> {
    match fs::read_to_string(port_file) {
        Ok(text) => Ok(text.trim().parse().ok()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("reading Soloist's port"),
    }
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn only_what_soloist_takes_is_a_key() {
        let read = |text: &str| ApiKey::read(text).map(|key| key.0);
        assert_eq!(read("abc-123_~!"), Some("abc-123_~!".into()));
        assert_eq!(read("  abc \n"), Some("abc".into()), "as it was copied");
        assert!(read(&"k".repeat(LONGEST_KEY)).is_some());
        let too_long = "k".repeat(LONGEST_KEY + 1);
        for odd in [
            "", " ", "\n", "a b", "a\nb", "a\0b", "nøgle", "🔑", &too_long,
        ] {
            assert_eq!(read(odd), None, "{odd:?}");
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::installation::tests::write_program;

    #[test]
    fn a_riddim_is_named_after_its_computer_and_known_by_that_name() {
        assert_eq!(named_after("Desk"), "Riddim (Desk)");
        assert_eq!(named_after("  desk.local\n"), "Riddim (desk.local)");
        assert_eq!(named_after("東京 (2)"), "Riddim (東京 (2))");
        assert_eq!(named_after("a\u{0}b\tc"), "Riddim (abc)");
        assert_eq!(named_after(""), "Riddim");
        assert_eq!(named_after(" \n"), "Riddim");
        let long = named_after(&"x".repeat(500));
        assert_eq!(
            long.chars().count(),
            "Riddim ()".len() + LONGEST_COMPUTER_NAME
        );

        for name in [
            "Riddim",
            "Riddim (Desk)",
            "Riddim (東京 (2))",
            long.as_str(),
        ] {
            assert!(is_riddim(name), "{name}");
        }
        for name in [
            "",
            "riddim",
            "Riddim's neighbour",
            "Riddim (",
            "My Riddim (Desk)",
            "Desk",
        ] {
            assert!(!is_riddim(name), "{name}");
        }
        assert!(is_riddim(&device_name()));
    }

    #[tokio::test]
    async fn the_version_is_read_from_the_program() {
        let name = format!("riddim-version-{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        fs::create_dir_all(&directory).unwrap();
        assert!(version(&directory).await.is_err(), "it is not set up");

        let program = directory.join(EXECUTABLE);
        let answers = |about: &str| {
            let script = format!("#!/bin/sh\n[ \"$1\" = --version ] && echo '{about}'\n");
            write_program(&program, &script);
        };
        answers("soloist 2.1.1.7 build 17 (x)");
        assert_eq!(version(&directory).await.unwrap(), "2.1.1.7");
        let time = UNIX_EPOCH + Duration::from_secs(17);
        assert_eq!(built(&directory).await.unwrap(), time);

        for odd in [
            "",
            "soloist 2.1.1.7",
            "soloist 2 build",
            "soloist 2 build -1",
            "x build æ",
        ] {
            answers(odd);
            assert!(built(&directory).await.is_err(), "{odd}");
        }
        answers(&format!("soloist 2 build {}", u64::MAX));
        assert!(built(&directory).await.is_err(), "it is no time");
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn the_key_is_handed_over_where_other_programs_cannot_see_it() {
        let name = format!("riddim-key-{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        fs::create_dir_all(&directory).unwrap();
        let program = directory.join(EXECUTABLE);
        let does = |script: &str| {
            let folder = directory.display();
            let script = format!("#!/bin/sh\ncd '{folder}'\n{script}\n");
            write_program(&program, &script);
        };
        let key = ApiKey::read("secret").unwrap();

        does("echo \"$@\" > arguments; cat > key");
        save_key(&directory, &key).await.unwrap();
        let written = |file: &str| fs::read_to_string(directory.join(file)).unwrap();
        assert_eq!(written("key"), "secret\n");
        let expected = format!("setup-api-key --data-dir {}/data\n", directory.display());
        assert_eq!(written("arguments"), expected);

        does("echo 'Error: the disk is full.' >&2; exit 1");
        let error = format!("{:#}", save_key(&directory, &key).await.unwrap_err());
        assert!(error.starts_with("The API key was not saved"), "{error}");
        assert!(error.ends_with("the disk is full."), "{error}");
        does("exit 10");
        let error = save_key(&directory, &key).await.unwrap_err();
        assert!(error.is::<Expired>());
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn its_device_is_known_once_it_has_run() {
        let name = format!("riddim-device-{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        fs::create_dir_all(directory.join("data")).unwrap();
        assert!(device_id(&directory).await.is_err(), "it has not run");

        let file = directory.join("data/.device_id");
        for blank in ["", " \r\n"] {
            fs::write(&file, blank).unwrap();
            assert!(device_id(&directory).await.is_err(), "{blank:?}");
        }
        fs::write(&file, "fa11c08d-cb8e\r\n").unwrap();
        assert_eq!(device_id(&directory).await.unwrap(), "fa11c08d-cb8e");
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn the_reason_it_stopped_is_told() {
        let name = format!("riddim-stopped-{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        fs::create_dir_all(directory.join("data")).unwrap();
        let program = directory.join(EXECUTABLE);
        let mut reasons = Vec::new();
        for script in [
            "echo first; echo 'Error: no key.' >&2; exit 1",
            "exit 3",
            "echo x; exit 10",
        ] {
            write_program(&program, &format!("#!/bin/sh\n{script}\n"));
            let started = Soloist::start(&directory, &Wanted::default(), None).await;
            reasons.push(started.err().unwrap());
        }
        assert_eq!(reasons[0].to_string(), "Soloist stopped: Error: no key.");
        assert!(reasons[1].to_string().contains('3'), "{}", reasons[1]);
        let expired: Vec<bool> = reasons
            .iter()
            .map(|reason| reason.is::<Expired>())
            .collect();
        assert_eq!(expired, [false, false, true]);
        fs::remove_dir_all(directory).unwrap();
    }
}
