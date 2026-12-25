//! Checks what a librespot session can do for this account without the Web API:
//! library, search, time to first sound, and memory use.

mod library;
mod playback;

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use librespot_core::{
    Session, SessionConfig, SpotifyUri, authentication::Credentials, cache::Cache,
};
use librespot_metadata::{Metadata, Track};
use librespot_oauth::OAuthClientBuilder;

use playback::TimedPlayer;

const REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
const AUDIO_CACHE_BYTES: u64 = 1024 * 1024 * 1024;
const SEARCH_QUERY: &str = "daft punk";
const COLD_PLAYS: usize = 3;
/// Long enough for Spotify to forgive a burst of audio key requests.
const COLD_PLAY_GAP: Duration = Duration::from_secs(10);
const PRELOADED_PLAYS: usize = 2;
const SONGS_NEEDED: usize = COLD_PLAYS + PRELOADED_PLAYS;
const PRELOAD_TIME: Duration = Duration::from_secs(5);

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let session = connect().await?;
    report_memory("connected")?;

    let started = Instant::now();
    let bytes = library::playlist_list_bytes(&session).await?;
    println!("playlist list: {bytes} bytes in {:?}", started.elapsed());

    let started = Instant::now();
    let saved = library::saved_uris(&session).await?;
    let songs = track_uris(&saved);
    println!(
        "saved library: {} items, {} of them songs, in {:?}",
        saved.len(),
        songs.len(),
        started.elapsed()
    );
    report_memory("library loaded")?;

    let started = Instant::now();
    match library::search_uris(&session, SEARCH_QUERY).await {
        Ok(found) => {
            println!("search: {} results in {:?}", found.len(), started.elapsed());
            for track in track_uris(&found).iter().take(3) {
                println!("  {}", Track::get(&session, track).await?.name);
            }
        }
        Err(error) => println!("search: FAILED: {error:#}"),
    }

    measure_playback(session, &songs).await
}

async fn measure_playback(session: Session, songs: &[SpotifyUri]) -> Result<()> {
    if songs.len() < SONGS_NEEDED {
        bail!("needs {SONGS_NEEDED} liked songs, found {}", songs.len());
    }
    let (cold, preloaded) = songs[..SONGS_NEEDED].split_at(COLD_PLAYS);
    let mut player = TimedPlayer::new(session);

    let mut refused = 0;
    for track in cold {
        match player.play(track).await {
            Ok(delay) => println!("cold play: {delay:?}"),
            Err(error) => {
                println!("cold play: FAILED: {error:#}");
                refused += 1;
            }
        }
        tokio::time::sleep(COLD_PLAY_GAP).await;
    }
    if refused == COLD_PLAYS {
        bail!("none of {COLD_PLAYS} different songs could play");
    }
    for track in preloaded {
        player.preload(track);
        tokio::time::sleep(PRELOAD_TIME).await;
        println!("preloaded play: {:?}", player.play(track).await?);
    }
    report_memory("playing")?;

    let last = &preloaded[PRELOADED_PLAYS - 1];
    player.fast_forward_to_end(last).await?;
    println!("cached play: {:?}", player.play(last).await?);
    report_memory("after a full song")
}

async fn connect() -> Result<Session> {
    let state = state_directory()?;
    let cache = Cache::new(
        Some(state.clone()),
        None,
        Some(state.join("audio")),
        Some(AUDIO_CACHE_BYTES),
    )?;
    let credentials = match cache.credentials() {
        Some(credentials) => credentials,
        None => sign_in().await?,
    };

    let started = Instant::now();
    let session = Session::new(SessionConfig::default(), Some(cache));
    session
        .connect(credentials, true)
        .await
        .context("connecting to Spotify")?;
    println!("connected in {:?}", started.elapsed());
    Ok(session)
}

async fn sign_in() -> Result<Credentials> {
    let client_id = SessionConfig::default().client_id;
    let token = OAuthClientBuilder::new(&client_id, REDIRECT_URI, vec!["streaming"])
        .with_custom_message("Signed in. You can close this tab.")
        .build()?
        .get_access_token_async()
        .await
        .context("signing in")?;
    Ok(Credentials::with_access_token(token.access_token))
}

/// Holds the saved sign-in, so only this user may read it.
fn state_directory() -> Result<PathBuf> {
    let home = env::var("HOME").context("HOME is not set")?;
    let directory = PathBuf::from(home).join(".local/state/music-player-prototype");
    fs::create_dir_all(&directory).with_context(|| format!("creating {}", directory.display()))?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    Ok(directory)
}

fn track_uris(uris: &[String]) -> Vec<SpotifyUri> {
    uris.iter()
        .filter_map(|uri| SpotifyUri::from_uri(uri).ok())
        .filter(|uri| matches!(uri, SpotifyUri::Track { .. }))
        .collect()
}

fn report_memory(stage: &str) -> Result<()> {
    let status = fs::read_to_string("/proc/self/status")?;
    let resident = resident_kib(&status).context("/proc/self/status has no VmRSS")?;
    println!("memory, {stage}: {:.1} MiB", resident as f64 / 1024.0);
    Ok(())
}

fn resident_kib(status: &str) -> Option<u64> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .trim()
        .strip_suffix(" kB")?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_memory_comes_from_the_rss_line() {
        let status = "Name:\tprototype\nVmPeak:\t  900 kB\nVmRSS:\t   20480 kB\n";
        assert_eq!(resident_kib(status), Some(20480));
    }

    #[test]
    fn missing_or_malformed_resident_memory_is_none() {
        assert_eq!(resident_kib(""), None);
        assert_eq!(resident_kib("VmRSS:\tlots kB"), None);
    }

    #[test]
    fn only_valid_songs_are_playable() {
        let uris = [
            "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
            "spotify:album:6N9PS4QXF1D0OWPk0Sxtb4",
            "spotify:track:short",
            "",
        ]
        .map(String::from);
        assert_eq!(track_uris(&uris).len(), 1);
    }
}
