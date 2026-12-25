//! The equalizer: how much louder or quieter each part of the sound is to be,
//! and the sums that do it. https://www.w3.org/TR/audio-eq-cookbook/

use std::f64::consts::{LN_2, TAU};

use serde::{Deserialize, Serialize};

/// In Hz, each an octave above the one before.
pub const BANDS: [f64; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
/// In decibels.
pub const MOST: i8 = 12;

/// What each is based on is above it, rounded to whole decibels.
pub const PRESETS: [(Tone, &str); 8] = [
    (Tone::new([0; 10]), "Flat"),
    // The curve of Brüel & Kjær for hi-fi in a room, around 1 kHz: level up to
    // 160 Hz, then slowly down by 6 dB until 20 kHz.
    // https://archimago.blogspot.com/2026/07/room-target-curves-then-now-and-options.html
    (Tone::new([2, 2, 2, 2, 1, 0, -1, -2, -3, -3]), "Audiophile"),
    // The 4 to 6 dB more that listeners who like bass chose in the studies of
    // Harman, below their 105 Hz.
    // https://acousticstoday.org/wp-content/uploads/2022/03/The-Perception-and-Measurement-of-Headphone-Sound-Quality-What-Do-Listeners-Prefer-Sean-E.-Olive.pdf
    (Tone::new([6, 5, 2, 0, 0, 0, 0, 0, 0, 0]), "Bass"),
    // Less mud at 200 to 500 Hz, and more presence at 1 to 4 kHz.
    // https://audient.com/tutorial/how-to-eq-vocals/
    (Tone::new([0, 0, 0, -3, -2, 1, 3, 3, 1, 0]), "Voice"),
    // The treble booster of eqMac, half as strong.
    // https://github.com/bitgapp/eqMac
    (Tone::new([0, 0, 0, 0, 0, 1, 3, 4, 4, 6]), "Treble"),
    // The soft rock preset of Android, which has five bands.
    // https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libeffects/lvm/wrapper/Bundle/EffectBundle.h
    (Tone::new([5, 5, 4, 3, 1, -1, 1, 3, 4, 5]), "Rock"),
    // Set by hand in Spotify's equalizer: 6 dB more at 60 Hz and at 15 kHz, and
    // nothing from 150 Hz to 2.4 kHz.
    (Tone::new([6, 6, 1, 0, 0, 0, 0, 1, 4, 6]), "Smile"),
    // What the ear loses when it is 10 dB quieter: the contours of ISO 226:2003
    // for 80 and 70 phon.
    (Tone::new([5, 4, 3, 2, 1, 0, 0, 0, 0, 2]), "Low volume"),
];

/// In decibels for each band, and 0 for how the song was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Tone {
    pub bands: [i8; BANDS.len()],
}

impl Tone {
    const fn new(bands: [i8; BANDS.len()]) -> Self {
        Self { bands }
    }

    pub fn is_flat(self) -> bool {
        self == Self::default()
    }
}

/// How much of the bass and the treble there was in each band, when those were
/// all there was to choose.
const BASS: [f32; BANDS.len()] = [1.0, 0.91, 0.46, 0.06, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const TREBLE: [f32; BANDS.len()] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.01, 0.17, 0.77, 1.0];

#[derive(Default, Deserialize)]
#[serde(default)]
struct Saved {
    bands: Option<[i8; BANDS.len()]>,
    bass: i8,
    treble: i8,
}

impl From<Saved> for Tone {
    fn from(saved: Saved) -> Self {
        let of_both = |band: usize| {
            let bass = BASS[band] * f32::from(saved.bass);
            let treble = TREBLE[band] * f32::from(saved.treble);
            (bass + treble).round() as i8
        };
        let bands = saved.bands.unwrap_or_else(|| std::array::from_fn(of_both));
        Self::new(bands.map(|decibels| decibels.clamp(-MOST, MOST)))
    }
}

/// What all bands together do to the sound.
pub struct Curve {
    peaks: [Peak; BANDS.len()],
    /// Of the samples, each second.
    rate: f64,
}

impl Curve {
    #[cfg(any(windows, target_os = "macos", test))]
    pub fn new(tone: Tone, rate: f64) -> Self {
        Self::through(tone.bands.map(f64::from), rate)
    }

    /// `wanted` is in decibels for each band. Every band also changes the ones
    /// beside it. So each is made as strong as it takes for all of them together
    /// to be what is wanted.
    pub fn through(wanted: [f64; BANDS.len()], rate: f64) -> Self {
        let mut strengths = wanted;
        let mut curve = Self::of(strengths, rate);
        for _ in 0..ROUNDS {
            for (band, strength) in strengths.iter_mut().enumerate() {
                *strength += wanted[band] - curve.decibels_at(BANDS[band]);
            }
            curve = Self::of(strengths, rate);
        }
        curve
    }

    fn of(strengths: [f64; BANDS.len()], rate: f64) -> Self {
        let peak = |band: usize| Peak::new(BANDS[band] / rate, strengths[band]);
        Self {
            peaks: std::array::from_fn(peak),
            rate,
        }
    }

