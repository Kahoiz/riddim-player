//! macOS lets an app tap what one other program plays, and mute the original.
//! https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps
//!
//! Without the permission to record system audio there is no error, only silence.
//! So the original is not muted before anything has been heard.

use std::{
    ffi::{CStr, c_void},
    mem::{offset_of, size_of, transmute},
    process,
    ptr::{NonNull, from_mut, from_ref, null},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use objc2::{AnyThread, rc::Retained};
use objc2_core_audio::{
    AudioDeviceCreateIOProcID, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart,
    AudioDeviceStop, AudioHardwareCreateAggregateDevice, AudioHardwareDestroyAggregateDevice,
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectPropertyScope, AudioObjectPropertySelector,
    AudioObjectSetPropertyData, CATapDescription, CATapMuteBehavior,
    kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceMainSubDeviceKey,
    kAudioAggregateDeviceNameKey, kAudioAggregateDeviceSubDeviceListKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioDevicePropertyDeviceUID,
    kAudioDevicePropertyIOProcStreamUsage, kAudioDevicePropertyNominalSampleRate,
    kAudioDevicePropertyStreams, kAudioHardwarePropertyTranslatePIDToProcessObject,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
    kAudioObjectUnknown, kAudioProcessPropertyDevices, kAudioProcessPropertyIsRunningOutput,
    kAudioSubDeviceUIDKey, kAudioSubTapDriftCompensationKey, kAudioSubTapUIDKey,
    kAudioTapPropertyDescription, kAudioTapPropertyUID,
};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSNumber};

use super::Wish;
use crate::{
    process_group::ProcessGroup,
    sound::Sound,
    tone::{Shaper, Tone},
};

const NAME: &str = "Riddim equalizer";
const CHANNELS: usize = 2;
const LOOK_INTERVAL: Duration = Duration::from_millis(200);
const LOOK_INTERVAL_WHILE_FLAT: Duration = Duration::from_secs(5);
/// Longer than the silence a song starts with.
const UNHEARD_AFTER: Duration = Duration::from_secs(3);
/// The Mac does not go to sleep while something plays, even if it is silence.
const REST_AFTER: Duration = Duration::from_secs(5);
/// Of samples for both ears. More than a sound device asks for at once.
const LONGEST_PIECE: usize = 16384;
/// More than a sound device has.
const MOST_STREAMS: usize = 32;

type CreateTap = unsafe extern "C-unwind" fn(*const CATapDescription, *mut AudioObjectID) -> i32;
type DestroyTap = unsafe extern "C-unwind" fn(AudioObjectID) -> i32;

/// From macOS 14.2 on.
pub fn is_offered() -> bool {
    create_tap().is_some() && destroy_tap().is_some()
}

fn create_tap() -> Option<CreateTap> {
    let function = system_function(c"AudioHardwareCreateProcessTap")?;
    // SAFETY: this is how Apple declares it.
    Some(unsafe { transmute::<NonNull<c_void>, CreateTap>(function) })
}

fn destroy_tap() -> Option<DestroyTap> {
    let function = system_function(c"AudioHardwareDestroyProcessTap")?;
    // SAFETY: this is how Apple declares it.
    Some(unsafe { transmute::<NonNull<c_void>, DestroyTap>(function) })
}

/// Looked up while Riddim runs. An older macOS would not start it otherwise.
fn system_function(name: &CStr) -> Option<NonNull<c_void>> {
    // SAFETY: `name` ends with a zero and outlives the call.
    NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
}

pub struct Source {
    process: u32,
}

/// Where Soloist plays now.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    program: AudioObjectID,
    device: AudioObjectID,
    rate: f64,
}

impl Source {
    /// The device is the one Soloist uses, so `sound` need not tell.
    pub fn new(process: u32, _: Arc<ProcessGroup>, _: &Sound) -> Self {
        Self { process }
    }

