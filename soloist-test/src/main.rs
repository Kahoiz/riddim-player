//! Measures Soloist's memory, time from play command to audible sound, and the
//! silence between songs when we queue them compared with an album playing alone.

mod meter;
mod soloist;

use std::{
    env,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::time::sleep;

use meter::{Meter, first_sound, longest_silence};
use soloist::{DEVICE_NAME, Soloist};

const PAIRING_TIMEOUT: Duration = Duration::from_secs(600);
const EVENT_TIMEOUT: Duration = Duration::from_secs(20);
const LISTEN_TIME: Duration = Duration::from_secs(4);
const QUIET_TIME: Duration = Duration::from_secs(1);
const TIME_BEFORE_END: Duration = Duration::from_secs(9);
const CHANGE_MARGIN: Duration = Duration::from_secs(3);

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let Some((album, songs)) = arguments.split_first() else {
        bail!("usage: soloist-test ALBUM_URI SONG_URI...");
    };
    let executable = env::current_exe()?;
    let directory = executable.parent().context("the test has no folder")?;

    let meter = Meter::start();
    let mut soloist = Soloist::start(directory).await?;
    sign_in(&mut soloist).await?;
    soloist.send(json!({"command": "activate"})).await?;
    sleep(QUIET_TIME).await;
    report_memory(&soloist, "signed in, idle")?;

    for song in songs {
        play_and_time(&mut soloist, &meter, song).await?;
    }
    report_memory(&soloist, "playing")?;

    let (first, second) = time_album_change(&mut soloist, &meter, album).await?;
    time_queued_change(&mut soloist, &meter, &first, &second).await?;
    report_memory(&soloist, "after all songs")?;

    soloist.send(json!({"command": "pause"})).await?;
    sleep(QUIET_TIME).await;
    Ok(())
}

async fn sign_in(soloist: &mut Soloist) -> Result<()> {
    soloist.send(json!({"command": "get_auth_state"})).await?;
    let (state, _) = soloist
        .wait_for("the sign-in state", EVENT_TIMEOUT, is_auth_state)
        .await?;
    if state["logged_in"] == true {
        return Ok(());
    }
    println!("In Spotify, open the device list and choose \"{DEVICE_NAME}\".");
    soloist
        .wait_for("pairing", PAIRING_TIMEOUT, |event| {
            is_auth_state(event) && event["logged_in"] == true
        })
        .await?;
    println!("paired");
    Ok(())
}

async fn play_and_time(soloist: &mut Soloist, meter: &Meter, uri: &str) -> Result<Value> {
    soloist.send(json!({"command": "pause"})).await?;
    sleep(QUIET_TIME).await;
    let now = Instant::now();
    if first_sound(&meter.between(now - QUIET_TIME / 2, now)).is_some() {
        bail!("something else is making sound; pause it and run the test again");
    }

    let previous = current_song(soloist).await?;
    let pressed = Instant::now();
    soloist.send(json!({"command": "play", "uri": uri})).await?;
    let (state, playing) = wait_for_other_song(soloist, &previous).await?;
    sleep(LISTEN_TIME).await;

    let heard = first_sound(&meter.between(pressed, Instant::now()))
        .context("Soloist says it is playing, but nothing was audible")?;
    println!(
        "play {}: Soloist playing after {:?}, audible after {:?}",
        song_name(&state),
        playing - pressed,
        heard - pressed
    );
    Ok(state)
}

/// Lets an album move from its first song to its second by itself.
async fn time_album_change(
    soloist: &mut Soloist,
    meter: &Meter,
    album: &str,
) -> Result<(String, String)> {
    let state = play_and_time(soloist, meter, album).await?;
    let first = song_uri(&state)?;
    seek_near_end(soloist, &state).await?;
    let second = report_silence_at_change(soloist, meter, &first, "album by itself").await?;
    Ok((first, second))
}