    pub fn decibels_at(&self, frequency: f64) -> f64 {
        let share = frequency / self.rate;
        self.peaks.iter().map(|peak| peak.decibels_at(share)).sum()
    }
}

/// Enough for a tenth of a decibel, also where the bands are far apart.
const ROUNDS: usize = 20;
/// In octaves, between the places where a band does half of what it does in its
/// middle.
const WIDTH: f64 = 1.0;
/// Of the rate of the samples. There is no sound above half of it.
const HIGHEST: f64 = 0.45;

/// Makes the sound around one frequency louder or quieter. All frequencies are
/// shares of the rate of the samples.
#[derive(Clone, Copy)]
struct Peak {
    now: [f64; 3],
    before: [f64; 2],
}

impl Peak {
    const NONE: Self = Self {
        now: [1.0, 0.0, 0.0],
        before: [0.0, 0.0],
    };

    fn new(frequency: f64, decibels: f64) -> Self {
        if frequency > HIGHEST {
            return Self::NONE;
        }
        let a = 10_f64.powf(decibels / 40.0);
        let angle = TAU * frequency;
        let (sin, cos) = angle.sin_cos();
        let width = sin * (LN_2 / 2.0 * WIDTH * angle / sin).sinh();
        let whole = 1.0 + width / a;
        let middle = -2.0 * cos / whole;
        Self {
            now: [(1.0 + width * a) / whole, middle, (1.0 - width * a) / whole],
            before: [middle, (1.0 - width / a) / whole],
        }
    }

    fn decibels_at(&self, frequency: f64) -> f64 {
        let [b0, b1, b2] = self.now;
        let [a1, a2] = self.before;
        10.0 * (power([b0, b1, b2], frequency) / power([1.0, a1, a2], frequency)).log10()
    }
}

/// How much is left of a frequency when these are applied to the last samples.
fn power([first, second, third]: [f64; 3], frequency: f64) -> f64 {
    let (sin, cos) = (TAU * frequency).sin_cos();
    let (sin_twice, cos_twice) = (2.0 * TAU * frequency).sin_cos();
    let real = first + second * cos + third * cos_twice;
    let imaginary = second * sin + third * sin_twice;
    real * real + imaginary * imaginary
}

#[cfg(any(windows, target_os = "macos", test))]
pub use shaping::Shaper;

#[cfg(any(windows, target_os = "macos", test))]
mod shaping {
    use super::{BANDS, Curve, Peak, Tone};

    /// In seconds, until it is as loud again after a peak that was too loud.
    const RECOVERY: f64 = 0.2;

    /// What is left of the sound before, for each ear.
    type Memory = [[f64; 2]; 2];

    /// Changes sound in stereo, piece by piece.
    pub struct Shaper {
        curve: Curve,
        memories: [Memory; BANDS.len()],
        limiter: Limiter,
    }

    impl Shaper {
        pub fn new(rate: f64, tone: Tone) -> Self {
            Self {
                curve: Curve::new(tone, rate),
                memories: Default::default(),
                limiter: Limiter {
                    loudness: 1.0,
                    recovery: 1.0 / (RECOVERY * rate),
                },
            }
        }

        /// Goes on with the same sound.
        pub fn set(&mut self, tone: Tone) {
            self.curve = Curve::new(tone, self.curve.rate);
        }

        /// Left and right take turns in `samples`.
        pub fn shape(&mut self, samples: &mut [f32]) {
            for frame in samples.as_chunks_mut::<2>().0 {
                let mut shaped = frame.map(f64::from);
                for (peak, memory) in self.curve.peaks.iter().zip(&mut self.memories) {
                    peak.shape(&mut shaped, memory);
                }
                *frame = self.limiter.limit(shaped).map(|sample| sample as f32);
            }
        }
    }

    impl Peak {
        fn shape(&self, frame: &mut [f64; 2], memory: &mut Memory) {
            let Self { now, before } = self;
            for (sample, memory) in frame.iter_mut().zip(memory) {
                let heard = *sample;
                *sample = now[0] * heard + memory[0];
                memory[0] = now[1] * heard - before[0] * *sample + memory[1];
                memory[1] = now[2] * heard - before[1] * *sample;
            }
        }
    }

    /// Keeps what was made louder from being cut off.
    struct Limiter {
        loudness: f64,
        /// How much of the way back it goes with each sample.
        recovery: f64,
    }

