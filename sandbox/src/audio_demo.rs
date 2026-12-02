use std::error::Error;
use std::f32::consts::TAU;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::audio::{
    AudioError, AudioStatus, AudioSystem, PlayOptions, ShutdownStatus, SoundClass, SoundHandle,
    VoiceHandle,
};
use gamorama5000_engine::{ApplicationError, Color, Draw2d, InputState, Key, WindowConfig, run};

const RATE: u32 = 48_000;

struct Demo {
    audio: AudioSystem,
    sounds: [Option<SoundHandle>; 6],
    active: Vec<VoiceHandle>,
    looped: Option<VoiceHandle>,
    paused: bool,
    gain: f32,
    pan: f32,
    last_counts: (usize, usize),
    observed_pause: Option<bool>,
}

impl Demo {
    fn prepare(mut audio: AudioSystem) -> Result<Self, AudioError> {
        let mut sounds = [None; 6];
        let mut noise = 0x231abba1_u32;
        for (index, seconds) in [0.18, 0.25, 0.16, 0.5].into_iter().enumerate() {
            let count = (seconds * RATE as f32) as usize;
            let data = (0..count)
                .map(|i| {
                    let time = i as f32 / RATE as f32;
                    let envelope =
                        (time / 0.01).min(1.0) * ((seconds - time) / 0.04).clamp(0.0, 1.0);
                    let value = match index {
                        0 => (TAU
                            * if time < 0.076 {
                                660.0 * time
                            } else {
                                660.0 * 0.076 + 990.0 * (time - 0.076)
                            })
                        .sin(),
                        1 => (TAU * (1120.0 * time - 1450.0 * time * time)).sin(),
                        2 => {
                            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                            (f32::from((noise >> 16) as u16) / 32768.0 - 1.0) * (-22.0 * time).exp()
                        }
                        _ => (TAU * 220.0 * time).sin(),
                    };
                    envelope * value * if index == 3 { 0.025 } else { 0.08 }
                })
                .collect::<Vec<_>>();
            sounds[if index == 3 { 5 } else { index }] =
                Some(audio.insert_pcm(RATE, 1, &data, SoundClass::Effect)?);
        }
        #[cfg(feature = "audio-files")]
        {
            use gamorama5000_engine::assets::{AssetPath, AssetRoot};
            let root = AssetRoot::open("sandbox/assets").map_err(AudioError::File)?;
            for (index, path) in ["audio/chime.wav", "audio/chime.ogg"]
                .into_iter()
                .enumerate()
            {
                let key = AssetPath::new(path).map_err(AudioError::File)?;
                let (handle, stats) = audio.load_sound(&root, key, SoundClass::Effect)?;
                let info = audio.sound_info(handle)?;
                let (cached, cache) = audio.load_sound(&root, key, SoundClass::Effect)?;
                assert_eq!(cached, handle);
                println!(
                    "Audio load: {path} encoded={} decoded={} frames={} rate={} read_us={} decode_us={} cache_hit={}",
                    stats.encoded_bytes,
                    info.payload_bytes,
                    info.frames,
                    info.sample_rate,
                    stats.read.as_micros(),
                    stats.decode.as_micros(),
                    cache.cache_hit
                );
                sounds[3 + index] = Some(handle);
            }
        }
        if audio.status() == AudioStatus::Native {
            audio.set_master_gain(0.5)?;
        }
        println!("Audio startup: {:?} {:?}", audio.status(), audio.stats());
        Ok(Self {
            audio,
            sounds,
            active: Vec::with_capacity(32),
            looped: None,
            paused: false,
            gain: 0.5,
            pan: 0.0,
            last_counts: (0, 0),
            observed_pause: None,
        })
    }

    fn play(&mut self, index: usize, looping: bool) -> Option<VoiceHandle> {
        let Some(sound) = self.sounds[index] else {
            println!("Audio file playback requires audio-files");
            return None;
        };
        let started = Instant::now();
        match self.audio.play(
            sound,
            PlayOptions {
                pan: self.pan,
                looping,
                ..Default::default()
            },
        ) {
            Ok(voice) => {
                self.active.push(voice);
                println!(
                    "Audio play: sound={} looping={looping} request_us={}",
                    index + 1,
                    started.elapsed().as_micros()
                );
                Some(voice)
            }
            Err(error) => {
                println!("Audio play rejected: {error}");
                None
            }
        }
    }

    fn stop_all(&mut self) {
        for voice in self.active.drain(..) {
            let _ = self.audio.stop(voice);
        }
        self.looped = None;
        self.paused = false;
        println!("Audio stop all");
    }

