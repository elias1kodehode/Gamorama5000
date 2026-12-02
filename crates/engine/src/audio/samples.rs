use std::sync::Arc;

use kira::Frame;

use super::{AudioError, SoundClass};

pub(super) const MAX_RETAINED_BYTES: usize = 128 * 1024 * 1024;
const MAX_SOUND_BYTES: usize = 64 * 1024 * 1024;

pub(super) struct Samples {
    pub rate: u32,
    pub frames: Arc<[Frame]>,
}

impl Samples {
    pub fn bytes(&self) -> usize {
        self.frames.len() * size_of::<Frame>()
    }
}

pub(super) fn frame_budget(
    rate: u32,
    class: SoundClass,
    available: usize,
) -> Result<usize, AudioError> {
    if !(8_000..=96_000).contains(&rate) {
        return Err(AudioError::InvalidPcm(
            "sample rate must be 8,000 through 96,000 Hz",
        ));
    }
    let seconds = match class {
        SoundClass::Effect => 15,
        SoundClass::Music => 120,
    };
    let duration_frames = usize::try_from(rate)
        .ok()
        .and_then(|rate| rate.checked_mul(seconds))
        .ok_or(AudioError::Limit("decoded duration"))?;
    Ok(duration_frames.min(available.min(MAX_SOUND_BYTES) / size_of::<Frame>()))
}

pub(super) fn validate_sample(value: f32) -> Result<(), AudioError> {
    if !(-1.0..=1.0).contains(&value) {
        return Err(AudioError::InvalidPcm(
            "samples must be finite and in [-1, 1]",
        ));
    }
    Ok(())
}

pub(super) fn from_pcm(
    rate: u32,
    channels: u8,
    interleaved: &[f32],
    class: SoundClass,
    available: usize,
) -> Result<Samples, AudioError> {
    let channels = usize::from(channels);
    if !(1..=2).contains(&channels)
        || interleaved.is_empty()
        || !interleaved.len().is_multiple_of(channels)
    {
        return Err(AudioError::InvalidPcm(
            "expected nonempty complete mono or stereo frames",
        ));
    }
    let count = interleaved.len() / channels;
    if count > frame_budget(rate, class, available)? {
        return Err(AudioError::Limit("decoded duration or payload"));
    }
    for &sample in interleaved {
        validate_sample(sample)?;
    }
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(count)
        .map_err(|_| AudioError::Capacity("PCM conversion"))?;
    for values in interleaved.chunks_exact(channels) {
        frames.push(Frame::new(values[0], values[channels - 1]));
    }
    Ok(Samples {
        rate,
        frames: frames.into(),
    })
}