    pub fn follow(&self, wish: &mut Wish) {
        let mut is_allowed = false;
        while !wish.is_over {
            if !wish.is_needed() {
                wish.hears_nothing.store(false, Ordering::Relaxed);
                wish.changes_within(LOOK_INTERVAL_WHILE_FLAT);
                continue;
            }
            if let Err(error) = self.shape(wish, &mut is_allowed) {
                log::warn!("equalizer: {error:#}");
                wish.changes_within(super::RETRY_DELAY);
            }
        }
    }

    /// For as long as it is needed and Soloist plays on the same device.
    fn shape(&self, wish: &mut Wish, is_allowed: &mut bool) -> Result<()> {
        let Some(place) = self.place()? else {
            wish.changes_within(LOOK_INTERVAL);
            return Ok(());
        };
        let mut route = Route::open(place, wish.tone, *is_allowed)?;
        let opened = Instant::now();
        let mut last_played = opened;
        while wish.is_needed() {
            if route.hears() {
                *is_allowed = true;
                if wish.hears_nothing.swap(false, Ordering::Relaxed) {
                    log::info!("equalizer: hears Soloist now");
                }
                route.replace_original()?;
            } else if opened.elapsed() > UNHEARD_AFTER {
                *is_allowed = false;
                if !wish.hears_nothing.swap(true, Ordering::Relaxed) {
                    log::info!("equalizer: hears nothing");
                }
                return Ok(());
            }
            if wish.changes_within(LOOK_INTERVAL) {
                route.set(wish.tone);
            }
            match self.place()? {
                Some(now) if now != place => return Ok(()),
                Some(_) => last_played = Instant::now(),
                None if last_played.elapsed() > REST_AFTER => return Ok(()),
                None => {}
            }
        }
        Ok(())
    }

    /// `None` while Soloist does not play.
    fn place(&self) -> Result<Option<Place>> {
        let program = self.program()?;
        if program == kAudioObjectUnknown {
            return Ok(None);
        }
        let is_playing: u32 = get(program, kAudioProcessPropertyIsRunningOutput, GLOBAL)?;
        let devices = list(program, kAudioProcessPropertyDevices, OUTPUT)?;
        let Some(&device) = devices.first().filter(|_| is_playing != 0) else {
            return Ok(None);
        };
        let rate = get(device, kAudioDevicePropertyNominalSampleRate, GLOBAL)?;
        Ok(Some(Place {
            program,
            device,
            rate,
        }))
    }

    /// As macOS knows it, once it has made a sound.
    fn program(&self) -> Result<AudioObjectID> {
        let process = i32::try_from(self.process)?;
        let mut program = kAudioObjectUnknown;
        let mut size = size_of::<AudioObjectID>() as u32;
        // SAFETY: this property takes a process id, and gives an object id of `size`.
        let status = unsafe {
            AudioObjectGetPropertyData(
                SYSTEM,
                NonNull::from(&address(
                    kAudioHardwarePropertyTranslatePIDToProcessObject,
                    GLOBAL,
                )),
                size_of::<i32>() as u32,
                from_ref(&process).cast(),
                NonNull::from(&mut size),
                NonNull::from(&mut program).cast(),
            )
        };
        check(status, "finding Soloist")?;
        Ok(program)
    }
}

/// From Soloist through the equalizer to the sound device. Dropping it gives
/// Soloist its own sound back.
struct Route {
    // In the order in which they have to go.
    voice: Voice,
    _device: Joined,
    tap: Tap,
    is_original_muted: bool,
}

impl Route {
    fn open(place: Place, tone: Tone, is_original_muted: bool) -> Result<Self> {
        let tap = Tap::on(place.program, is_original_muted)?;
        let device = Joined::new(place.device, &tap)?;
        let rate = get(device.0, kAudioDevicePropertyNominalSampleRate, GLOBAL)?;
        let voice = Voice::start(&device, Shaper::new(rate, tone), is_original_muted)?;
        Ok(Self {
            voice,
            _device: device,
            tap,
            is_original_muted,
        })
    }

