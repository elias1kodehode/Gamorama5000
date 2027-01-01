//! Short, reusable PCM sounds and bounded playback through Kira.
#[cfg(feature = "audio-files")]
mod files;
mod health;
mod mix;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod samples;
mod slots;
mod spatial;
mod voice;
#[cfg(feature = "audio-files")]
pub use files::SoundLoadStats;
pub use health::{NativeAudioHealth, NativeAudioState};
pub use mix::{MixGroup, MixSettings};
pub use spatial::{Listener2d, SoundSource2d, SpatialLevels};
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::{Arc, Weak};
use std::time::Duration;

use kira::backend::Backend;
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings};
use kira::track::{MainTrackBuilder, TrackHandle};
use kira::{AudioManagerSettings, Capacities, Decibels, Tween};

use samples::{MAX_RETAINED_BYTES, Samples};
use slots::{Id, Slots};
use voice::TrackedSound;

const SOUND_LIMIT: usize = 256;
const VOICE_LIMIT: usize = 32;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SoundHandle(Id);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct VoiceHandle(Id);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SoundClass {
    #[default]
    Effect,
    Music,
}

impl SoundClass {
    fn voice_limit(self) -> usize {
        match self {
            Self::Effect => 30,
            Self::Music => 2,
        }
    }

