//! Watches the level of the default sound output, so sound is measured where it
//! leaves the computer rather than where a player says it started.

use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use windows::Win32::{
    Media::Audio::{
        Endpoints::IAudioMeterInformation, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
        eRender,
    },
    System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
};

const POLL_INTERVAL: Duration = Duration::from_millis(5);
const AUDIBLE_PEAK: f32 = 0.0001;

#[derive(Clone, Copy)]
pub struct Sample {
    pub at: Instant,
    pub audible: bool,
}

#[derive(Clone, Default)]
pub struct Meter {
    samples: Arc<Mutex<Vec<Sample>>>,
}

impl Meter {
    pub fn start() -> Self {
        let meter = Self::default();
        let recorder = meter.clone();
        thread::spawn(move || {
            if let Err(error) = recorder.record() {
                eprintln!("the sound meter stopped: {error:#}");
            }
        });
        meter
    }

    fn record(&self) -> Result<()> {
        let output = default_output_meter()?;
        loop {
            // SAFETY: `output` is a live COM interface used on the thread that made it.
            let peak = unsafe { output.GetPeakValue() }.context("reading the sound level")?;
            self.samples
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Sample {
                    at: Instant::now(),
                    audible: peak > AUDIBLE_PEAK,
                });
            thread::sleep(POLL_INTERVAL);
        }
    }

    pub fn between(&self, from: Instant, to: Instant) -> Vec<Sample> {
        self.samples
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|sample| (from..=to).contains(&sample.at))
            .copied()
            .collect()
    }
}

fn default_output_meter() -> Result<IAudioMeterInformation> {
    // SAFETY: COM is initialised on this thread before any other COM call, and
    // the returned interface stays on this thread.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .context("starting COM")?;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .context("listing sound outputs")?;
        devices
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .context("finding the default sound output")?
            .Activate(CLSCTX_ALL, None)
            .context("opening the sound meter")
    }
}

pub fn first_sound(samples: &[Sample]) -> Option<Instant> {
    samples
        .iter()
        .find(|sample| sample.audible)
        .map(|sample| sample.at)
}

pub fn longest_silence(samples: &[Sample]) -> Duration {
    samples
        .chunk_by(|a, b| a.audible == b.audible)
        .filter(|run| !run[0].audible)
        .map(|run| run[run.len() - 1].at - run[0].at)
        .max()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(levels: &[bool]) -> Vec<Sample> {
        let start = Instant::now();
        levels
            .iter()
            .zip(0..)
            .map(|(&audible, index)| Sample {
                at: start + POLL_INTERVAL * index,
                audible,
            })
            .collect()
    }

    #[test]
    fn first_sound_skips_leading_silence() {
        let samples = samples(&[false, false, true, false]);
        assert_eq!(first_sound(&samples), Some(samples[2].at));
    }

    #[test]
    fn nothing_audible_has_no_first_sound() {
        assert_eq!(first_sound(&samples(&[false, false])), None);
        assert_eq!(first_sound(&[]), None);
    }

    #[test]
    fn longest_silence_picks_the_longest_run() {
        let samples = samples(&[true, false, false, true, false, false, false, false, true]);
        assert_eq!(longest_silence(&samples), POLL_INTERVAL * 3);
    }

    #[test]
    fn constant_sound_has_no_silence() {
        assert_eq!(longest_silence(&samples(&[true, true])), Duration::ZERO);
        assert_eq!(longest_silence(&[]), Duration::ZERO);
    }
}
