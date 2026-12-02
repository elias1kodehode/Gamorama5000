use std::sync::{Arc, Weak};

use kira::Frame;
use kira::info::Info;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::sound::{Sound, SoundData};

/// A witness belongs to one voice, even when several voices share the PCM.
pub(super) struct TrackedSound(pub StaticSoundData);

impl SoundData for TrackedSound {
    type Error = <StaticSoundData as SoundData>::Error;
    type Handle = (StaticSoundHandle, Weak<()>);

    fn into_sound(self) -> Result<(Box<dyn Sound>, Self::Handle), Self::Error> {
        let (inner, handle) = self.0.into_sound()?;
        let lifetime = Arc::new(());
        let witness = Arc::downgrade(&lifetime);
        Ok((
            Box::new(VoiceSound {
                inner,
                _lifetime: lifetime,
            }),
            (handle, witness),
        ))
    }
}

struct VoiceSound {
    inner: Box<dyn Sound>,
    // Rust drops fields in declaration order. Release the PCM first.
    _lifetime: Arc<()>,
}

impl Sound for VoiceSound {
    fn on_start_processing(&mut self) {
        self.inner.on_start_processing();
    }

    fn process(&mut self, out: &mut [Frame], dt: f64, info: &Info) {
        self.inner.process(out, dt, info);
    }

    fn finished(&self) -> bool {
        self.inner.finished()
    }
}