    impl Limiter {
        fn limit(&mut self, frame: [f64; 2]) -> [f64; 2] {
            let peak = frame[0].abs().max(frame[1].abs());
            self.loudness += (1.0 - self.loudness) * self.recovery;
            if peak * self.loudness > 1.0 {
                self.loudness = 1.0 / peak;
            }
            frame.map(|sample| sample * self.loudness)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    /// How much louder a note comes out, in decibels.
    fn change(shaper: &mut Shaper, note: f64) -> f64 {
        const LOUDNESS: f64 = 0.05;
        let mut samples: Vec<f32> = (0..RATE as u32)
            .flat_map(|step| [(LOUDNESS * (TAU * note / RATE * f64::from(step)).sin()) as f32; 2])
            .collect();
        shaper.shape(&mut samples);
        let settled = &samples[samples.len() / 2..];
        let peak = settled.iter().fold(0_f32, |peak, it| peak.max(it.abs()));
        20.0 * (f64::from(peak) / LOUDNESS).log10()
    }

    fn only(band: usize, decibels: i8) -> Tone {
        let mut tone = Tone::default();
        tone.bands[band] = decibels;
        tone
    }

    #[test]
    fn every_band_is_heard_as_it_was_chosen() {
        let zigzag = Tone::new([12, -12, 12, -12, 12, -12, 12, -12, 12, -12]);
        let all = Tone::new([MOST; 10]);
        for tone in [zigzag, all, only(0, -7), only(9, 9), PRESETS[3].0] {
            let mut shaper = Shaper::new(RATE, tone);
            // The highest notes are too short for a sample at their peak.
            for (frequency, chosen) in BANDS.into_iter().zip(tone.bands).take(8) {
                let change = change(&mut shaper, frequency);
                let is_right = (change - f64::from(chosen)).abs() < 0.3;
                assert!(is_right, "{frequency} Hz of {tone:?}: {change}");
            }
        }
    }

    #[test]
    fn the_curve_is_what_is_heard_and_leads_through_the_points() {
        for (tone, _) in PRESETS {
            let curve = Curve::new(tone, RATE);
            let mut shaper = Shaper::new(RATE, tone);
            for (band, frequency) in BANDS.into_iter().enumerate() {
                let point = f64::from(tone.bands[band]);
                assert!((curve.decibels_at(frequency) - point).abs() < 0.1);
            }
            for frequency in [40.0, 90.0, 700.0, 3_100.0] {
                let heard = change(&mut shaper, frequency);
                let drawn = curve.decibels_at(frequency);
                assert!((heard - drawn).abs() < 0.2, "{frequency}: {heard}, {drawn}");
            }
        }
    }

    #[test]
    fn it_changes_while_a_song_plays() {
        let mut shaper = Shaper::new(RATE, only(5, MOST));
        assert!((change(&mut shaper, BANDS[5]) - 12.0).abs() < 0.3);
        shaper.set(only(5, -6));
        assert!((change(&mut shaper, BANDS[5]) + 6.0).abs() < 0.3);
    }

    #[test]
    fn one_band_leaves_the_others_alone() {
        let curve = Curve::new(only(5, MOST), RATE);
        for band in [0, 1, 2, 3, 4, 6, 7, 8, 9] {
            assert!(curve.decibels_at(BANDS[band]).abs() < 0.1, "{band}");
        }
    }

    #[test]
    fn a_device_without_the_highest_notes_plays_the_others() {
        let mut shaper = Shaper::new(16_000.0, Tone::new([MOST; 10]));
        let mut samples = vec![0.1; 32_000];
        shaper.shape(&mut samples);
        assert!(samples.iter().all(|sample| sample.abs() <= 1.0001));
        let curve = Curve::new(only(3, 6), 16_000.0);
        assert!((curve.decibels_at(BANDS[3]) - 6.0).abs() < 0.1);
    }

    #[test]
    fn flat_changes_nothing() {
        let mut samples: Vec<f32> = (0..2_000).map(|step| (step as f32).sin() * 0.9).collect();
        let before = samples.clone();
        Shaper::new(RATE, Tone::default()).shape(&mut samples);
        let same = |(one, other): (&f32, &f32)| (one - other).abs() < 1e-4;
        assert!(samples.iter().zip(&before).all(same));
    }

    #[test]
    fn it_never_gets_too_loud() {
        let mut samples: Vec<f32> = (0..96_000)
            .map(|step| if step / 400 % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        Shaper::new(RATE, Tone::new([MOST; 10])).shape(&mut samples);
        assert!(samples.iter().all(|sample| sample.abs() <= 1.0001));
        assert!(samples.iter().any(|sample| sample.abs() > 0.5));
    }

    #[test]
    fn what_was_saved_stays() {
        let read = |saved: &str| serde_json::from_str::<Tone>(saved).unwrap();
        for (tone, _) in PRESETS {
            assert_eq!(read(&serde_json::to_string(&tone).unwrap()), tone);
        }
        assert!(read("{}").is_flat());
        let odd = read(r#"{"bands":[127,-128,0,0,0,0,0,0,0,0]}"#);
        assert_eq!(odd.bands[..3], [MOST, -MOST, 0]);
    }

    #[test]
    fn bass_and_treble_from_before_become_bands() {
        let old: Tone = serde_json::from_str(r#"{"bass":10,"treble":-6}"#).unwrap();
        assert_eq!(old.bands, [10, 9, 5, 1, 0, 0, 0, -1, -5, -6]);
    }
}