    fn hears(&self) -> bool {
        self.voice.told.has_heard.load(Ordering::Relaxed)
    }

    fn set(&mut self, tone: Tone) {
        *self.voice.told.new_tone() = Some(tone);
    }

    fn replace_original(&mut self) -> Result<()> {
        if self.is_original_muted {
            return Ok(());
        }
        self.tap.mute_original()?;
        self.voice.told.is_audible.store(true, Ordering::Relaxed);
        self.is_original_muted = true;
        Ok(())
    }
}

/// Hears one program.
struct Tap {
    id: AudioObjectID,
    description: Retained<CATapDescription>,
}

impl Tap {
    fn on(program: AudioObjectID, is_original_muted: bool) -> Result<Self> {
        let create = create_tap().context("this macOS has no taps")?;
        let programs = NSArray::from_retained_slice(&[NSNumber::new_u32(program)]);
        // SAFETY: the numbers are ids of programs, as they have to be.
        let description = unsafe {
            let new = CATapDescription::alloc();
            let description = CATapDescription::initStereoMixdownOfProcesses(new, &programs);
            description.setPrivate(true);
            if is_original_muted {
                description.setMuteBehavior(CATapMuteBehavior::MutedWhenTapped);
            }
            description
        };
        let mut id = kAudioObjectUnknown;
        // SAFETY: both pointers are valid for the length of the call.
        check(
            unsafe { create(Retained::as_ptr(&description), &mut id) },
            "tapping Soloist",
        )?;
        Ok(Self { id, description })
    }

    fn mute_original(&self) -> Result<()> {
        let description = Retained::as_ptr(&self.description);
        // SAFETY: this property takes a pointer to a description.
        let status = unsafe {
            self.description
                .setMuteBehavior(CATapMuteBehavior::MutedWhenTapped);
            AudioObjectSetPropertyData(
                self.id,
                NonNull::from(&address(kAudioTapPropertyDescription, GLOBAL)),
                0,
                null(),
                size_of_val(&description) as u32,
                NonNull::from(&description).cast(),
            )
        };
        check(status, "muting Soloist")
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: the tap is ours and nothing uses it any more.
        let gone = destroy_tap().map(|destroy| unsafe { destroy(self.id) });
        warn_unless_done(gone.unwrap_or_default(), "removing the tap");
    }
}

/// A device that only Riddim sees. It hears the tap and plays on the real one,
/// both by the clock of the real one.
struct Joined(AudioObjectID);

impl Joined {
    fn new(device: AudioObjectID, tap: &Tap) -> Result<Self> {
        let device = text(device, kAudioDevicePropertyDeviceUID)?;
        let tap = text(tap.id, kAudioTapPropertyUID)?;
        let name = CFString::from_static_str(NAME);
        // Several Riddims may run.
        let id = CFString::from_str(&format!("riddim-equalizer-{}", process::id()));
        let yes = CFNumber::new_i32(1);
        let devices = dictionary(&[(kAudioSubDeviceUIDKey, &device)]);
        let taps = dictionary(&[
            (kAudioSubTapUIDKey, &tap),
            (kAudioSubTapDriftCompensationKey, &yes),
        ]);
        let description = dictionary(&[
            (kAudioAggregateDeviceNameKey, &name),
            (kAudioAggregateDeviceUIDKey, &id),
            (kAudioAggregateDeviceIsPrivateKey, &yes),
            (kAudioAggregateDeviceMainSubDeviceKey, &device),
            (
                kAudioAggregateDeviceSubDeviceListKey,
                &CFArray::from_objects(&[&*devices]),
            ),
            (
                kAudioAggregateDeviceTapListKey,
                &CFArray::from_objects(&[&*taps]),
            ),
        ]);
        let mut joined = kAudioObjectUnknown;
        // SAFETY: the description holds what Apple documents for each key.
        let status = unsafe {
            AudioHardwareCreateAggregateDevice(description.as_opaque(), NonNull::from(&mut joined))
        };
        check(status, "joining Soloist and the sound device")?;
        Ok(Self(joined))
    }

