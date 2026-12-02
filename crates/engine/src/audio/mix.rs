use kira::backend::Backend;
use kira::track::{TrackBuilder, TrackHandle};
use kira::{AudioManager, Tween};

use super::{AudioError, SoundClass, db};

/// The three fixed application-facing level controls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MixGroup {
    Master,
    Effects,
    Music,
}

impl MixGroup {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Master => 0,
            Self::Effects => 1,
            Self::Music => 2,
        }
    }
}

/// Requested settings. The backend can still be applying a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixSettings {
    pub gain: f32,
    pub muted: bool,
}

impl Default for MixSettings {
    fn default() -> Self {
        Self {
            gain: 1.0,
            muted: false,
        }
    }
}

pub(super) struct Mixer<B: Backend> {
    // Drop the handles before the manager, after confirmed native teardown.
    pub tracks: [Option<TrackHandle>; 2],
    pub manager: AudioManager<B>,
}

impl<B: Backend> Mixer<B> {
    pub fn new(manager: AudioManager<B>) -> Self {
        Self {
            tracks: [None, None],
            manager,
        }
    }

    pub fn initialize_tracks(&mut self) -> Result<(), AudioError> {
        for (track, class) in self
            .tracks
            .iter_mut()
            .zip([SoundClass::Effect, SoundClass::Music])
        {
            *track = Some(
                self.manager
                    .add_sub_track(
                        TrackBuilder::new()
                            .sound_capacity(class.voice_limit())
                            .sub_track_capacity(0),
                    )
                    .map_err(|_| {
                        AudioError::Backend("could not allocate audio routing track".into())
                    })?,
            );
        }
        Ok(())
    }

    pub fn set_level(&mut self, group: MixGroup, gain: f32) {
        let volume = db(gain);
        if group == MixGroup::Master {
            self.manager
                .main_track()
                .set_volume(volume, Tween::default());
        } else if let Some(track) = &mut self.tracks[group.index() - 1] {
            track.set_volume(volume, Tween::default());
        }
    }
}
