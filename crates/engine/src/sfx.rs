//! Pure-Rust, deterministic procedural retro SFX synthesizer and WAV encoder.
//!
//! Available under both `--no-default-features` and `--all-features` so sound
//! synthesis can be generated and tested without audio hardware.

#![forbid(unsafe_code)]

use std::f64::consts::TAU;

const MAX_DURATION_SECONDS: f64 = 15.0;
const MAX_SAMPLE_RATE: u32 = 192_000;

/// Oscillator waveform used by [`SfxSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Square,
    Triangle,
    Sawtooth,
    /// Deterministic seeded pseudo-random noise (stepped at the active frequency).
    Noise,
}

/// Parametric retro sound-effect specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SfxSpec {
    pub waveform: Waveform,
    pub duration_seconds: f64,
    pub start_freq_hz: f64,
    pub end_freq_hz: f64,
    pub attack_seconds: f64,
    pub decay_seconds: f64,
    pub volume: f32,
    pub seed: u64,
}

impl Default for SfxSpec {
    fn default() -> Self {
        Self::ui_click()
    }
}

impl SfxSpec {
    /// Descending square-wave laser zap.
    pub const fn laser() -> Self {
        Self {
            waveform: Waveform::Square,
            duration_seconds: 0.16,
            start_freq_hz: 1100.0,
            end_freq_hz: 220.0,
            attack_seconds: 0.004,
            decay_seconds: 0.14,
            volume: 0.35,
            seed: 1,
        }
    }

    /// Rising triangle-wave jump sweep.
    pub const fn jump() -> Self {
        Self {
            waveform: Waveform::Triangle,
            duration_seconds: 0.18,
            start_freq_hz: 240.0,
            end_freq_hz: 680.0,
            attack_seconds: 0.006,
            decay_seconds: 0.16,
            volume: 0.40,
            seed: 2,
        }
    }

    /// Short crunchy noise impact.
    pub const fn hit() -> Self {
        Self {
            waveform: Waveform::Noise,
            duration_seconds: 0.10,
            start_freq_hz: 320.0,
            end_freq_hz: 90.0,
            attack_seconds: 0.002,
            decay_seconds: 0.095,
            volume: 0.45,
            seed: 3,
        }
    }

    /// Low descending retro noise explosion.
    pub const fn explosion() -> Self {
        Self {
            waveform: Waveform::Noise,
            duration_seconds: 0.42,
            start_freq_hz: 180.0,
            end_freq_hz: 38.0,
            attack_seconds: 0.005,
            decay_seconds: 0.40,
            volume: 0.50,
            seed: 4,
        }
    }

    /// Bright rising sine-wave pickup chime.
    pub const fn pickup() -> Self {
        Self {
            waveform: Waveform::Sine,
            duration_seconds: 0.20,
            start_freq_hz: 520.0,
            end_freq_hz: 1040.0,
            attack_seconds: 0.005,
            decay_seconds: 0.18,
            volume: 0.35,
            seed: 5,
        }
    }

    /// Crisp short UI confirmation click.
    pub const fn ui_click() -> Self {
        Self {
            waveform: Waveform::Triangle,
            duration_seconds: 0.045,
            start_freq_hz: 900.0,
            end_freq_hz: 620.0,
            attack_seconds: 0.002,
            decay_seconds: 0.04,
            volume: 0.28,
            seed: 6,
        }
    }