    /// The device may have a microphone too. Using that would make macOS ask for
    /// it, and headphones sound like a phone.
    fn hear_only_the_tap(&self, player: AudioDeviceIOProcID) -> Result<()> {
        let streams = list(self.0, kAudioDevicePropertyStreams, INPUT)?.len();
        ensure!(streams > 0, "Soloist cannot be heard");
        ensure!(streams <= MOST_STREAMS, "{streams} streams are too many");
        let mut usage = StreamUsage {
            player,
            streams: streams as u32,
            is_used: [0; MOST_STREAMS],
        };
        // Taps come after the devices.
        usage.is_used[streams - 1] = 1;
        let size = offset_of!(StreamUsage, is_used) + streams * size_of::<u32>();
        // SAFETY: `usage` is laid out as this property expects, with its size.
        let status = unsafe {
            AudioObjectSetPropertyData(
                self.0,
                NonNull::from(&address(kAudioDevicePropertyIOProcStreamUsage, INPUT)),
                0,
                null(),
                size as u32,
                NonNull::from(&mut usage).cast(),
            )
        };
        check(status, "choosing what to hear")
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        // SAFETY: the device is ours and nothing uses it any more.
        let status = unsafe { AudioHardwareDestroyAggregateDevice(self.0) };
        warn_unless_done(status, "removing the joined device");
    }
}

/// `AudioHardwareIOProcStreamUsage`, with room for more than one stream.
#[repr(C)]
struct StreamUsage {
    player: AudioDeviceIOProcID,
    streams: u32,
    is_used: [u32; MOST_STREAMS],
}

/// What `play` and the others tell each other.
struct Told {
    has_heard: AtomicBool,
    /// Otherwise it only listens.
    is_audible: AtomicBool,
    new_tone: Mutex<Option<Tone>>,
}

impl Told {
    fn new_tone(&self) -> MutexGuard<'_, Option<Tone>> {
        self.new_tone.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Plays until it is dropped.
struct Voice {
    device: AudioObjectID,
    player: AudioDeviceIOProcID,
    /// Belongs to `play` for as long as that is called.
    work: *mut Work,
    told: Arc<Told>,
}

impl Voice {
    fn start(device: &Joined, shaper: Shaper, is_audible: bool) -> Result<Self> {
        let told = Arc::new(Told {
            has_heard: AtomicBool::new(false),
            is_audible: AtomicBool::new(is_audible),
            new_tone: Mutex::new(None),
        });
        let work = Box::new(Work {
            shaper,
            samples: Vec::with_capacity(LONGEST_PIECE),
            told: told.clone(),
        });
        let mut voice = Self {
            device: device.0,
            player: None,
            work: Box::into_raw(work),
            told,
        };
        // SAFETY: `work` lives until the player is gone, and only `play` uses it.
        let status = unsafe {
            AudioDeviceCreateIOProcID(
                voice.device,
                Some(play),
                voice.work.cast(),
                NonNull::from(&mut voice.player),
            )
        };
        check(status, "opening the sound device")?;
        device.hear_only_the_tap(voice.player)?;
        // SAFETY: the player was made for this device.
        let status = unsafe { AudioDeviceStart(voice.device, voice.player) };
        check(status, "starting the sound device")?;
        Ok(voice)
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if self.player.is_some() {
            // SAFETY: the player was made for this device. It is not called again.
            let status = unsafe {
                AudioDeviceStop(self.device, self.player);
                AudioDeviceDestroyIOProcID(self.device, self.player)
            };
            if status != 0 {
                // It may still be called, so what it works with has to stay.
                warn_unless_done(status, "closing the sound device");
                return;
            }
        }
        // SAFETY: it came from a box, and nothing else uses it now.
        drop(unsafe { Box::from_raw(self.work) });
    }
}

struct Work {
    shaper: Shaper,
    samples: Vec<f32>,
    told: Arc<Told>,
}

impl Work {
    /// Must not wait for anything, as the sound would stutter.
    fn play(&mut self, heard: &AudioBufferList, played: &AudioBufferList) {
        if let Ok(mut new_tone) = self.told.new_tone.try_lock()
            && let Some(tone) = new_tone.take()
        {
            self.shaper.set(tone);
        }
        self.hear(heard);
        if self.samples.iter().any(|sample| *sample != 0.0) {
            self.told.has_heard.store(true, Ordering::Relaxed);
        }
        if !self.told.is_audible.load(Ordering::Relaxed) {
            self.samples.fill(0.0);
        }
        self.shaper.shape(&mut self.samples);
        self.speak(played);
    }

