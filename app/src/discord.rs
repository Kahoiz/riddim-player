//! Tells the Discord app on this computer what plays, which shows it as the
//! user's status. Other clients that listen at the same place work as well.
//! https://docs.discord.com/developers/topics/rpc

use std::{
    io,
    process::id,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, split},
    sync::{
        mpsc::{Receiver, Sender, channel},
        watch,
    },
    time::{sleep, timeout},
};

use crate::{covers::large_version, media_keys::COVER_ADDRESS, player::Playback};

/// Riddim, as Discord knows it. Not a secret.
const APPLICATION: &str = "1586421254527787061";
/// It listens at the first of these that is free.
const PLACES: u8 = 10;
const LOOKED_FOR_EVERY: Duration = Duration::from_secs(15);
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
/// Discord takes only a few changes in a row, and songs may be skipped fast.
const SETTLES_IN: Duration = Duration::from_secs(1);
/// A start that moved less is the same: the clock is never quite exact.
const SAME_START: Duration = Duration::from_secs(2);
/// Discord refuses shorter and longer texts.
const SHORTEST_TEXT: usize = 2;
const LONGEST_TEXT: usize = 128;
const LISTENING: u8 = 2;

const HANDSHAKE: u32 = 0;
const MESSAGE: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
const LONGEST_FRAME: u32 = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    title: String,
    artists: String,
    album: String,
    cover: Option<String>,
    /// Since 1970, as if it had played without a pause.
    started: Duration,
    duration: Duration,
}

impl Listening {
    /// `None` while Riddim is silent.
    pub fn to(playback: &Playback, now: SystemTime) -> Option<Self> {
        if !playback.clock.playing || !playback.is_here {
            return None;
        }
        let track = &playback.track;
        let since_1970 = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let cover = track.cover.as_ref().map(|small| {
            let id = large_version(small).unwrap_or_else(|| small.clone());
            format!("{COVER_ADDRESS}{id}")
        });
        Some(Self {
            title: track.title.clone(),
            artists: track.artists.clone(),
            album: track.album.clone(),
            cover,
            started: since_1970.saturating_sub(playback.clock.now()),
            duration: playback.duration(),
        })
    }

    fn is_same(&self, other: &Self) -> bool {
        let moved = self.started.abs_diff(other.started);
        let other = Self {
            started: self.started,
            ..other.clone()
        };
        moved < SAME_START && *self == other
    }

    fn activity(&self) -> Value {
        let mut activity = json!({
            "type": LISTENING,
            "timestamps": { "start": milliseconds(self.started) },
        });
        if !self.duration.is_zero() {
            activity["timestamps"]["end"] = milliseconds(self.started + self.duration).into();
        }
        for (name, text) in [("details", &self.title), ("state", &self.artists)] {
            if let Some(text) = fitting(text) {
                activity[name] = text.into();
            }
        }
        if let Some(cover) = &self.cover {
            activity["assets"] = json!({ "large_image": cover });
            if let Some(album) = fitting(&self.album) {
                activity["assets"]["large_text"] = album.into();
            }
        }
        activity
    }
}

