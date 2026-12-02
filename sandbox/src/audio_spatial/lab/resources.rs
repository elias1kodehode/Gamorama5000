use gamorama5000_engine::audio::{AudioSystem, PlayOptions, SoundClass, SoundHandle, VoiceHandle};
use gamorama5000_engine::{InputState, Key};

use super::{probes::register_shared, report_counts};

#[derive(Default)]
pub(super) struct Bank {
    effect: Option<SoundHandle>,
    music: Option<SoundHandle>,
    effects: Vec<VoiceHandle>,
    music_voices: Vec<VoiceHandle>,
    selected: usize,
}

impl Bank {
    fn add(&mut self, audio: &mut AudioSystem, class: SoundClass, attempts: usize) {
        let (asset, voices) = match class {
            SoundClass::Effect => (&mut self.effect, &mut self.effects),
            SoundClass::Music => (&mut self.music, &mut self.music_voices),
        };
        let mut admitted = 0;
        for _ in 0..attempts {
            let Some(sound) = *asset else {
                break;
            };
            match audio.play(
                sound,
                PlayOptions {
                    gain: 0.025,
                    looping: true,
                    ..Default::default()
                },
            ) {
                Ok(voice) => {
                    voices.push(voice);
                    admitted += 1;
                }
                Err(error) => {
                    println!("Lab bank {class:?} rejected | {error}");
                    break;
                }
            }
        }
        println!("Lab bank {class:?} added={admitted}");
        report_counts(audio, "bank");
    }

    pub fn register(&mut self, audio: &mut AudioSystem) {
        for (asset, class) in [
            (&mut self.effect, SoundClass::Effect),
            (&mut self.music, SoundClass::Music),
        ] {
            if asset.is_none() {
                match register_shared(audio, class) {
                    Ok(sound) => *asset = Some(sound),
                    Err(error) => println!("Lab bank {class:?} asset rejected | {error}"),
                }
            }
        }
    }

    fn stop(&mut self, audio: &mut AudioSystem) {
        for voice in self.effects.drain(..).chain(self.music_voices.drain(..)) {
            let _ = audio.stop(voice);
        }
        self.selected = 0;
        report_counts(audio, "stopped");
    }

    pub fn clear(&mut self, audio: &mut AudioSystem) {
        self.stop(audio);
        for sound in [self.effect.take(), self.music.take()]
            .into_iter()
            .flatten()
        {
            let _ = audio.unload(sound);
        }
    }

    pub fn controls(&mut self, audio: &mut AudioSystem, input: &InputState) {
        self.effects
            .retain(|&voice| audio.voice_state(voice).is_ok());
        self.music_voices
            .retain(|&voice| audio.voice_state(voice).is_ok());
        let pressed = |key| input.is_key_pressed(key);
        if pressed(Key::Backspace) {
            self.stop(audio);
            return;
        }
        if pressed(Key::U)
            && let Some(sound) = self.effect.take()
        {
            let _ = audio.unload(sound);
            report_counts(audio, "unloaded effects asset");
        }
        if pressed(Key::B) {
            self.register(audio);
            report_counts(audio, "registered bank assets");
        }
        for (fill, one, class, limit) in [
            (Key::F, Key::T, SoundClass::Effect, 30_usize),
            (Key::G, Key::Y, SoundClass::Music, 2),
        ] {
            if pressed(fill) {
                self.add(
                    audio,
                    class,
                    limit.saturating_sub(audio.occupied_voices(class)),
                );
            } else if pressed(one) {
                self.add(audio, class, 1);
            }
        }
        if !self.effects.is_empty() {
            self.selected %= self.effects.len();
            if pressed(Key::Tab) {
                self.selected = (self.selected + 1) % self.effects.len();
            }
            let voice = self.effects[self.selected];
            if pressed(Key::Space)
                && let Ok(state) = audio.voice_state(voice)
            {
                let _ = audio.set_paused(voice, !state.pause_requested);
                println!(
                    "Lab bank selected={} pause_requested={}",
                    self.selected, !state.pause_requested
                );
            }
        }
    }

    pub fn selected(
        &self,
        audio: &mut AudioSystem,
    ) -> Option<gamorama5000_engine::audio::VoiceState> {
        audio.voice_state(*self.effects.get(self.selected)?).ok()
    }
}