    fn hear(&mut self, heard: &AudioBufferList) {
        self.samples.clear();
        let mut channels = channels(heard);
        let Some(left) = channels.next() else {
            return;
        };
        let right = channels.next().unwrap_or(left);
        for frame in 0..left.frames.min(right.frames) {
            self.samples.extend([left.get(frame), right.get(frame)]);
        }
    }

    fn speak(&self, played: &AudioBufferList) {
        let is_mono = channels(played).nth(1).is_none();
        let (frames, _) = self.samples.as_chunks::<CHANNELS>();
        for (index, channel) in channels(played).enumerate() {
            for place in 0..channel.frames {
                let sample = match frames.get(place) {
                    Some([left, right]) if is_mono => (left + right) / 2.0,
                    Some(frame) => frame.get(index).copied().unwrap_or_default(),
                    None => 0.0,
                };
                channel.set(place, sample);
            }
        }
    }
}

/// Called by macOS whenever the sound device needs more.
unsafe extern "C-unwind" fn play(
    _: AudioObjectID,
    _: NonNull<AudioTimeStamp>,
    heard: NonNull<AudioBufferList>,
    _: NonNull<AudioTimeStamp>,
    played: NonNull<AudioBufferList>,
    _: NonNull<AudioTimeStamp>,
    work: *mut c_void,
) -> i32 {
    // SAFETY: `Voice` gave `work` to this function alone, and macOS never calls it
    // twice at once. The lists are valid until it returns.
    unsafe { (*work.cast::<Work>()).play(heard.as_ref(), played.as_ref()) };
    0
}

/// The samples for one loudspeaker, which take turns with those for others.
#[derive(Clone, Copy)]
struct Channel {
    first: *mut f32,
    apart: usize,
    frames: usize,
}

impl Channel {
    fn get(self, frame: usize) -> f32 {
        assert!(frame < self.frames);
        // SAFETY: the buffer has this many frames.
        unsafe { *self.first.add(frame * self.apart) }
    }