/// Plays the same two songs, handing over the second one just before it is due.
async fn time_queued_change(
    soloist: &mut Soloist,
    meter: &Meter,
    first: &str,
    second: &str,
) -> Result<()> {
    let state = play_and_time(soloist, meter, first).await?;
    seek_near_end(soloist, &state).await?;
    soloist
        .send(json!({"command": "add_to_queue", "uri": second}))
        .await?;
    let played = report_silence_at_change(soloist, meter, first, "queued by us").await?;
    if played != second {
        println!("  but Soloist played {played} instead of {second}");
    }
    Ok(())
}

async fn seek_near_end(soloist: &mut Soloist, state: &Value) -> Result<()> {
    let duration = state["item"]["decorations"]["playback"]["duration_ms"]
        .as_u64()
        .with_context(|| format!("no duration for {}", song_name(state)))?;
    let position = duration.saturating_sub(TIME_BEFORE_END.as_millis() as u64);
    soloist
        .send(json!({"command": "seek", "position_ms": position}))
        .await
}

async fn report_silence_at_change(
    soloist: &mut Soloist,
    meter: &Meter,
    from: &str,
    label: &str,
) -> Result<String> {
    let (state, changed) = wait_for_other_song(soloist, from).await?;
    sleep(CHANGE_MARGIN).await;
    let silence = longest_silence(&meter.between(changed - CHANGE_MARGIN, changed + CHANGE_MARGIN));
    println!("song change, {label}: longest silence {silence:?}");
    song_uri(&state)
}

async fn current_song(soloist: &mut Soloist) -> Result<String> {
    soloist.send(json!({"command": "get_state"})).await?;
    let (state, _) = soloist
        .wait_for("the playback state", EVENT_TIMEOUT, |event| {
            event["type"] == "playback_state"
        })
        .await?;
    Ok(state["item"]["uri"].as_str().unwrap_or_default().to_owned())
}

/// Spotify may play another release of a requested song, so this looks for a
/// change of song rather than for the requested URI.
async fn wait_for_other_song(soloist: &mut Soloist, previous: &str) -> Result<(Value, Instant)> {
    soloist
        .wait_for("the next song", EVENT_TIMEOUT, |event| {
            is_playing_other_song(event, previous)
        })
        .await
}

fn is_playing_other_song(event: &Value, previous: &str) -> bool {
    event["type"] == "playback_state"
        && event["status"] == "playing"
        && event["item"]["uri"]
            .as_str()
            .is_some_and(|uri| uri != previous)
}

fn is_auth_state(event: &Value) -> bool {
    event["type"] == "auth_state"
}

fn song_uri(state: &Value) -> Result<String> {
    let uri = state["item"]["uri"]
        .as_str()
        .context("no song is playing")?;
    Ok(uri.to_owned())
}

fn song_name(state: &Value) -> &str {
    state["item"]["decorations"]["identity"]["name"]
        .as_str()
        .unwrap_or("(unnamed)")
}

fn report_memory(soloist: &Soloist, stage: &str) -> Result<()> {
    let memory = soloist.memory()?;
    println!(
        "Soloist memory, {stage}: {:.1} MiB working set, {:.1} MiB private",
        memory.working_set_mib, memory.private_mib
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(status: &str, uri: Value) -> Value {
        json!({"type": "playback_state", "status": status, "item": {"uri": uri}})
    }

    #[test]
    fn only_a_different_playing_song_counts_as_the_next_song() {
        assert!(is_playing_other_song(&state("playing", json!("b")), "a"));
        assert!(!is_playing_other_song(&state("playing", json!("a")), "a"));
        assert!(!is_playing_other_song(&state("buffering", json!("b")), "a"));
        assert!(!is_playing_other_song(&state("playing", Value::Null), "a"));
        assert!(!is_playing_other_song(&json!({"type": "auth_state"}), "a"));
    }

    #[test]
    fn missing_song_details_do_not_panic() {
        assert_eq!(song_name(&json!({})), "(unnamed)");
        assert!(song_uri(&json!({"item": null})).is_err());
    }
}
