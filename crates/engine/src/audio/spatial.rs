use kira::Tween;

use super::{AudioError, AudioSystem, PlayOptions, SoundHandle, VoiceHandle, db, validate_gain};

/// A listener in world coordinates, with a normalized world-space right direction.
#[derive(Clone, Copy, Debug)]
pub struct Listener2d {
    position: [f64; 2],
    right: [f64; 2],
}

/// A source in the same units and coordinate system as the listener.
#[derive(Clone, Copy, Debug)]
pub struct SoundSource2d {
    position: [f64; 2],
    range: f64,
    base_gain: f32,
}

/// Gain and stereo pan before group and master mixing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialLevels {
    pub gain: f32,
    pub pan: f32,
}

impl Listener2d {
    /// Accepts any finite nonzero right direction and normalizes it in f64.
    pub fn new(position: [f64; 2], right: [f64; 2]) -> Result<Self, AudioError> {
        finite_position(position)?;
        if !right.iter().all(|axis| axis.is_finite()) {
            return Err(AudioError::InvalidSpatial("right direction must be finite"));
        }
        let max_axis = right[0].abs().max(right[1].abs());
        if max_axis == 0.0 {
            return Err(AudioError::InvalidSpatial(
                "right direction must be nonzero",
            ));
        }
        let [x, y] = right.map(|axis| axis / max_axis);
        let length = x.hypot(y);
        Ok(Self {
            position,
            right: [x / length, y / length],
        })
    }

    /// Computes linear distance attenuation and listener-relative stereo pan.
    pub fn levels(self, source: SoundSource2d) -> Result<SpatialLevels, AudioError> {
        let dx = source.position[0] - self.position[0];
        let dy = source.position[1] - self.position[1];
        let distance = dx.hypot(dy);
        let projection = dx * self.right[0] + dy * self.right[1];
        if !distance.is_finite() || !projection.is_finite() {
            return Err(AudioError::InvalidSpatial(
                "displacement exceeds supported range",
            ));
        }
        let attenuation = (1.0 - distance / source.range).clamp(0.0, 1.0);
        Ok(SpatialLevels {
            gain: (f64::from(source.base_gain) * attenuation) as f32,
            pan: (projection / source.range).clamp(-1.0, 1.0) as f32,
        })
    }
}

impl SoundSource2d {
    pub fn new(position: [f64; 2], range: f64, base_gain: f32) -> Result<Self, AudioError> {
        finite_position(position)?;
        if !range.is_finite() || range <= 0.0 {
            return Err(AudioError::InvalidSpatial(
                "range must be finite and positive",
            ));
        }
        validate_gain(base_gain)?;
        Ok(Self {
            position,
            range,
            base_gain,
        })
    }
}

impl AudioSystem {
    /// Plays at the given position. Silent one-shots return `Ok(None)` and
    /// consume no voice. Loops may start silent and be repositioned later.
    ///
    /// ```no_run
    /// use gamorama5000_engine::audio::{AudioSystem, Listener2d, SoundSource2d, SoundClass};
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let mut audio = AudioSystem::open()?;
    /// let motor = audio.insert_pcm(8_000, 1, &[0.03, 0.0, -0.03, 0.0], SoundClass::Effect)?;
    /// let listener = Listener2d::new([1.0, 2.0], [1.0, 0.0])?;
    /// let source = SoundSource2d::new([3.0, 2.0], 8.0, 0.5)?;
    /// if let Some(voice) = audio.play_positional(motor, listener, source, true)? {
    ///     let moved = SoundSource2d::new([4.0, 2.0], 8.0, 0.5)?;
    ///     audio.update_position(voice, listener, moved)?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn play_positional(
        &mut self,
        sound: SoundHandle,
        listener: Listener2d,
        source: SoundSource2d,
        looping: bool,
    ) -> Result<Option<VoiceHandle>, AudioError> {
        self.ensure_open()?;
        let levels = listener.levels(source)?;
        if !looping && db(levels.gain).as_amplitude() == 0.0 {
            self.live_sound(sound)?;
            return Ok(None);
        }
        self.play(
            sound,
            PlayOptions {
                gain: levels.gain,
                pan: levels.pan,
                looping,
                ..PlayOptions::default()
            },
        )
        .map(Some)
    }

    /// Recomputes from the supplied source's original base gain. A silent
    /// update preserves the voice's transport and occupancy.
    pub fn update_position(
        &mut self,
        voice: VoiceHandle,
        listener: Listener2d,
        source: SoundSource2d,
    ) -> Result<(), AudioError> {
        let levels = listener.levels(source)?;
        let voice = self.live_voice(voice)?;
        if let super::VoiceBackend::Kira { control, .. } = &mut voice.backend {
            control.set_volume(db(levels.gain), Tween::default());
            control.set_panning(levels.pan, Tween::default());
        }
        Ok(())
    }
}

fn finite_position(position: [f64; 2]) -> Result<(), AudioError> {
    if position.iter().all(|axis| axis.is_finite()) {
        Ok(())
    } else {
        Err(AudioError::InvalidSpatial(
            "world coordinates must be finite",
        ))
    }
}
