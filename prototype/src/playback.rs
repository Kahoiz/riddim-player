//! Times how long a song takes from the play command to its first sound.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use librespot_core::{Session, SpotifyUri};
use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE,
    audio_backend::{Sink, SinkResult},
    config::{Bitrate, PlayerConfig},
    convert::Converter,
    decoder::AudioPacket,
    mixer::NoOpVolume,
    player::{Player, PlayerEvent, PlayerEventChannel},
};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::timeout,
};

const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Takes audio at real-time speed and reports each packet instead of playing it.
struct TimingSink {
    writes: UnboundedSender<Instant>,
    fast_forward: Arc<AtomicBool>,
}

impl Sink for TimingSink {
    fn write(&mut self, packet: AudioPacket, _: &mut Converter) -> SinkResult<()> {
        // A closed channel means the measurement is over.
        let _ = self.writes.send(Instant::now());
        if let AudioPacket::Samples(samples) = packet
            && !self.fast_forward.load(Ordering::Relaxed)
        {
            let frames = samples.len() as f64 / f64::from(NUM_CHANNELS);
            thread::sleep(Duration::from_secs_f64(frames / f64::from(SAMPLE_RATE)));
        }
        Ok(())
    }
}

pub struct TimedPlayer {
    player: Arc<Player>,
    events: PlayerEventChannel,
    writes: UnboundedReceiver<Instant>,
    fast_forward: Arc<AtomicBool>,
}

impl TimedPlayer {
    pub fn new(session: Session) -> Self {
        let (sender, writes) = unbounded_channel();
        let fast_forward = Arc::new(AtomicBool::new(false));
        let sink_fast_forward = fast_forward.clone();
        let config = PlayerConfig {
            bitrate: Bitrate::Bitrate320,
            ..PlayerConfig::default()
        };
        let player = Player::new(config, session, Box::new(NoOpVolume), move || {
            Box::new(TimingSink {
                writes: sender,
                fast_forward: sink_fast_forward,
            })
        });
        let events = player.get_player_event_channel();
        Self {
            player,
            events,
            writes,
            fast_forward,
        }
    }

    pub fn preload(&self, track: &SpotifyUri) {
        self.player.preload(track.clone());
    }

    /// Plays `track` and returns the time until its first audio packet.
    pub async fn play(&mut self, track: &SpotifyUri) -> Result<Duration> {
        let pressed = Instant::now();
        self.player.load(track.clone(), true, 0);
        match timeout(START_TIMEOUT, self.first_sound(track)).await {
            Ok(first_sound) => Ok(first_sound?.duration_since(pressed)),
            Err(_) => bail!("{track} made no sound within {START_TIMEOUT:?}"),
        }
    }

    async fn first_sound(&mut self, track: &SpotifyUri) -> Result<Instant> {
        while let Some(event) = self.events.recv().await {
            match event {
                PlayerEvent::Playing { track_id, .. } if track_id == *track => {
                    // Packets queued before this event may belong to the previous song.
                    while self.writes.try_recv().is_ok() {}
                    if let Some(first_sound) = self.writes.recv().await {
                        return Ok(first_sound);
                    }
                }
                PlayerEvent::Unavailable { track_id, .. } if track_id == *track => {
                    bail!("Spotify did not let {track} play (see the log for an audio key error)")
                }
                _ => {}
            }
        }
        bail!("the player stopped")
    }

    /// Runs the current song to its end as fast as it downloads, which caches it.
    pub async fn fast_forward_to_end(&mut self, track: &SpotifyUri) -> Result<()> {
        self.fast_forward.store(true, Ordering::Relaxed);
        let ended = timeout(START_TIMEOUT, self.end_of(track)).await;
        self.fast_forward.store(false, Ordering::Relaxed);
        match ended {
            Ok(result) => result,
            Err(_) => bail!("{track} did not finish within {START_TIMEOUT:?}"),
        }
    }

    async fn end_of(&mut self, track: &SpotifyUri) -> Result<()> {
        while let Some(event) = self.events.recv().await {
            if matches!(event, PlayerEvent::EndOfTrack { track_id, .. } if track_id == *track) {
                return Ok(());
            }
        }
        bail!("the player stopped")
    }
}
