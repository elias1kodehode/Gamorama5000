use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, TryLockError};
use std::time::Duration;

use kira::backend::cpal::CpalBackend;
use kira::{AudioManager, AudioManagerSettings};

use super::mix::Mixer;
use super::{
    AudioError, NativeAudioHealth, NativeAudioState, ShutdownStatus, SoundStore, VoiceStore,
    shutdown_status,
};

static OWNED: AtomicBool = AtomicBool::new(false);
static CLOSING: Mutex<Option<ClosingNative>> = Mutex::new(None);

struct Permit;

impl Drop for Permit {
    fn drop(&mut self) {
        OWNED.store(false, Ordering::Release);
    }
}

pub(super) struct Native {
    pub mixer: Mixer<CpalBackend>,
    _permit: Permit,
}

struct ClosingNative {
    session: Box<Native>,
    _voices: VoiceStore,
    _samples: SoundStore,
}

impl Native {
    pub(super) fn open_with(
        settings: AudioManagerSettings<CpalBackend>,
    ) -> Result<Self, AudioError> {
        collect_abandoned();
        OWNED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| AudioError::NativeSessionBusy)?;
        let permit = Permit;
        let manager =
            AudioManager::new(settings).map_err(|error| AudioError::Backend(error.to_string()))?;
        Ok(Self {
            mixer: Mixer::new(manager),
            _permit: permit,
        })
    }

    pub fn shutdown(&mut self, timeout: Duration) -> ShutdownStatus {
        shutdown_status(self.mixer.manager.backend_mut().shutdown(timeout))
    }

    pub fn health(&mut self) -> NativeAudioHealth {
        use kira::backend::cpal::StreamHealthState as Kira;
        let health = self.mixer.manager.backend_mut().health();
        let state = match health.state {
            Kira::Starting => NativeAudioState::Starting,
            Kira::Running => NativeAudioState::Running,
            Kira::Restarting => NativeAudioState::Restarting,
            Kira::Idle => NativeAudioState::Idle,
            Kira::Stopping => NativeAudioState::Stopping,
            Kira::Stopped => NativeAudioState::Stopped,
            Kira::WorkerPanicked => NativeAudioState::WorkerPanicked,
            Kira::Unconfirmed => NativeAudioState::Unconfirmed,
            Kira::Inactive => NativeAudioState::Inactive,
        };
        NativeAudioHealth {
            state,
            renderer_released: health.renderer_released,
            teardown: None,
        }
    }

    pub fn retain_for_shutdown(self: Box<Self>, voices: VoiceStore, samples: SoundStore) {
        let mut slot = CLOSING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // The one permit stays owned until after the manager is destroyed.
        assert!(
            slot.is_none(),
            "only one native session can own the closing slot"
        );
        *slot = Some(ClosingNative {
            session: self,
            _voices: voices,
            _samples: samples,
        });
    }
}

pub(super) fn collect_abandoned() -> Option<ShutdownStatus> {
    let mut slot = match CLOSING.try_lock() {
        Ok(slot) => slot,
        Err(TryLockError::Poisoned(error)) => error.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    let status = slot.as_mut()?.session.shutdown(Duration::ZERO);
    let retired = if status.confirmed() {
        slot.take()
    } else {
        None
    };
    drop(slot);
    drop(retired);
    Some(status)
}