    fn update(&mut self, input: &InputState, draw: &mut Draw2d) {
        let report = self.audio.poll();
        if let Some(error) = report.last_stream_error {
            println!("Audio stream diagnostics: {} {error}", report.stream_errors);
        }
        self.active
            .retain(|&voice| self.audio.voice_state(voice).is_ok());
        for (index, key) in [
            Key::Digit1,
            Key::Digit2,
            Key::Digit3,
            Key::Digit4,
            Key::Digit5,
        ]
        .into_iter()
        .enumerate()
        {
            if input.is_key_pressed(key) {
                self.play(index, false);
            }
        }
        if input.is_key_pressed(Key::L) {
            if let Some(voice) = self.looped.take() {
                let _ = self.audio.stop(voice);
                println!("Audio loop stopped");
            } else {
                self.looped = self.play(5, true);
            }
            self.paused = false;
        }
        if input.is_key_pressed(Key::Space)
            && let Some(voice) = self.looped
        {
            self.paused = !self.paused;
            if self.audio.set_paused(voice, self.paused).is_ok() {
                println!("Audio pause requested: {}", self.paused);
            }
        }
        if input.is_key_pressed(Key::X) || input.is_key_pressed(Key::R) {
            self.stop_all();
        }
        if input.is_key_pressed(Key::R) {
            self.pan = 0.0;
            self.gain = 0.5;
        }
        let gain_change = f32::from(
            i8::from(input.is_key_pressed(Key::ArrowUp))
                - i8::from(input.is_key_pressed(Key::ArrowDown)),
        );
        if gain_change != 0.0 || input.is_key_pressed(Key::R) {
            self.gain = (self.gain + gain_change * 0.1).clamp(0.0, 1.0);
            if self.audio.set_master_gain(self.gain).is_ok() {
                println!("Audio master gain: {:.2}", self.gain);
            }
        }
        let pan_change = f32::from(
            i8::from(input.is_key_pressed(Key::ArrowRight))
                - i8::from(input.is_key_pressed(Key::ArrowLeft)),
        );
        if pan_change != 0.0 {
            self.pan = (self.pan + pan_change * 0.25).clamp(-1.0, 1.0);
            if let Some(voice) = self.looped {
                let _ = self.audio.set_pan(voice, self.pan);
            }
            println!("Audio pan: {:.2}", self.pan);
        }
        if input.is_key_pressed(Key::F2) {
            controls();
        }

        let paused = self
            .looped
            .and_then(|voice| self.audio.voice_state(voice).ok())
            .map(|state| state.paused);
        if paused != self.observed_pause {
            if let Some(paused) = paused {
                println!("Audio pause observed: {paused}");
            }
            self.observed_pause = paused;
        }
        let stats = self.audio.stats();
        let counts = (stats.occupied_voices, stats.controllable_voices);
        if counts != self.last_counts {
            let observed = self
                .looped
                .and_then(|voice| self.audio.voice_state(voice).ok());
            println!(
                "Audio status: occupied={} controllable={} retained={} loop={observed:?}",
                counts.0,
                counts.1,
                stats.live_sounds + stats.retired_sounds
            );
            self.last_counts = counts;
        }
        draw.set_clear_color(Color::rgba(0.035, 0.05, 0.08, 1.0));
        let enabled = self.audio.status() == AudioStatus::Native;
        let blue = Color::rgba(0.14, 0.48, 0.84, 1.0);
        let gold = Color::rgba(0.88, 0.59, 0.13, 1.0);
        draw.fill_rectangle(36.0, 48.0, 300.0, 24.0, Color::rgba(0.23, 0.25, 0.30, 1.0));
        if enabled {
            draw.fill_rectangle(36.0, 48.0, 300.0 * self.gain, 24.0, blue);
        }
        draw.fill_circle(186.0 + 128.0 * self.pan, 124.0, 12.0, gold);
        for index in 0..stats.controllable_voices {
            draw.fill_rectangle(
                36.0 + (index % 16) as f32 * 28.0,
                186.0 + (index / 16) as f32 * 28.0,
                20.0,
                20.0,
                blue,
            );
        }
    }
}

fn controls() {
    println!(
        "Audio | 1 coin | 2 laser | 3 impact | 4 WAV | 5 Vorbis | L loop | Space pause/resume | X stop | arrows gain/pan | R reset | F2 help"
    );
}

pub(super) fn open_audio(
    args: impl Iterator<Item = OsString>,
) -> Result<AudioSystem, Box<dyn Error>> {
    let mut disabled = false;
    let mut strict = false;
    for arg in args {
        match arg.to_str() {
            Some("--disabled-audio") => disabled = true,
            Some("--strict-audio") => strict = true,
            _ => return Err(format!("Unknown audio option {arg:?}").into()),
        }
    }
    if strict && disabled {
        return Err("Choose either disabled or strict audio".into());
    }
    let result = if disabled {
        AudioSystem::disabled()
    } else {
        AudioSystem::open().or_else(|error| {
            if strict {
                return Err(error);
            }
            eprintln!("Audio disabled: {error}");
            AudioSystem::disabled()
        })
    };
    Ok(result?)
}

pub(super) fn run_demo(mut config: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    config.title = "Gamorama5000 Audio".into();
    let result = open_audio(args).and_then(|audio| Ok(Demo::prepare(audio)?));
    let mut demo = match result {
        Ok(demo) => demo,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    controls();
    let result = run(config, |_, input, draw| demo.update(input, draw));
    finish(&mut demo.audio, result)
}

pub(super) fn finish(audio: &mut AudioSystem, result: Result<(), ApplicationError>) -> ExitCode {
    let started = Instant::now();
    let shutdown = audio.shutdown(Duration::from_millis(150));
    println!(
        "Audio shutdown: {shutdown:?} elapsed_us={}",
        started.elapsed().as_micros()
    );
    if shutdown != ShutdownStatus::Complete {
        eprintln!("Audio did not close normally: {shutdown:?}");
        return ExitCode::FAILURE;
    }
    crate::exit_with(result)
}
