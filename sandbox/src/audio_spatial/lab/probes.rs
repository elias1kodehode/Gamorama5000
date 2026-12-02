use gamorama5000_engine::audio::{AudioError, AudioSystem, PlayOptions, SoundClass, SoundHandle};
use gamorama5000_engine::{Draw2d, InputState, Key};

use super::super::{RATE, blue, gold, neutral};

#[derive(Clone, Copy, Debug)]
pub(super) enum Probe {
    LeftPcm,
    Mono,
    RightPcm,
    PanLeft,
    PanRight,
    File,
}

pub(super) struct Probes {
    pub mono: SoundHandle,
    left: SoundHandle,
    right: SoundHandle,
    file: Option<SoundHandle>,
    pub pending: Option<Probe>,
    pub last: Option<Probe>,
}

impl Probes {
    pub fn register(audio: &mut AudioSystem) -> Result<Self, Box<dyn std::error::Error>> {
        let samples = tone();
        let mono = audio.insert_pcm(RATE, 1, &samples, SoundClass::Effect)?;
        let left = audio.insert_pcm(RATE, 2, &stereo(&samples, true), SoundClass::Effect)?;
        let right = audio.insert_pcm(RATE, 2, &stereo(&samples, false), SoundClass::Effect)?;
        #[cfg(feature = "audio-files")]
        let file = {
            use gamorama5000_engine::assets::{AssetPath, AssetRoot};
            let root =
                AssetRoot::open(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"))?;
            let path = AssetPath::new("audio/chime.wav")?;
            let (sound, info) = audio.load_sound(&root, path, SoundClass::Effect)?;
            let (cached, hit) = audio.load_sound(&root, path, SoundClass::Effect)?;
            println!(
                "Lab WAV asset | bytes={} cache_reused={}",
                info.encoded_bytes,
                cached == sound && hit.cache_hit
            );
            Some(sound)
        };
        #[cfg(not(feature = "audio-files"))]
        let file = None;
        Ok(Self {
            mono,
            left,
            right,
            file,
            pending: None,
            last: None,
        })
    }

    pub fn request(input: &InputState) -> Option<Probe> {
        [
            (Key::Digit4, Probe::LeftPcm),
            (Key::Digit5, Probe::Mono),
            (Key::Digit6, Probe::RightPcm),
            (Key::Digit7, Probe::PanLeft),
            (Key::Digit9, Probe::PanRight),
            (Key::F4, Probe::File),
        ]
        .into_iter()
        .find_map(|(key, probe)| input.is_key_pressed(key).then_some(probe))
    }

    pub fn dispatch(
        &mut self,
        audio: &mut AudioSystem,
    ) -> Option<gamorama5000_engine::audio::VoiceHandle> {
        // Wait for both previous modes and previously requested probes to release their slots.
        if audio.stats().occupied_voices != 0 {
            return None;
        }
        let probe = self.pending.take()?;
        let (sound, pan) = match probe {
            Probe::LeftPcm => (self.left, 0.0),
            Probe::Mono => (self.mono, 0.0),
            Probe::RightPcm => (self.right, 0.0),
            Probe::PanLeft => (self.mono, -1.0),
            Probe::PanRight => (self.mono, 1.0),
            Probe::File => {
                let Some(file) = self.file else {
                    println!("Lab WAV probe requires audio-files");
                    return None;
                };
                (file, 0.0)
            }
        };
        self.last = Some(probe);
        match audio.play(
            sound,
            PlayOptions {
                pan,
                ..Default::default()
            },
        ) {
            Ok(voice) => {
                println!("Lab channel {probe:?} admitted");
                Some(voice)
            }
            Err(error) => {
                println!("Lab channel {probe:?} rejected | {error}");
                None
            }
        }
    }

    pub fn draw(&self, draw: &mut Draw2d) {
        let (w, h) = draw.viewport_size();
        let (left, right) = match self.last {
            Some(Probe::LeftPcm | Probe::PanLeft) => (true, false),
            Some(Probe::RightPcm | Probe::PanRight) => (false, true),
            Some(_) => (true, true),
            None => (false, false),
        };
        for (x, on) in [(w * 0.35, left), (w * 0.65, right)] {
            draw.stroke_rectangle(x - 54.0, h * 0.48 - 54.0, 108.0, 108.0, 2.0, neutral());
            if on {
                draw.fill_circle(x, h * 0.48, 36.0, blue());
            }
            if self.pending.is_some() {
                draw.fill_rectangle(x - 18.0, h * 0.48 + 71.0, 36.0, 4.0, gold());
            }
        }
    }
}

fn stereo(samples: &[f32], left: bool) -> Vec<f32> {
    samples
        .iter()
        .flat_map(|&s| if left { [s, 0.0] } else { [0.0, s] })
        .collect()
}

pub(super) fn tone() -> Vec<f32> {
    (0..RATE * 2 / 5)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let envelope = (t / 0.01).min(1.0) * ((0.4 - t) / 0.03).clamp(0.0, 1.0);
            0.07 * envelope * (std::f32::consts::TAU * 420.0 * t).sin()
        })
        .collect()
}

pub(super) fn register_shared(
    audio: &mut AudioSystem,
    class: SoundClass,
) -> Result<SoundHandle, AudioError> {
    audio.insert_pcm(RATE, 1, &tone(), class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_fixtures_share_the_same_samples_and_only_the_selected_channel() {
        let mono = tone();
        let left = stereo(&mono, true);
        let right = stereo(&mono, false);
        assert_eq!(mono.len(), 19_200);
        assert!(mono.iter().any(|sample| sample.abs() > 0.05));
        assert!(mono.iter().all(|sample| sample.abs() <= 0.07));
        for (index, sample) in mono.into_iter().enumerate() {
            assert_eq!(&left[2 * index..2 * index + 2], &[sample, 0.0]);
            assert_eq!(&right[2 * index..2 * index + 2], &[0.0, sample]);
        }
    }
}