fn milliseconds(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

fn fitting(text: &str) -> Option<String> {
    let mut text: String = text.trim().chars().take(LONGEST_TEXT).collect();
    let length = text.chars().count();
    if length == 0 {
        return None;
    }
    // Spaces at the end would not count.
    text.extend((length..SHORTEST_TEXT).map(|_| '\u{200b}'));
    Some(text)
}

pub fn tell(discord: &watch::Sender<Option<Listening>>, listening: Option<Listening>) {
    discord.send_if_modified(|told| {
        let is_same = match (&*told, &listening) {
            (Some(told), Some(listening)) => told.is_same(listening),
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            *told = listening;
        }
        !is_same
    });
}

/// Until the app closes. Connected only while there is something to show.
pub async fn keep_told(mut listening: watch::Receiver<Option<Listening>>) {
    while listening.wait_for(Option::is_some).await.is_ok() {
        if let Some(discord) = connect().await
            && let Err(error) = show(discord, &mut listening).await
        {
            log::warn!("Discord: {error:#}");
        }
        if listening.borrow().is_some() {
            sleep(LOOKED_FOR_EVERY).await;
        }
    }
}

#[cfg(windows)]
async fn connect() -> Option<impl AsyncRead + AsyncWrite> {
    use tokio::net::windows::named_pipe::ClientOptions;
    (0..PLACES).find_map(|place| {
        let name = format!(r"\\.\pipe\discord-ipc-{place}");
        found(ClientOptions::new().open(name))
    })
}

#[cfg(unix)]
async fn connect() -> Option<impl AsyncRead + AsyncWrite> {
    let directory = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .find_map(std::env::var_os)
        .unwrap_or_else(|| "/tmp".into());
    for place in 0..PLACES {
        let path = std::path::Path::new(&directory).join(format!("discord-ipc-{place}"));
        if let Some(discord) = found(tokio::net::UnixStream::connect(path).await) {
            return Some(discord);
        }
    }
    None
}

/// Most of the places are empty, and all of them without Discord.
fn found<Connection>(opened: io::Result<Connection>) -> Option<Connection> {
    opened
        .inspect_err(|error| log::debug!("no Discord here: {error}"))
        .ok()
}

/// Until there is nothing more to show.
async fn show(
    discord: impl AsyncRead + AsyncWrite,
    listening: &mut watch::Receiver<Option<Listening>>,
) -> Result<()> {
    let (mut reader, mut writer) = split(discord);
    let hello = json!({ "v": 1, "client_id": APPLICATION }).to_string();
    write(&mut writer, HANDSHAKE, hello.as_bytes()).await?;
    let (kind, answer) = timeout(ANSWERS_WITHIN, read(&mut reader))
        .await
        .context("it does not answer")??;
    ensure!(kind == MESSAGE, "it refuses: {}", text(&answer));

    let (sender, pings) = channel(1);
    tokio::select! {
        ended = hear(&mut reader, sender) => ended,
        ended = send_changes(&mut writer, listening, pings) => ended,
    }
}

/// Never stopped halfway through a frame, which would lose the rest of it.
async fn hear(reader: &mut (impl AsyncRead + Unpin), pings: Sender<Vec<u8>>) -> Result<()> {
    loop {
        let (kind, content) = read(reader).await?;
        match kind {
            PING => pings.send(content).await.context("answering a ping")?,
            CLOSE => bail!("it hung up: {}", text(&content)),
            _ => {
                let answer: Value = serde_json::from_slice(&content).unwrap_or_default();
                if answer["evt"] == "ERROR" {
                    log::warn!("Discord: {}", answer["data"]["message"]);
                }
            }
        }
    }
}

async fn send_changes(
    writer: &mut (impl AsyncWrite + Unpin),
    listening: &mut watch::Receiver<Option<Listening>>,
    mut pings: Receiver<Vec<u8>>,
) -> Result<()> {
    let mut count = 0_u64;
    loop {
        let shown = listening.borrow_and_update().clone();
        count += 1;
        let message = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": id(), "activity": shown.as_ref().map(Listening::activity) },
            "nonce": count.to_string(),
        });
        write(writer, MESSAGE, message.to_string().as_bytes()).await?;
        if shown.is_none() {
            return Ok(());
        }
        loop {
            tokio::select! {
                Some(ping) = pings.recv() => write(writer, PONG, &ping).await?,
                changed = listening.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    break;
                }
            }
        }
        sleep(SETTLES_IN).await;
    }
}

async fn write(writer: &mut (impl AsyncWrite + Unpin), kind: u32, content: &[u8]) -> Result<()> {
    let length = u32::try_from(content.len()).context("too much to tell")?;
    let mut frame = Vec::with_capacity(8 + content.len());
    frame.extend(kind.to_le_bytes());
    frame.extend(length.to_le_bytes());
    frame.extend(content);
    writer.write_all(&frame).await.context("telling it")?;
    writer.flush().await.context("telling it")
}

async fn read(reader: &mut (impl AsyncRead + Unpin)) -> Result<(u32, Vec<u8>)> {
    let kind = reader.read_u32_le().await.context("listening to it")?;
    let length = reader.read_u32_le().await.context("listening to it")?;
    ensure!(
        length <= LONGEST_FRAME,
        "it sent a frame of {length} bytes, which is too long"
    );
    let mut content = vec![0; length as usize];
    reader
        .read_exact(&mut content)
        .await
        .context("listening to it")?;
    Ok((kind, content))
}

