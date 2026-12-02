use gamorama5000_engine::audio::{
    AudioError, AudioSystem, PlayOptions, SoundClass, SoundHandle, VoiceHandle, VoiceState,
};
use gamorama5000_engine::{InputState, Key};

use super::RATE;

pub(super) struct Music {
    sounds: [SoundHandle; 2],
    selected: usize,
    current: Option<VoiceHandle>,
    fade_out: Option<VoiceHandle>,
    fade_progress: f32,
    paused: bool,
}

impl Music {
    pub fn register(audio: &mut AudioSystem) -> Result<Self, AudioError> {
        let a = register_tune(audio, [261.63, 329.63, 392.0, 329.63])?;
        let b = register_tune(audio, [220.0, 261.63, 329.63, 392.0])?;
        Ok(Self {
            sounds: [a, b],
            selected: 0,
            current: None,
            fade_out: None,
            fade_progress: 1.0,
            paused: false,
        })
    }

    pub fn active(&self) -> bool {
        self.current.is_some()
    }

    pub fn observed(&self, audio: &mut AudioSystem) -> Option<VoiceState> {
        audio.voice_state(self.current?).ok()
    }

    pub fn stop(&mut self, audio: &mut AudioSystem) {
        for voice in [self.current.take(), self.fade_out.take()]
            .into_iter()
            .flatten()
        {
            let _ = audio.stop(voice);
        }
        self.paused = false;
    }

    fn play(
        &self,
        audio: &mut AudioSystem,
        track: usize,
        looping: bool,
        gain: f32,
    ) -> Result<VoiceHandle, AudioError> {
        audio.play(
            self.sounds[track],
            PlayOptions {
                gain,
                looping,
                ..PlayOptions::default()
            },
        )
    }

    pub fn update(&mut self, elapsed: f32, input: &InputState, audio: &mut AudioSystem) {
        if self
            .current
            .is_some_and(|voice| audio.voice_state(voice).is_err())
        {
            self.current = None;
        }
        if input.is_key_pressed(Key::X) {
            self.stop(audio);
            println!("Spatial music stop requested");
            return;
        }
        let start_loop = input.is_key_pressed(Key::M);
        if !self.active() && (start_loop || input.is_key_pressed(Key::B)) {
            match self.play(audio, self.selected, start_loop, 0.8) {
                Ok(voice) => {
                    self.current = Some(voice);
                    self.paused = false;
                    println!(
                        "Spatial music start | loop={start_loop} track={}",
                        self.selected + 1
                    );
                }
                Err(error) => eprintln!("Spatial music unavailable: {error}"),
            }
        }
        let Some(current) = self.current else {
            return;
        };
        if input.is_key_pressed(Key::Space) {
            self.paused = !self.paused;
            for voice in [Some(current), self.fade_out].into_iter().flatten() {
                let _ = audio.set_paused(voice, self.paused);
            }
            println!("Spatial music pause requested | paused={}", self.paused);
        }
        if !self.paused && self.fade_out.is_none() && input.is_key_pressed(Key::N) {
            let next = 1 - self.selected;
            match self.play(audio, next, true, 0.0) {
                Ok(voice) => {
                    self.fade_out = Some(current);
                    self.current = Some(voice);
                    self.selected = next;
                    self.fade_progress = 0.0;
                    println!("Spatial music crossfade started | track={}", next + 1);
                }
                Err(error) => eprintln!("Spatial music crossfade rejected: {error}"),
            }
        }
        if !self.paused
            && let Some(old) = self.fade_out
        {
            self.fade_progress = (self.fade_progress + elapsed / 0.75).min(1.0);
            let _ = audio.set_gain(old, 0.8 * (1.0 - self.fade_progress));
            if let Some(new) = self.current {
                let _ = audio.set_gain(new, 0.8 * self.fade_progress);
            }
            if self.fade_progress >= 1.0 {
                let _ = audio.stop(old);
                self.fade_out = None;
                println!("Spatial music crossfade complete");
            }
        }
    }
}

fn register_tune(audio: &mut AudioSystem, melody: [f32; 4]) -> Result<SoundHandle, AudioError> {
    let phrase = melody
        .into_iter()
        .cycle()
        .take(8)
        .flat_map(|frequency| {
            (0..RATE / 4).map(move |frame| {
                let time = frame as f32 / RATE as f32;
                let envelope = (time / 0.015).min(1.0) * ((0.25 - time) / 0.06).min(1.0);
                let phase = std::f32::consts::TAU * frequency * time;
                envelope * (phase.sin() * 0.065 + (2.0 * phase).sin() * 0.016)
            })
        })
        .collect::<Vec<_>>();
    audio.insert_pcm(RATE, 1, &phrase, SoundClass::Music)
}
