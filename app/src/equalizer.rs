//! An equalizer for Soloist, which has none. Windows lets an app hear what
//! one other program plays, so Riddim plays that, and turns the original down.
//! https://learn.microsoft.com/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/

use std::{
    collections::VecDeque,
    process,
    ptr::null,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use wasapi::{
    AudioCaptureClient, AudioClient, AudioRenderClient, Device, DeviceEnumerator, Direction,
    Handle, SampleType, StreamMode, WaveFormat, initialize_mta,
};
use windows::{
    Win32::{
        Media::Audio::{IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume},
        System::Com::{CLSCTX_ALL, CoTaskMemFree},
    },
    core::{GUID, Interface},
};
use windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW;

use crate::{
    process_group::ProcessGroup,
    sound::Sound,
    tone::{Shaper, Tone},
};

/// The volume of the original: 60 dB below what Riddim plays, so that nobody
/// hears it. At 0 there would be nothing left to hear for Riddim either.
///
/// Windows remembers it for the next time Soloist runs. It is a volume nobody
/// can choose in Windows, so it is known to be ours even after a crash.
const HUSHED: f32 = 0.001;
/// More than a song can be while it is hushed.
const TOO_LOUD: f32 = 2.0 * HUSHED;
/// Soloist gets a new volume with every sound device it moves to.
const LOOK_INTERVAL: Duration = Duration::from_millis(200);
const LOOK_INTERVAL_WHILE_FLAT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_secs(5);
/// Has a volume of its own, which stays at full. Otherwise turning Riddim down in
/// Windows would count twice: for what it hears and for what it plays.
const INPUT_SESSION: GUID = GUID::from_u128(0x5b0c_7a52_93de_4e1f_8d46_21f7_c09a_64e3);
const WAIT_MS: u32 = 100;
const CHANNELS: usize = 2;
const BYTES_PER_FRAME: usize = CHANNELS * size_of::<f32>();
/// In units of 100 ns.
const BUFFER: i64 = 2_000_000;
/// In parts of a second: what waits to be played, against hiccups.
const CUSHION: usize = 25;
const LONGEST_WAIT: usize = 8;
/// Windows does not go to sleep while something plays, even if it is silence.
const REST_AFTER: Duration = Duration::from_secs(5);

/// Dropping it gives Soloist its own sound back.
pub struct Equalizer {
    tones: Option<Sender<Tone>>,
    thread: Option<JoinHandle<()>>,
}

impl Equalizer {
    /// For the program `process` and those it started, which are in `group`.
    pub fn start(
        process: u32,
        group: Arc<ProcessGroup>,
        sound: &Sound,
        tone: Tone,
    ) -> Result<Self> {
        // Nobody else can play or hear anything then.
        let is_possible = !sound.exclusive;
        let source = Source {
            process,
            group,
            device: sound.device.as_ref().map(|device| device.id.clone()),
        };
        let (tones, told) = channel();
        let mut wish = Wish {
            told,
            tone,
            is_possible,
            is_over: false,
        };
        let thread = thread::Builder::new()
            .name("equalizer".into())
            .spawn(move || source.follow(&mut wish))
            .context("starting the equalizer")?;
        Ok(Self {
            tones: Some(tones),
            thread: Some(thread),
        })
    }

    pub fn set(&self, tone: Tone) {
        // It only stops listening when it is dropped, or has crashed.
        if self.tones.as_ref().is_none_or(|it| it.send(tone).is_err()) {
            log::error!("the equalizer has stopped");
        }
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

/// Soloist, and where it plays.
struct Source {
    process: u32,
    group: Arc<ProcessGroup>,
    /// `None` follows the system.
    device: Option<String>,
}

impl Source {
    fn follow(&self, wish: &mut Wish) {
        if let Err(error) = initialize_mta().ok() {
            log::error!("equalizer: {error}");
            return;
        }
        let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
        // SAFETY: `task` ends with a zero, and both outlive the call.
        if unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut 0) }.is_null() {
            log::warn!("the equalizer has no priority");
        }
        while !wish.is_over {
            if wish.is_needed() {
                if let Err(error) = self.shape(wish) {
                    log::warn!("equalizer: {error:#}");
                    wish.changes_within(RETRY_DELAY);
                }
            } else {
                self.restore();
                wish.changes_within(LOOK_INTERVAL_WHILE_FLAT);
            }
        }
    }

    /// For as long as it is needed.
    fn shape(&self, wish: &mut Wish) -> Result<()> {
        let _restored_after = Restore(self);
        let mixed = self.device()?.get_iaudioclient()?.get_mixformat()?;
        let rate = mixed.get_samplespersec() as usize;
        let mut output = Output::open(self.client()?, rate)?;
        let mut input = Input::open(self.process, &mixed)?;
        let mut shaper = Shaper::new(rate as f64, wish.tone);
        let mut looked: Option<Instant> = None;
        while wish.is_needed() {
            if looked.is_none_or(|at| at.elapsed() > LOOK_INTERVAL) {
                self.hush()?;
                looked = Some(Instant::now());
            }
            input.wait();
            while let Some(samples) = input.read()? {
                if samples.iter().any(|sample| sample.abs() > TOO_LOUD) {
                    // The original is still heard, and this would be deafening.
                    samples.fill(0.0);
                    looked = None;
                }
                for sample in samples.iter_mut() {
                    *sample /= HUSHED;
                }
                shaper.shape(samples);
                output.play(samples)?;
            }
            if wish.changes_within(Duration::ZERO) {
                shaper.set(wish.tone);
            }
        }
        Ok(())
    }

    fn device(&self) -> Result<Device> {
        let all = DeviceEnumerator::new()?;
        let device = match &self.device {
            Some(id) => all.get_device(id),
            None => all.get_default_device(Direction::Render),
        };
        device.context("finding the sound device")
    }

    fn client(&self) -> Result<AudioClient> {
        if self.device.is_some() {
            return Ok(self.device()?.get_iaudioclient()?);
        }
        // Moves along when another device becomes the default.
        Ok(AudioClient::new_default_device_client(Direction::Render)?)
    }

    fn hush(&self) -> Result<()> {
        let programs = self.group.programs()?;
        change_volumes(&self.device()?, |program, session, volume| {
            if programs.contains(&program) {
                return Ok((!is_hushed(volume)).then_some(HUSHED));
            }
            let is_changed_input = program == process::id() && volume < 1.0 && is_input(session)?;
            Ok(is_changed_input.then_some(1.0))
        })
        .context("turning Soloist down")
    }

    /// On all devices, as it may have played on another one before.
    fn restore(&self) {
        if let Err(error) = self.restore_everywhere() {
            log::warn!("turning Soloist up again: {error:#}");
        }
    }

    fn restore_everywhere(&self) -> Result<()> {
        let programs = self.group.programs()?;
        let devices = DeviceEnumerator::new()?.get_device_collection(Direction::Render)?;
        for device in &devices {
            change_volumes(&device?, |program, _, volume| {
                let is_ours = programs.contains(&program) && is_hushed(volume);
                Ok(is_ours.then_some(1.0))
            })?;
        }
        Ok(())
    }
}

/// Those Windows shows for each program, not the one Spotify knows. `wanted`
/// gets the id of the program, and gives the new volume if there is to be one.
fn change_volumes(
    device: &Device,
    wanted: impl Fn(u32, &IAudioSessionControl2, f32) -> Result<Option<f32>>,
) -> Result<()> {
    // SAFETY: COM is ready on this thread, and all arguments are plain values.
    unsafe {
        let manager: IAudioSessionManager2 = device.as_immdevice().Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let session: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
            // It has none if several programs share it.
            let Ok(program) = session.GetProcessId() else {
                continue;
            };
            let volume: ISimpleAudioVolume = session.cast()?;
            if let Some(wanted) = wanted(program, &session, volume.GetMasterVolume()?)? {
                volume.SetMasterVolume(wanted, null())?;
            }
        }
    }
    Ok(())
}