    fn set(self, frame: usize, sample: f32) {
        assert!(frame < self.frames);
        // SAFETY: the buffer has this many frames.
        unsafe { *self.first.add(frame * self.apart) = sample }
    }
}

/// Without those that are not in use.
fn channels(list: &AudioBufferList) -> impl Iterator<Item = Channel> {
    let first = from_ref(&list.mBuffers).cast();
    // SAFETY: there are as many buffers behind the first one as the list says.
    let buffers = unsafe { std::slice::from_raw_parts(first, list.mNumberBuffers as usize) };
    let used = buffers
        .iter()
        .filter(|buffer: &&AudioBuffer| !buffer.mData.is_null());
    used.flat_map(|buffer| {
        let apart = buffer.mNumberChannels as usize;
        let samples = buffer.mDataByteSize as usize / size_of::<f32>();
        (0..apart).map(move |channel| Channel {
            first: buffer.mData.cast::<f32>().wrapping_add(channel),
            apart,
            frames: samples / apart,
        })
    })
}

const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;
const GLOBAL: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal;
const INPUT: AudioObjectPropertyScope = kAudioObjectPropertyScopeInput;
const OUTPUT: AudioObjectPropertyScope = kAudioObjectPropertyScopeOutput;

fn address(
    property: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: property,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// What a property can hold, whatever its bytes are.
trait Plain: Copy + Default {}
impl Plain for u32 {}
impl Plain for f64 {}
impl Plain for Option<NonNull<CFString>> {}

fn get<T: Plain>(
    object: AudioObjectID,
    property: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Result<T> {
    let mut value = [T::default()];
    let read = fill(object, property, scope, &mut value)?;
    ensure!(read == 1, "{} has another size", code(property));
    Ok(value[0])
}

fn list(
    object: AudioObjectID,
    property: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Result<Vec<AudioObjectID>> {
    let mut size = 0;
    // SAFETY: both pointers are valid for the length of the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            object,
            NonNull::from(&address(property, scope)),
            0,
            null(),
            NonNull::from(&mut size),
        )
    };
    check(status, &code(property))?;
    let mut ids = vec![kAudioObjectUnknown; size as usize / size_of::<AudioObjectID>()];
    if ids.is_empty() {
        return Ok(ids);
    }
    let read = fill(object, property, scope, &mut ids)?;
    ids.truncate(read);
    Ok(ids)
}

/// Tells how many there are.
fn fill<T: Plain>(
    object: AudioObjectID,
    property: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
    values: &mut [T],
) -> Result<usize> {
    let mut size = u32::try_from(size_of_val(values))?;
    // SAFETY: at most `size` bytes are written to `values`, which take any bytes.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address(property, scope)),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::new_unchecked(from_mut(values).cast()),
        )
    };
    check(status, &code(property))?;
    Ok(size as usize / size_of::<T>())
}

fn text(
    object: AudioObjectID,
    property: AudioObjectPropertySelector,
) -> Result<CFRetained<CFString>> {
    let text: Option<NonNull<CFString>> = get(object, property, GLOBAL)?;
    let text = text.with_context(|| format!("there is no {}", code(property)))?;
    // SAFETY: macOS leaves it to us to release the text.
    Ok(unsafe { CFRetained::from_raw(text) })
}

