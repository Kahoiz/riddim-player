//! The media keys, and the song shown in the system's own media popup.

use std::ffi::c_void;

use anyhow::{Context, Result, bail};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::player::{Command, Playback};

pub const COVER_ADDRESS: &str = "https://i.scdn.co/image/";

pub struct MediaKeys {
    controls: MediaControls,
    shown_song: Option<String>,
}

impl MediaKeys {
    /// `window` is needed on Windows only.
    pub fn attach(window: Option<*mut c_void>, player: &UnboundedSender<Command>) -> Result<Self> {
        if cfg!(windows) && window.is_none() {
            bail!("the media keys need a window");
        }
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "Riddim",
            dbus_name: "riddim",
            hwnd: window,
        })
        .context("connecting to the media keys")?;
        // The player runs until every full sender is gone, so this one is weak.
        let player = player.downgrade();
        controls
            .attach(move |event| {
                if let (Some(command), Some(player)) = (command(event), player.upgrade()) {
                    // Fails only while the app closes.
                    let _ = player.send(command);
                }
            })
            .context("listening to the media keys")?;
        Ok(Self {
            controls,
            shown_song: None,
        })
    }

    pub fn show(&mut self, playback: &Playback) -> Result<()> {
        // macOS only frees what an update leaves behind when a pool around it
        // ends, and the player's thread has none of its own.
        #[cfg(target_os = "macos")]
        return objc2::rc::autoreleasepool(|_| self.update(playback));
        #[cfg(not(target_os = "macos"))]
        self.update(playback)
    }

    fn update(&mut self, playback: &Playback) -> Result<()> {
        let track = &playback.track;
        if self.shown_song.as_ref() != Some(&track.uri) {
            let cover = track
                .cover
                .as_ref()
                .map(|id| format!("{COVER_ADDRESS}{id}"));
            self.controls
                .set_metadata(MediaMetadata {
                    title: Some(&track.title),
                    album: Some(&track.album),
                    artist: Some(&track.artists),
                    cover_url: cover.as_deref(),
                    duration: Some(playback.duration()),
                })
                .context("showing the song in the media popup")?;
            self.shown_song = Some(track.uri.clone());
        }
        let progress = Some(MediaPosition(playback.clock.now()));
        self.controls
            .set_playback(if playback.clock.playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            })
            .context("updating the media popup")
    }
}

fn command(event: MediaControlEvent) -> Option<Command> {
    match event {
        MediaControlEvent::Play => Some(Command::Resume),
        MediaControlEvent::Pause | MediaControlEvent::Stop => Some(Command::Pause),
        MediaControlEvent::Toggle => Some(Command::Toggle),
        MediaControlEvent::Next => Some(Command::Next),
        MediaControlEvent::Previous => Some(Command::Previous),
        MediaControlEvent::SetPosition(position) => Some(Command::Seek(position.0)),
        _ => None,
    }
}