fn text(content: &[u8]) -> String {
    String::from_utf8_lossy(content).into_owned()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tokio::io::{DuplexStream, duplex};

    use super::*;
    use crate::{model::Track, player::Clock};

    fn playback(title: &str, position: u64) -> Playback {
        Playback {
            track: Track {
                title: title.into(),
                artists: "Ella, Nina".into(),
                album: "Blue".into(),
                duration_ms: 200_000,
                cover: Some("ab67616d00004851387a".into()),
                ..Track::default()
            },
            list: None,
            clock: Clock {
                // Its time would go on while the test runs.
                playing: true,
                position: Duration::from_secs(position),
                at: Instant::now(),
                speed: 1.0,
            },
            volume: 50,
            is_here: true,
            quality: None,
            overlap: None,
        }
    }

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn listening(title: &str) -> Option<Listening> {
        Some(Listening {
            started: Duration::from_secs(900),
            ..Listening::to(&playback(title, 0), at(1000)).unwrap()
        })
    }

    async fn told(discord: &mut DuplexStream) -> Value {
        let (kind, content) = read(discord).await.unwrap();
        assert_eq!(kind, MESSAGE);
        let message: Value = serde_json::from_slice(&content).unwrap();
        assert_eq!(message["cmd"], "SET_ACTIVITY");
        message["args"]["activity"].clone()
    }

    #[test]
    fn the_application_is_known() {
        assert!((17..=20).contains(&APPLICATION.len()));
        assert!(APPLICATION.bytes().all(|it| it.is_ascii_digit()));
    }

    #[test]
    fn the_song_is_shown_with_its_cover_and_its_time() {
        let activity = listening("Song").unwrap().activity();
        let expected = json!({
            "type": 2,
            "details": "Song",
            "state": "Ella, Nina",
            "timestamps": { "start": 900_000, "end": 1_100_000 },
            "assets": {
                "large_image": "https://i.scdn.co/image/ab67616d00001e02387a",
                "large_text": "Blue",
            },
        });
        assert_eq!(activity, expected);
    }

    #[test]
    fn nothing_is_shown_in_a_pause_or_for_another_device() {
        let mut paused = playback("Song", 0);
        paused.clock.playing = false;
        assert_eq!(Listening::to(&paused, at(1000)), None);
        let mut elsewhere = playback("Song", 0);
        elsewhere.is_here = false;
        assert_eq!(Listening::to(&elsewhere, at(1000)), None);
    }

    #[test]
    fn texts_are_as_long_as_discord_wants_them() {
        assert_eq!(fitting(" "), None);
        assert_eq!(fitting("7").unwrap().chars().count(), SHORTEST_TEXT);
        assert_eq!(fitting("Blå").unwrap(), "Blå");
        assert_eq!(fitting(&"å".repeat(500)).unwrap(), "å".repeat(128));
    }

    #[test]
    fn only_another_song_or_place_in_it_is_told() {
        let (sender, mut changes) = watch::channel(None);
        let mut is_told = |title, position, now| {
            tell(&sender, Listening::to(&playback(title, position), at(now)));
            let is_told = changes.has_changed().unwrap();
            changes.mark_unchanged();
            is_told
        };
        assert!(is_told("One", 10, 1010));
        assert!(!is_told("One", 20, 1020), "it only played on");
        assert!(!is_told("One", 30, 1031), "nearly exact");
        assert!(is_told("One", 90, 1031), "skipped ahead");
        assert!(is_told("Two", 90, 1031));
    }

    #[tokio::test(start_paused = true)]
    async fn discord_is_told_until_the_music_stops() {
        let (sender, mut changes) = watch::channel(listening("One"));
        let (here, mut discord) = duplex(10_000);
        let showing = tokio::spawn(async move { show(here, &mut changes).await });

        let (kind, hello) = read(&mut discord).await.unwrap();
        assert_eq!(kind, HANDSHAKE);
        let hello: Value = serde_json::from_slice(&hello).unwrap();
        assert_eq!(hello, json!({ "v": 1, "client_id": APPLICATION }));
        let ready = br#"{"evt":"READY"}"#;
        write(&mut discord, MESSAGE, ready).await.unwrap();
        assert_eq!(told(&mut discord).await["details"], "One");

        write(&mut discord, PING, b"{}").await.unwrap();
        assert_eq!(read(&mut discord).await.unwrap(), (PONG, b"{}".to_vec()));

        for title in ["Two", "Three", "Four"] {
            sender.send_replace(listening(title));
            tokio::task::yield_now().await;
        }
        assert_eq!(told(&mut discord).await["details"], "Four", "not all");

        sender.send_replace(None);
        assert_eq!(told(&mut discord).await, Value::Null);
        showing.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_refusal_and_nonsense_end_it() {
        for (kind, length, content) in [
            (CLOSE, 2, "{}"),
            (MESSAGE, u32::MAX, ""),
            (MESSAGE, 5, "cut"),
        ] {
            let (_sender, mut changes) = watch::channel(listening("One"));
            let (here, mut discord) = duplex(10_000);
            discord.write_u32_le(kind).await.unwrap();
            discord.write_u32_le(length).await.unwrap();
            discord.write_all(content.as_bytes()).await.unwrap();
            discord.shutdown().await.unwrap();
            assert!(show(here, &mut changes).await.is_err());
        }
    }
}