fn dictionary(entries: &[(&CStr, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let names: Vec<_> = entries
        .iter()
        .map(|(name, _)| CFString::from_str(&name.to_string_lossy()))
        .collect();
    let names: Vec<&CFString> = names.iter().map(|name| &**name).collect();
    let values: Vec<&CFType> = entries.iter().map(|(_, value)| *value).collect();
    CFDictionary::from_slices(&names, &values)
}

fn check(status: i32, what: &str) -> Result<()> {
    if status != 0 {
        bail!("{what}: {}", code(status.cast_unsigned()));
    }
    Ok(())
}

fn warn_unless_done(status: i32, what: &str) {
    if let Err(error) = check(status, what) {
        log::warn!("equalizer: {error}");
    }
}

/// Most are four letters, such as "nope".
fn code(number: u32) -> String {
    let letters = number.to_be_bytes();
    if letters.iter().all(u8::is_ascii_graphic) {
        return letters.map(char::from).iter().collect();
    }
    number.cast_signed().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `AudioBufferList` with two buffers.
    #[repr(C)]
    struct Two {
        count: u32,
        buffers: [AudioBuffer; 2],
    }

    impl Two {
        fn list(&self) -> &AudioBufferList {
            // SAFETY: it starts the same way, and the second buffer comes right after.
            unsafe { &*from_ref(self).cast() }
        }
    }

    fn buffer(channels: u32, samples: &mut [f32]) -> AudioBuffer {
        AudioBuffer {
            mNumberChannels: channels,
            mDataByteSize: size_of_val(samples) as u32,
            mData: samples.as_mut_ptr().cast(),
        }
    }

    fn one(buffer: AudioBuffer) -> AudioBufferList {
        AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [buffer],
        }
    }

    fn work(tone: Tone, is_audible: bool) -> Work {
        Work {
            shaper: Shaper::new(48000.0, tone),
            samples: Vec::new(),
            told: Arc::new(Told {
                has_heard: AtomicBool::new(false),
                is_audible: AtomicBool::new(is_audible),
                new_tone: Mutex::new(None),
            }),
        }
    }

    #[test]
    fn the_tap_is_heard_and_not_the_microphone_before_it() {
        let mut tapped = [0.1, -0.1, 0.2, -0.2];
        let mut unused = buffer(1, &mut []);
        unused.mData = std::ptr::null_mut();
        let heard = Two {
            count: 2,
            buffers: [unused, buffer(2, &mut tapped)],
        };
        let mut played = [9.0; 4];
        let mut work = work(Tone::default(), true);
        work.play(heard.list(), &one(buffer(2, &mut played)));
        assert_eq!(played, tapped);
        assert!(work.told.has_heard.load(Ordering::Relaxed));
    }

    #[test]
    fn nothing_is_played_twice_before_the_original_is_muted() {
        let mut played = [9.0; 4];
        let mut work = work(Tone::default(), false);
        let heard = one(buffer(2, &mut [0.1; 4]));
        work.play(&heard, &one(buffer(2, &mut played)));
        assert_eq!(played, [0.0; 4]);
        assert!(work.told.has_heard.load(Ordering::Relaxed));
        work.told.is_audible.store(true, Ordering::Relaxed);
        work.play(&heard, &one(buffer(2, &mut played)));
        assert_eq!(played, [0.1; 4]);
    }

    #[test]
    fn silence_is_not_something_heard() {
        let mut work = work(Tone::default(), true);
        let mut played = [9.0; 4];
        work.play(&one(buffer(2, &mut [0.0; 4])), &one(buffer(2, &mut played)));
        assert_eq!(played, [0.0; 4]);
        assert!(!work.told.has_heard.load(Ordering::Relaxed));
    }

    #[test]
    fn it_plays_on_any_number_of_loudspeakers() {
        let heard = one(buffer(2, &mut [0.1, 0.3, 0.1, 0.3]));
        let mut work = work(Tone::default(), true);

        let mut mono = [9.0; 3];
        work.play(&heard, &one(buffer(1, &mut mono)));
        assert_eq!(mono, [0.2, 0.2, 0.0], "the last was not heard yet");

        let mut four = [9.0; 8];
        work.play(&heard, &one(buffer(4, &mut four)));
        assert_eq!(four, [0.1, 0.3, 0.0, 0.0, 0.1, 0.3, 0.0, 0.0]);

        let (mut left, mut right) = ([9.0; 2], [9.0; 2]);
        let apart = Two {
            count: 2,
            buffers: [buffer(1, &mut left), buffer(1, &mut right)],
        };
        work.play(&heard, apart.list());
        assert_eq!((left, right), ([0.1; 2], [0.3; 2]));
    }

    #[test]
    fn a_new_tone_is_heard_with_the_next_samples() {
        let mut work = work(Tone::default(), true);
        let heard = one(buffer(2, &mut [0.1; 4]));
        let mut played = [9.0; 4];
        *work.told.new_tone() = Some(Tone { bands: [6; 10] });
        work.play(&heard, &one(buffer(2, &mut played)));
        assert!(played[0] > 0.11, "{played:?}");
    }

    #[test]
    fn a_program_without_sound_plays_nowhere() {
        let source = Source {
            process: process::id(),
        };
        assert!(source.place().unwrap().is_none());
    }

    #[test]
    fn errors_are_told_the_way_apple_writes_them() {
        let nope = u32::from_be_bytes(*b"nope").cast_signed();
        let error = check(nope, "starting").unwrap_err();
        assert_eq!(error.to_string(), "starting: nope");
        assert_eq!(code((-50_i32).cast_unsigned()), "-50");
    }
}