    /// Synthesizes deterministic normalized mono `f32` samples in `-1.0..=1.0`.
    pub fn synthesize_f32(&self, sample_rate: u32) -> Vec<f32> {
        if sample_rate == 0 || !self.duration_seconds.is_finite() || self.duration_seconds <= 0.0 {
            return Vec::new();
        }
        let sr = sample_rate.min(MAX_SAMPLE_RATE);
        let duration = self.duration_seconds.min(MAX_DURATION_SECONDS);
        let sample_count = (duration * f64::from(sr)).round().max(1.0) as usize;
        let volume = if self.volume.is_finite() {
            f64::from(self.volume.clamp(0.0, 1.0))
        } else {
            0.0
        };
        let attack = if self.attack_seconds.is_finite() {
            self.attack_seconds.clamp(0.0, duration)
        } else {
            0.0
        };
        let decay = if self.decay_seconds.is_finite() {
            self.decay_seconds.max(0.0)
        } else {
            0.0
        };
        let start_hz = if self.start_freq_hz.is_finite() && self.start_freq_hz > 0.0 {
            self.start_freq_hz
        } else {
            0.0
        };
        let end_hz = if self.end_freq_hz.is_finite() && self.end_freq_hz > 0.0 {
            self.end_freq_hz
        } else {
            0.0
        };

        let mut out = Vec::with_capacity(sample_count);
        let mut phase = 0.0_f64;
        let mut rng_state = self.seed ^ 0x9E37_79B9_7F4A_7C15;
        let mut noise_sample = next_noise(&mut rng_state);
        let mut noise_phase = 0.0_f64;
        let sr_f64 = f64::from(sr);
        let fade_samples = (sample_count / 20).clamp(1, 32);

        for i in 0..sample_count {
            let t = i as f64 / sr_f64;
            let u = if sample_count > 1 {
                i as f64 / (sample_count - 1) as f64
            } else {
                0.0
            };

            let freq = if start_hz > 0.0 && end_hz > 0.0 {
                start_hz * (end_hz / start_hz).powf(u)
            } else {
                start_hz + (end_hz - start_hz) * u
            };

            let raw = match self.waveform {
                Waveform::Sine => (phase * TAU).sin(),
                Waveform::Square => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Waveform::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
                Waveform::Sawtooth => 2.0 * phase - 1.0,
                Waveform::Noise => {
                    let step = if freq > 0.0 {
                        (freq * 16.0 / sr_f64).clamp(1.0 / sr_f64, 1.0)
                    } else {
                        1.0
                    };
                    noise_phase += step;
                    if noise_phase >= 1.0 {
                        noise_phase -= noise_phase.floor();
                        noise_sample = next_noise(&mut rng_state);
                    }
                    noise_sample
                }
            };
            phase = (phase + freq / sr_f64).fract();

            let env = if attack > 0.0 && t < attack {
                t / attack
            } else if decay > 0.0 {
                let d = ((t - attack) / decay).clamp(0.0, 1.0);
                (1.0 - d) * (1.0 - d)
            } else {
                1.0
            };

            // Short tail taper avoids end-of-buffer clicks.
            let remaining = sample_count - 1 - i;
            let tail = if remaining < fade_samples {
                remaining as f64 / fade_samples as f64
            } else {
                1.0
            };

            let sample = (raw * env * tail * volume).clamp(-1.0, 1.0) as f32;
            out.push(sample);
        }
        out
    }

    /// Synthesizes deterministic clamped mono 16-bit PCM samples.
    pub fn synthesize_pcm(&self, sample_rate: u32) -> Vec<i16> {
        self.synthesize_f32(sample_rate)
            .into_iter()
            .map(|s| (s.clamp(-1.0, 1.0) * 32_767.0).round() as i16)
            .collect()
    }

    /// Encodes a standard 44-byte RIFF/WAVE header plus mono 16-bit little-endian PCM.
    pub fn encode_wav(&self, sample_rate: u32) -> Vec<u8> {
        let sr = sample_rate.min(MAX_SAMPLE_RATE);
        let pcm = self.synthesize_pcm(sr);
        let data_bytes = (pcm.len() * 2) as u32;
        let riff_size = 36u32.saturating_add(data_bytes);
        let byte_rate = sr.saturating_mul(2);

        let mut out = Vec::with_capacity(44 + pcm.len() * 2);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&sr.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes()); // block align (1 ch * 16 bits)
        out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for sample in pcm {
            out.extend_from_slice(&sample.to_le_bytes());
        }
        out
    }
}

fn next_noise(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let unit = ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
    unit * 2.0 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_produce_deterministic_nonempty_pcm_and_valid_wav() {
        let presets = [
            SfxSpec::laser(),
            SfxSpec::jump(),
            SfxSpec::hit(),
            SfxSpec::explosion(),
            SfxSpec::pickup(),
            SfxSpec::ui_click(),
        ];
        let rate = 44_100;
        for spec in presets {
            let pcm_a = spec.synthesize_pcm(rate);
            let pcm_b = spec.synthesize_pcm(rate);
            assert!(!pcm_a.is_empty());
            assert_eq!(pcm_a, pcm_b, "synthesis must be bit-identical");
            assert!(
                pcm_a.iter().any(|&s| s != 0),
                "preset should produce audible non-silent signal"
            );

            let wav = spec.encode_wav(rate);
            assert_eq!(wav.len(), 44 + pcm_a.len() * 2);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[12..16], b"fmt ");
            assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1);
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
            assert_eq!(
                u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
                rate
            );
            assert_eq!(&wav[36..40], b"data");
            assert_eq!(
                u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize,
                pcm_a.len() * 2
            );
        }
    }

    #[test]
    fn invalid_duration_or_sample_rate_returns_empty_without_panicking() {
        let mut spec = SfxSpec::laser();
        assert!(spec.synthesize_pcm(0).is_empty());
        spec.duration_seconds = 0.0;
        assert!(spec.synthesize_pcm(44_100).is_empty());
        spec.duration_seconds = f64::NAN;
        assert!(spec.synthesize_pcm(44_100).is_empty());
    }
}
