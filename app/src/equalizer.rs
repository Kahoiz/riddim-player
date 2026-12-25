//! An equalizer for Soloist, which has none. Riddim hears what Soloist plays,
//! and plays the changed sound instead.

#[cfg_attr(windows, path = "equalizer/on_windows.rs")]
#[cfg_attr(target_os = "macos", path = "equalizer/on_mac.rs")]
mod system;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context, Result};
/// Whether this computer can have one.
pub use system::is_offered;

use self::system::Source;
use crate::{process_group::ProcessGroup, sound::Sound, tone::Tone};

const RETRY_DELAY: Duration = Duration::from_secs(5);

/// Dropping it gives Soloist its own sound back.
pub struct Equalizer {
    tones: Option<Sender<Tone>>,
    thread: Option<JoinHandle<()>>,
    hears_nothing: Arc<AtomicBool>,
}

impl Equalizer {
    /// For the program `process` and those it started, which are in `group`.
    pub fn start(
        process: u32,
        group: Arc<ProcessGroup>,
        sound: &Sound,
        tone: Tone,
    ) -> Result<Self> {
        let source = Source::new(process, group, sound);
        let (tones, told) = channel();
        let hears_nothing = Arc::new(AtomicBool::new(false));
        let mut wish = Wish {
            told,
            tone,
            // Nobody else can play or hear anything then.
            is_possible: !sound.exclusive && is_offered(),
            is_over: false,
            hears_nothing: hears_nothing.clone(),
        };
        let thread = thread::Builder::new()
            .name("equalizer".into())
            .spawn(move || source.follow(&mut wish))
            .context("starting the equalizer")?;
        Ok(Self {
            tones: Some(tones),
            thread: Some(thread),
            hears_nothing,
        })
    }

    pub fn set(&self, tone: Tone) {
        // It only stops listening when it is dropped, or has crashed.
        if self.tones.as_ref().is_none_or(|it| it.send(tone).is_err()) {
            log::error!("the equalizer has stopped");
        }
    }

    /// Though it listens. That is normal while nothing plays.
    pub fn hears_nothing(&self) -> bool {
        self.hears_nothing.load(Ordering::Relaxed)
    }
}

impl Drop for Equalizer {
    fn drop(&mut self) {
        self.tones = None;
        if self.thread.take().is_some_and(|it| it.join().is_err()) {
            log::error!("the equalizer crashed");
        }
    }
}

/// What is wanted of it.
struct Wish {
    told: Receiver<Tone>,
    tone: Tone,
    is_possible: bool,
    is_over: bool,
    #[cfg_attr(windows, expect(dead_code, reason = "Windows needs no permission"))]
    hears_nothing: Arc<AtomicBool>,
}

impl Wish {
    /// Whether anything changed.
    fn changes_within(&mut self, time: Duration) -> bool {
        match self.told.recv_timeout(time) {
            Ok(tone) => self.tone = self.told.try_iter().last().unwrap_or(tone),
            Err(RecvTimeoutError::Timeout) => return false,
            Err(RecvTimeoutError::Disconnected) => self.is_over = true,
        }
        true
    }

    fn is_needed(&self) -> bool {
        self.is_possible && !self.is_over && !self.tone.is_flat()
    }
}