    fn track_index(self) -> usize {
        match self {
            Self::Effect => 0,
            Self::Music => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayOptions {
    pub gain: f32,
    pub rate: f64,
    pub pan: f32,
    pub looping: bool,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            gain: 1.0,
            rate: 1.0,
            pan: 0.0,
            looping: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioStatus {
    /// Native output initialized. Use `AudioSystem::native_health` for availability.
    Native,
    /// Headless silent no-op output: load and play calls succeed without audio hardware.
    Silent,
    Disabled,
    Closing,
    Closed,
    #[cfg(test)]
    Headless,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShutdownStatus {
    Complete,
    WorkerPanicked,
    Pending,
    Unconfirmed,
}

impl ShutdownStatus {
    pub fn confirmed(self) -> bool {
        matches!(self, Self::Complete | Self::WorkerPanicked)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceState {
    pub paused: bool,
    pub pause_requested: bool,
    pub position_seconds: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SoundInfo {
    pub class: SoundClass,
    pub sample_rate: u32,
    pub frames: usize,
    pub payload_bytes: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AudioStats {
    pub live_sounds: usize,
    pub retired_sounds: usize,
    pub retained_bytes: usize,
    /// Includes finished/stopped entries until their private witness expires.
    pub occupied_voices: usize,
    pub controllable_voices: usize,
}

#[derive(Debug, Default)]
pub struct PollReport {
    pub reclaimed_voices: usize,
    pub reclaimed_sounds: usize,
    pub stream_errors: usize,
    pub dropped_stream_errors: Option<u64>,
    pub last_stream_error: Option<String>,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum AudioError {
    InvalidPcm(&'static str),
    InvalidPlayback(&'static str),
    InvalidSpatial(&'static str),
    Limit(&'static str),
    Capacity(&'static str),
    ForeignHandle,
    StaleHandle,
    Unavailable,
    Closing,
    NativeSessionBusy,
    Backend(String),
    #[cfg(feature = "audio-files")]
    File(crate::assets::AssetError),
    #[cfg(feature = "audio-files")]
    UnsupportedFile(&'static str),
    #[cfg(feature = "audio-files")]
    Decode(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPcm(reason) => write!(f, "invalid PCM: {reason}"),
            Self::InvalidPlayback(reason) => write!(f, "invalid playback setting: {reason}"),
            Self::InvalidSpatial(reason) => write!(f, "invalid spatial audio input: {reason}"),
            Self::Limit(limit) => write!(f, "audio limit exceeded: {limit}"),
            Self::Capacity(reason) => write!(f, "audio capacity exhausted: {reason}"),
            Self::ForeignHandle => f.write_str("audio handle belongs to a different manager"),
            Self::StaleHandle => f.write_str("audio handle is stale"),
            Self::Unavailable => f.write_str("audio output is unavailable"),
            Self::Closing => f.write_str("audio session is closing or closed"),
            Self::NativeSessionBusy => {
                f.write_str("another native audio session is active or closing")
            }
            Self::Backend(reason) => write!(f, "audio backend: {reason}"),
            #[cfg(feature = "audio-files")]
            Self::File(error) => write!(f, "{error}"),
            #[cfg(feature = "audio-files")]
            Self::UnsupportedFile(reason) => write!(f, "unsupported audio file: {reason}"),
            #[cfg(feature = "audio-files")]
            Self::Decode(reason) => write!(f, "audio decode: {reason}"),
        }
    }
}

impl std::error::Error for AudioError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            #[cfg(feature = "audio-files")]
            Self::File(error) => Some(error),
            _ => None,
        }
    }
}

struct SoundRecord {
    samples: Samples,
    class: SoundClass,
    live: bool,
    #[cfg(feature = "audio-files")]
    source: Option<std::path::PathBuf>,
}

impl SoundRecord {
    fn info(&self) -> SoundInfo {
        SoundInfo {
            class: self.class,
            sample_rate: self.samples.rate,
            frames: self.samples.frames.len(),
            payload_bytes: self.samples.bytes(),
        }
    }
}

type SoundStore = Slots<SoundRecord, SOUND_LIMIT>;

enum VoiceBackend {
    Kira {
        control: StaticSoundHandle,
        lifetime: Weak<()>,
    },
    Silent {
        paused: bool,
        looping: bool,
    },
}

struct VoiceRecord {
    backend: VoiceBackend,
    class: SoundClass,
    stopped: bool,
    pause_requested: bool,
}

type VoiceStore = Slots<VoiceRecord, VOICE_LIMIT>;

impl VoiceRecord {
    fn visible(&self) -> bool {
        if self.stopped {
            return false;
        }
        match &self.backend {
            VoiceBackend::Kira { control, .. } => !matches!(
                control.state(),
                PlaybackState::Stopped | PlaybackState::Stopping
            ),
            VoiceBackend::Silent { .. } => true,
        }
    }
}

enum Output {
    #[cfg(not(target_arch = "wasm32"))]
    Native(Box<native::Native>),
    #[cfg(test)]
    Headless(Box<mix::Mixer<tests::Capture>>),
    Silent,
    Disabled,
}

impl Output {
    fn observe_native(&mut self) -> Option<NativeAudioHealth> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Native(session) => Some(session.health()),
            #[cfg(test)]
            Self::Headless(session) => session
                .manager
                .backend_mut()
                .native
                .as_ref()
                .map(|control| control.health),
            Self::Silent | Self::Disabled => None,
        }
    }

    fn shutdown(&mut self, timeout: Duration) -> ShutdownStatus {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Native(session) => session.shutdown(timeout),
            #[cfg(test)]
            Self::Headless(session) => {
                if let Some(control) = &mut session.manager.backend_mut().native {
                    control.shutdown_calls += 1;
                    control.shutdown
                } else {
                    ShutdownStatus::Complete
                }
            }
            Self::Silent | Self::Disabled => {
                let _ = timeout;
                ShutdownStatus::Complete
            }
        }
    }

    fn drain_native_errors(&mut self, report: &mut PollReport) {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Native(session) => {
                let backend = session.mixer.manager.backend_mut();
                health::drain_errors(report, backend.num_stream_errors_discarded(), || {
                    backend.pop_error()
                });
            }
            #[cfg(test)]
            Self::Headless(session) => {
                if let Some(control) = &mut session.manager.backend_mut().native {
                    health::drain_errors(report, control.dropped, || control.errors.pop_front());
                }
            }
            Self::Silent | Self::Disabled => {
                let _ = report;
            }
        }
    }

    fn tracks(&mut self) -> Option<&mut [Option<TrackHandle>; 2]> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Native(session) => Some(&mut session.mixer.tracks),
            #[cfg(test)]
            Self::Headless(session) => Some(&mut session.tracks),
            Self::Silent | Self::Disabled => None,
        }
    }

    fn set_level(&mut self, group: MixGroup, gain: f32) {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Native(session) => session.mixer.set_level(group, gain),
            #[cfg(test)]
            Self::Headless(session) => session.set_level(group, gain),
            Self::Silent | Self::Disabled => {
                let _ = (group, gain);
            }
        }
    }
}

/// The application-side owner of one sound store and its playback session.
pub struct AudioSystem {
    output: Output,
    sounds: SoundStore,
    voices: VoiceStore,
    mix: [MixSettings; 3],
    native_health: Option<NativeAudioHealth>,
    last_native_stream_error: Option<String>,
    dropped_native_stream_errors: Option<u64>,
    closing: bool,
    shutdown_result: Option<ShutdownStatus>,
}

impl AudioSystem {
    /// Opens the default device. OS initialization may block.
    pub fn open() -> Result<Self, AudioError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::open_native_with(manager_settings())
        }
        #[cfg(target_arch = "wasm32")]
        {
            Err(AudioError::Unavailable)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_native_with(
        settings: AudioManagerSettings<kira::backend::cpal::CpalBackend>,
    ) -> Result<Self, AudioError> {
        let mut system = Self::disabled()?;
        system.output = Output::Native(Box::new(native::Native::open_with(settings)?));
        // Install the session before adding tracks so a partial failure uses
        // AudioSystem's confirmed shutdown and abandonment path.
        if let Output::Native(session) = &mut system.output {
            session.mixer.initialize_tracks()?;
        }
        system.observe_native();
        Ok(system)
    }

    /// Opens the default device, falling back to [`Self::new_silent`] if no
    /// native audio output device is available.
    pub fn new_or_silent() -> Result<Self, AudioError> {
        Self::open().or_else(|_| Self::new_silent())
    }

    /// Creates a headless silent audio system that accepts sound loading and
    /// playback calls as clean no-ops without opening any OS audio device.
    pub fn new_silent() -> Result<Self, AudioError> {
        let mut system = Self::disabled()?;
        system.output = Output::Silent;
        Ok(system)
    }

    /// Creates a headless asset owner. Playback returns Unavailable.
    pub fn disabled() -> Result<Self, AudioError> {
        let owner = slots::owner()?;
        Ok(Self {
            output: Output::Disabled,
            sounds: SoundStore::new(owner),
            voices: Slots::new(owner),
            mix: [MixSettings::default(); 3],
            native_health: None,
            last_native_stream_error: None,
            dropped_native_stream_errors: None,
            closing: false,
            shutdown_result: None,
        })
    }

    /// Reaps an abandoned native shutdown if confirmed. Never waits for the worker.
    pub fn poll_abandoned_native_shutdown() -> Option<ShutdownStatus> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            native::collect_abandoned()
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    pub fn status(&self) -> AudioStatus {
        if self.shutdown_result.is_some() {
            return AudioStatus::Closed;
        }
        if self.closing {
            return AudioStatus::Closing;
        }
        if self.native_health.is_some() {
            return AudioStatus::Native;
        }
        match &self.output {
            #[cfg(not(target_arch = "wasm32"))]
            Output::Native(_) => AudioStatus::Native,
            #[cfg(test)]
            Output::Headless(_) => AudioStatus::Headless,
            Output::Silent => AudioStatus::Silent,
            Output::Disabled => AudioStatus::Disabled,
        }
    }

    /// Creates a sound from interleaved mono or left-right stereo samples.
    ///
    /// ```no_run
    /// use gamorama5000_engine::audio::{AudioSystem, SoundClass, PlayOptions};
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let mut audio = AudioSystem::open()?;
    /// let wave: Vec<f32> = (0..4800)
    ///     .map(|i| 0.03 * (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin())
    ///     .collect();
    /// let sound = audio.insert_pcm(48_000, 1, &wave, SoundClass::Effect)?;
    /// let voice = audio.play(sound, PlayOptions::default())?;
    /// audio.set_pan(voice, -0.5)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn insert_pcm(
        &mut self,
        rate: u32,
        channels: u8,
        input: &[f32],
        class: SoundClass,
    ) -> Result<SoundHandle, AudioError> {
        self.ensure_open()?;
        self.maintain();
        let id = self.sounds.reserve()?;
        let samples = samples::from_pcm(rate, channels, input, class, self.available_bytes())?;
        self.sounds.insert(
            id,
            SoundRecord {
                samples,
                class,
                live: true,
                #[cfg(feature = "audio-files")]
                source: None,
            },
        );
        Ok(SoundHandle(id))
    }

    /// Synthesizes a procedural [`crate::SfxSpec`] at 44,100 Hz mono and
    /// registers it as a [`SoundClass::Effect`].
    pub fn load_sfx(&mut self, spec: &crate::SfxSpec) -> Result<SoundHandle, AudioError> {
        const SFX_SAMPLE_RATE: u32 = 44_100;
        let samples = spec.synthesize_f32(SFX_SAMPLE_RATE);
        self.insert_pcm(SFX_SAMPLE_RATE, 1, &samples, SoundClass::Effect)
    }

    /// Decodes uncompressed 16-bit PCM RIFF/WAVE bytes (mono or stereo) in
    /// memory without requiring the `audio-files` feature or filesystem access.
    pub fn load_wav_bytes(
        &mut self,
        wav_bytes: &[u8],
        class: SoundClass,
    ) -> Result<SoundHandle, AudioError> {
        let (rate, channels, samples) = parse_pcm16_wav(wav_bytes)?;
        self.insert_pcm(rate, channels, &samples, class)
    }

    pub fn sound_info(&mut self, handle: SoundHandle) -> Result<SoundInfo, AudioError> {
        self.ensure_open()?;
        Ok(self.live_sound(handle)?.info())
    }

    /// Invalidates the handle immediately. Voices may keep using the samples.
    pub fn unload(&mut self, handle: SoundHandle) -> Result<(), AudioError> {
        self.ensure_open()?;
        self.live_sound(handle)?.live = false;
        self.maintain();
        Ok(())
    }

    pub fn stats(&self) -> AudioStats {
        let mut stats = AudioStats::default();
        for (_, sound) in self.sounds.iter() {
            stats.retained_bytes += sound.samples.bytes();
            stats.live_sounds += usize::from(sound.live);
            stats.retired_sounds += usize::from(!sound.live);
        }
        for (_, voice) in self.voices.iter() {
            stats.occupied_voices += 1;
            stats.controllable_voices += usize::from(voice.visible());
        }
        stats
    }

    /// Occupied slots for this class, including paused, stopping, and unreclaimed voices.
    pub fn occupied_voices(&self, class: SoundClass) -> usize {
        self.voices
            .iter()
            .filter(|(_, voice)| voice.class == class)
            .count()
    }

    /// Requests an independent voice. Success indicates admission to the backend.
    pub fn play(
        &mut self,
        handle: SoundHandle,
        options: PlayOptions,
    ) -> Result<VoiceHandle, AudioError> {
        self.ensure_open()?;
        validate_gain(options.gain)?;
        validate_rate(options.rate)?;
        validate_pan(options.pan)?;
        self.maintain();
        let (class, sample_rate, frames) = {
            let sound = self.live_sound(handle)?;
            (
                sound.class,
                sound.samples.rate,
                sound.samples.frames.clone(),
            )
        };
        if matches!(self.output, Output::Silent) {
            if self.occupied_voices(class) >= class.voice_limit() {
                // Reclaim finished/one-shot silent voices so long headless runs
                // firing many SFX never hit spurious voice-slot exhaustion.
                self.voices.retain(|voice| {
                    voice.class != class
                        || matches!(voice.backend, VoiceBackend::Silent { looping: true, .. })
                            && !voice.stopped
                });
            }
            if self.occupied_voices(class) >= class.voice_limit() {
                return Err(AudioError::Capacity("voice class"));
            }
            let id = self.voices.reserve()?;
            self.voices.insert(
                id,
                VoiceRecord {
                    backend: VoiceBackend::Silent {
                        paused: false,
                        looping: options.looping,
                    },
                    class,
                    stopped: false,
                    pause_requested: false,
                },
            );
            return Ok(VoiceHandle(id));
        }
        let data = StaticSoundData {
            sample_rate,
            frames,
            settings: StaticSoundSettings::new()
                .volume(db(options.gain))
                .playback_rate(options.rate)
                .panning(options.pan),
            slice: None,
        };
        let data = if options.looping {
            data.loop_region(..)
        } else {
            data
        };
        // Observe as close to submission as practical. The backend can
        // transition again between this read and the command enqueue.
        if self
            .observe_native()
            .is_some_and(|health| !health.is_available())
        {
            return Err(AudioError::Unavailable);
        }
        if self.occupied_voices(class) >= class.voice_limit() {
            return Err(AudioError::Capacity("voice class"));
        }
        let id = self.voices.reserve()?;
        let (control, lifetime) = self
            .output
            .tracks()
            .and_then(|tracks| tracks[class.track_index()].as_mut())
            .ok_or(AudioError::Unavailable)?
            .play(TrackedSound(data))
            .map_err(|_| AudioError::Capacity("backend sound slots"))?;
        self.voices.insert(
            id,
            VoiceRecord {
                backend: VoiceBackend::Kira { control, lifetime },
                class,
                stopped: false,
                pause_requested: false,
            },
        );
        Ok(VoiceHandle(id))
    }

    pub fn voice_state(&mut self, handle: VoiceHandle) -> Result<VoiceState, AudioError> {
        let voice = self.live_voice(handle)?;
        let (paused, position_seconds) = match &voice.backend {
            VoiceBackend::Kira { control, .. } => {
                (control.state() == PlaybackState::Paused, control.position())
            }
            VoiceBackend::Silent { paused, .. } => (*paused, 0.0),
        };
        Ok(VoiceState {
            paused,
            pause_requested: voice.pause_requested,
            position_seconds,
        })
    }

    /// Records the desired state. Poll submits changes after the prior transition.
    pub fn set_paused(&mut self, handle: VoiceHandle, paused: bool) -> Result<(), AudioError> {
        self.live_voice(handle)?.pause_requested = paused;
        Ok(())
    }

    /// Invalidates the external voice handle as soon as stop is requested.
    pub fn stop(&mut self, handle: VoiceHandle) -> Result<(), AudioError> {
        let voice = self.live_voice(handle)?;
        if let VoiceBackend::Kira { control, .. } = &mut voice.backend {
            control.stop(Tween::default());
        }
        voice.stopped = true;
        Ok(())
    }

    pub fn set_gain(&mut self, handle: VoiceHandle, gain: f32) -> Result<(), AudioError> {
        validate_gain(gain)?;
        if let VoiceBackend::Kira { control, .. } = &mut self.live_voice(handle)?.backend {
            control.set_volume(db(gain), Tween::default());
        }
        Ok(())
    }

    pub fn set_rate(&mut self, handle: VoiceHandle, rate: f64) -> Result<(), AudioError> {
        validate_rate(rate)?;
        if let VoiceBackend::Kira { control, .. } = &mut self.live_voice(handle)?.backend {
            control.set_playback_rate(rate, Tween::default());
        }
        Ok(())
    }

    pub fn set_pan(&mut self, handle: VoiceHandle, pan: f32) -> Result<(), AudioError> {
        validate_pan(pan)?;
        if let VoiceBackend::Kira { control, .. } = &mut self.live_voice(handle)?.backend {
            control.set_panning(pan, Tween::default());
        }
        Ok(())
    }

    pub fn set_looping(&mut self, handle: VoiceHandle, looping: bool) -> Result<(), AudioError> {
        match &mut self.live_voice(handle)?.backend {
            VoiceBackend::Kira { control, .. } => {
                control.set_loop_region(looping.then_some(kira::sound::Region::from(..)));
            }
            VoiceBackend::Silent {
                looping: silent_loop,
                ..
            } => {
                *silent_loop = looping;
            }
        }
        Ok(())
    }

    pub fn set_master_gain(&mut self, gain: f32) -> Result<(), AudioError> {
        self.set_group_gain(MixGroup::Master, gain)
    }

    /// Returns the application's remembered values, including when disabled.
    pub fn mix_settings(&self, group: MixGroup) -> MixSettings {
        self.mix[group.index()]
    }

    /// Sets the remembered gain. Disabled audio still accepts settings.
    pub fn set_group_gain(&mut self, group: MixGroup, gain: f32) -> Result<(), AudioError> {
        self.ensure_open()?;
        validate_gain(gain)?;
        let settings = &mut self.mix[group.index()];
        if settings.gain != gain {
            settings.gain = gain;
            if !settings.muted {
                self.output.set_level(group, gain);
            }
        }
        Ok(())
    }

    /// Mutes a group or restores its remembered gain with a backend ramp.
    pub fn set_group_muted(&mut self, group: MixGroup, muted: bool) -> Result<(), AudioError> {
        self.ensure_open()?;
        let settings = &mut self.mix[group.index()];
        if settings.muted != muted {
            settings.muted = muted;
            self.output
                .set_level(group, if muted { 0.0 } else { settings.gain });
        }
        Ok(())
    }

    /// Collects returned sounds without advancing the audio backend.
    pub fn poll(&mut self) -> PollReport {
        Self::poll_abandoned_native_shutdown();
        if self.closing {
            let mut report = PollReport::default();
            self.drain_errors(&mut report);
            self.shutdown_with_report(Duration::ZERO, Some(&mut report));
            return report;
        }

        let mut report = self.maintain();
        self.drain_errors(&mut report);
        self.poll_terminal_output(&mut report);
        report
    }

    fn drain_errors(&mut self, report: &mut PollReport) {
        self.output.drain_native_errors(report);
        if let Some(error) = &report.last_stream_error {
            self.last_native_stream_error = Some(error.clone());
        }
        if report.dropped_stream_errors.is_some() {
            self.dropped_native_stream_errors = report.dropped_stream_errors;
        }
        report.dropped_stream_errors = self.dropped_native_stream_errors;
    }

    // Internal admission can reclaim slots without consuming diagnostics.
    fn maintain(&mut self) -> PollReport {
        let mut report = PollReport::default();
        // An unavailable attached session retains all of its occupancy and
        // protective owners. Terminal collection waits for both confirmations.
        if self
            .observe_native()
            .is_some_and(|health| !health.is_available())
        {
            return report;
        }
        if let Some(tracks) = self.output.tracks() {
            for track in tracks.iter_mut().flatten() {
                track.collect_finished_sounds();
            }
        }
        self.voices.retain(|voice| {
            let keep = match &voice.backend {
                VoiceBackend::Kira { lifetime, .. } => lifetime.strong_count() != 0,
                VoiceBackend::Silent { looping, .. } => *looping && !voice.stopped,
            };
            report.reclaimed_voices += usize::from(!keep);
            keep
        });
        self.reclaim_sounds(&mut report);
        for voice in self.voices.iter_mut().filter(|voice| voice.visible()) {
            match &mut voice.backend {
                VoiceBackend::Kira { control, .. } => {
                    match (voice.pause_requested, control.state()) {
                        (true, PlaybackState::Playing) => control.pause(Tween::default()),
                        (false, PlaybackState::Paused) => control.resume(Tween::default()),
                        _ => {}
                    }
                }
                VoiceBackend::Silent { paused, .. } => {
                    *paused = voice.pause_requested;
                }
            }
        }
        report
    }

    fn reclaim_sounds(&mut self, report: &mut PollReport) {
        self.sounds.retain(|sound| {
            let keep = sound.live || Arc::strong_count(&sound.samples.frames) != 1;
            report.reclaimed_sounds += usize::from(!keep);
            keep
        });
    }

    /// Stops new work and waits up to the given duration. Poll with zero in updates.
    pub fn shutdown(&mut self, timeout: Duration) -> ShutdownStatus {
        self.shutdown_with_report(timeout, None)
    }

    fn shutdown_with_report(
        &mut self,
        timeout: Duration,
        mut report: Option<&mut PollReport>,
    ) -> ShutdownStatus {
        if let Some(status) = self.shutdown_result {
            return status;
        }
        self.closing = true;
        let status = self.teardown_output(timeout);
        if status.confirmed() {
            self.output = Output::Disabled;
            self.voices.retain(|_| {
                if let Some(report) = report.as_deref_mut() {
                    report.reclaimed_voices += 1;
                }
                false
            });
            self.sounds.retain(|_| {
                if let Some(report) = report.as_deref_mut() {
                    report.reclaimed_sounds += 1;
                }
                false
            });
            self.shutdown_result = Some(status);
        }
        status
    }

    fn ensure_open(&self) -> Result<(), AudioError> {
        if self.closing {
            Err(AudioError::Closing)
        } else {
            Ok(())
        }
    }

    fn available_bytes(&self) -> usize {
        MAX_RETAINED_BYTES - self.stats().retained_bytes
    }

    fn live_sound(&mut self, handle: SoundHandle) -> Result<&mut SoundRecord, AudioError> {
        let sound = self.sounds.get_mut(handle.0)?;
        if sound.live {
            Ok(sound)
        } else {
            Err(AudioError::StaleHandle)
        }
    }

    fn live_voice(&mut self, handle: VoiceHandle) -> Result<&mut VoiceRecord, AudioError> {
        self.ensure_open()?;
        let voice = self.voices.get_mut(handle.0)?;
        if voice.visible() {
            Ok(voice)
        } else {
            Err(AudioError::StaleHandle)
        }
    }
}

impl Drop for AudioSystem {
    fn drop(&mut self) {
        if self.shutdown(Duration::ZERO).confirmed() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Output::Native(session) = std::mem::replace(&mut self.output, Output::Disabled) {
            let samples = std::mem::replace(&mut self.sounds, SoundStore::new(0));
            let voices = std::mem::replace(&mut self.voices, VoiceStore::new(0));
            session.retain_for_shutdown(voices, samples);
        }
    }
}

fn db(gain: f32) -> Decibels {
    if gain == 0.0 {
        Decibels::SILENCE
    } else {
        Decibels(20.0 * gain.log10())
    }
}

fn validate_gain(gain: f32) -> Result<(), AudioError> {
    if (0.0..=1.0).contains(&gain) {
        Ok(())
    } else {
        Err(AudioError::InvalidPlayback("gain must be in [0, 1]"))
    }
}

fn validate_pan(pan: f32) -> Result<(), AudioError> {
    if (-1.0..=1.0).contains(&pan) {
        Ok(())
    } else {
        Err(AudioError::InvalidPlayback("pan must be in [-1, 1]"))
    }
}

fn validate_rate(rate: f64) -> Result<(), AudioError> {
    if (0.25..=4.0).contains(&rate) {
        Ok(())
    } else {
        Err(AudioError::InvalidPlayback("rate must be in [0.25, 4]"))
    }
}

fn parse_pcm16_wav(bytes: &[u8]) -> Result<(u32, u8, Vec<f32>), AudioError> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(AudioError::InvalidPcm("expected RIFF/WAVE header"));
    }
    let mut offset = 12usize;
    let mut fmt_info: Option<(u16, u16, u32, u16)> = None;
    let mut data_slice: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let payload_start = offset + 8;
        let payload_end = payload_start
            .checked_add(size)
            .filter(|&end| end <= bytes.len())
            .ok_or(AudioError::InvalidPcm("truncated WAV chunk"))?;
        let chunk = &bytes[payload_start..payload_end];
        if id == b"fmt " && chunk.len() >= 16 {
            let format = u16::from_le_bytes([chunk[0], chunk[1]]);
            let channels = u16::from_le_bytes([chunk[2], chunk[3]]);
            let rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let bits = u16::from_le_bytes([chunk[14], chunk[15]]);
            fmt_info = Some((format, channels, rate, bits));
        } else if id == b"data" {
            data_slice = Some(chunk);
            break;
        }
        // WAV chunks are word-aligned (padded to even byte count).
        offset = payload_end.saturating_add(size & 1);
    }
    let (format, channels, rate, bits) =
        fmt_info.ok_or(AudioError::InvalidPcm("WAV missing fmt chunk"))?;
    if format != 1 || bits != 16 || !(1..=2).contains(&channels) {
        return Err(AudioError::InvalidPcm(
            "WAV must be uncompressed 16-bit mono or stereo PCM",
        ));
    }
    let data = data_slice.ok_or(AudioError::InvalidPcm("WAV missing data chunk"))?;
    if !data.len().is_multiple_of(2 * usize::from(channels)) {
        return Err(AudioError::InvalidPcm("incomplete PCM16 WAV sample frame"));
    }
    let samples: Vec<f32> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| {
            let raw = i16::from_le_bytes(pair);
            (f32::from(raw) / 32_768.0).clamp(-1.0, 1.0)
        })
        .collect();
    Ok((rate, channels as u8, samples))
}

fn manager_settings<B: Backend>() -> AudioManagerSettings<B>
where
    B::Settings: Default,
{
    AudioManagerSettings {
        main_track_builder: MainTrackBuilder::new().sound_capacity(0),
        capacities: Capacities {
            sub_track_capacity: 2,
            send_track_capacity: 0,
            clock_capacity: 0,
            modulator_capacity: 0,
            listener_capacity: 0,
        },
        ..Default::default()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn shutdown_status(status: kira::backend::cpal::ShutdownStatus) -> ShutdownStatus {
    use kira::backend::cpal::ShutdownStatus as Kira;
    match status {
        Kira::Complete => ShutdownStatus::Complete,
        Kira::WorkerPanicked => ShutdownStatus::WorkerPanicked,
        Kira::Pending => ShutdownStatus::Pending,
        Kira::Unconfirmed => ShutdownStatus::Unconfirmed,
    }
}