fn is_input(session: &IAudioSessionControl2) -> Result<bool> {
    // SAFETY: Windows gives a text that is ours to free, once it has been copied.
    let name = unsafe {
        let name = session.GetSessionIdentifier()?;
        let copy = name.to_string();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        copy?
    };
    Ok(name.to_uppercase().contains(&format!("{INPUT_SESSION:?}")))
}

fn is_hushed(volume: f32) -> bool {
    (volume - HUSHED).abs() < HUSHED / 10.0
}

struct Restore<'a>(&'a Source);

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        self.0.restore();
    }
}

/// What Soloist plays.
struct Input {
    client: AudioClient,
    capture: AudioCaptureClient,
    arrival: Handle,
    /// Of which the first two are left and right.
    channels: usize,
    bytes: VecDeque<u8>,
    samples: Vec<f32>,
}

impl Input {
    /// `mixed` is what the sound device plays. Asked for stereo, Windows would add
    /// up all its channels, most of them silent, and the music would be quieter.
    fn open(process: u32, mixed: &WaveFormat) -> Result<Self> {
        let channels = usize::from(mixed.get_nchannels()).max(CHANNELS);
        let speakers = (channels > CHANNELS).then(|| mixed.get_dwchannelmask());
        let rate = mixed.get_samplespersec() as usize;
        let format = WaveFormat::new(32, 32, SampleType::Float, rate, channels, speakers);
        let mut client = AudioClient::new_application_loopback_client(process, true)
            .context("listening to Soloist")?;
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: BUFFER,
        };
        client.initialize_client(&format, Direction::Capture, mode, Some(INPUT_SESSION))?;
        let input = Self {
            arrival: client.set_get_eventhandle()?,
            capture: client.get_audiocaptureclient()?,
            client,
            channels,
            bytes: VecDeque::new(),
            samples: Vec::new(),
        };
        input.client.start_stream()?;
        Ok(input)
    }

    fn wait(&self) {
        // Nothing may come for a while, which is no error.
        let _ = self.arrival.wait_for_event(WAIT_MS);
    }

    fn read(&mut self) -> Result<Option<&mut [f32]>> {
        if self.capture.get_next_packet_size()?.unwrap_or_default() == 0 {
            return Ok(None);
        }
        self.bytes.clear();
        self.capture.read_from_device_to_deque(&mut self.bytes)?;
        let (samples, _) = self.bytes.make_contiguous().as_chunks();
        let front = samples
            .chunks_exact(self.channels)
            .flat_map(|frame| &frame[..CHANNELS]);
        self.samples.clear();
        self.samples
            .extend(front.map(|bytes| f32::from_le_bytes(*bytes)));
        Ok(Some(&mut self.samples))
    }
}

/// What Riddim plays instead.
struct Output {
    client: AudioClient,
    render: AudioRenderClient,
    rate: usize,
    bytes: Vec<u8>,
    is_playing: bool,
    last_sound: Instant,
}

impl Output {
    fn open(mut client: AudioClient, rate: usize) -> Result<Self> {
        let format = WaveFormat::new(32, 32, SampleType::Float, rate, CHANNELS, None);
        let mode = StreamMode::PollingShared {
            autoconvert: true,
            buffer_duration_hns: BUFFER,
        };
        client
            .initialize_client(&format, Direction::Render, mode, None)
            .context("opening the sound device")?;
        Ok(Self {
            render: client.get_audiorenderclient()?,
            client,
            rate,
            bytes: Vec::new(),
            is_playing: false,
            last_sound: Instant::now(),
        })
    }

    fn play(&mut self, samples: &[f32]) -> Result<()> {
        if samples.iter().any(|sample| *sample != 0.0) {
            self.last_sound = Instant::now();
        } else if !self.is_playing {
            return Ok(());
        } else if self.last_sound.elapsed() > REST_AFTER {
            self.client.stop_stream()?;
            self.client.reset_stream()?;
            self.is_playing = false;
            return Ok(());
        }
        let waiting = self.client.get_current_padding()? as usize;
        if waiting > self.rate / LONGEST_WAIT {
            // After a hiccup. The sound would lag behind forever.
            return Ok(());
        }
        self.bytes.clear();
        if waiting == 0 {
            self.bytes.resize(self.rate / CUSHION * BYTES_PER_FRAME, 0);
        }
        self.bytes
            .extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        self.render.write_to_device(&self.bytes, None)?;
        if !self.is_playing {
            self.client.start_stream()?;
            self.is_playing = true;
        }
        Ok(())
    }
}
