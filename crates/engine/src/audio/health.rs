use std::time::Duration;

use super::{AudioSystem, Output, PollReport, ShutdownStatus};

/// Latest observed phase or completion of the native stream worker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeAudioState {
    Starting,
    Running,
    Restarting,
    Idle,
    Stopping,
    Stopped,
    WorkerPanicked,
    Unconfirmed,
    Inactive,
}

/// A native snapshot. It can be stale by the time application code uses it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeAudioHealth {
    pub state: NativeAudioState,
    /// `None` means no initialized worker witness was available.
    pub renderer_released: Option<bool>,
    /// Outcome of the latest teardown attempt, if one was made.
    pub teardown: Option<ShutdownStatus>,
}

impl NativeAudioHealth {
    /// Whether this snapshot permits an admission attempt. It does not prove audible output.
    pub fn is_available(self) -> bool {
        self.state == NativeAudioState::Running
            && self.renderer_released == Some(false)
            && self.teardown.is_none()
    }

    fn terminal(self) -> bool {
        matches!(
            self.state,
            NativeAudioState::Stopped
                | NativeAudioState::WorkerPanicked
                | NativeAudioState::Unconfirmed
        )
    }
}

impl AudioSystem {
    /// Returns the last native observation from startup, poll, or a playback attempt.
    /// `None` means this system has not owned native output. A terminal observation
    /// remains readable after backend release and after explicit shutdown.
    pub fn native_health(&self) -> Option<NativeAudioHealth> {
        self.native_health
    }

    /// Latest drained native stream error, retained after the backend is released.
    pub fn last_native_stream_error(&self) -> Option<&str> {
        self.last_native_stream_error.as_deref()
    }

    pub(super) fn observe_native(&mut self) -> Option<NativeAudioHealth> {
        let mut snapshot = self.output.observe_native()?;
        snapshot.teardown = self.native_health.and_then(|previous| previous.teardown);
        self.native_health = Some(snapshot);
        Some(snapshot)
    }

    pub(super) fn teardown_output(&mut self, timeout: Duration) -> ShutdownStatus {
        if let Some(status) = self.native_health.and_then(|health| health.teardown)
            && status.confirmed()
        {
            return status;
        }
        let status = self.output.shutdown(timeout);
        self.observe_native();
        if let Some(health) = &mut self.native_health {
            health.teardown = Some(status);
        }
        status
    }

    pub(super) fn poll_terminal_output(&mut self, report: &mut PollReport) {
        let Some(health) = self.native_health else {
            return;
        };
        if !health.terminal() || health.teardown.is_some_and(ShutdownStatus::confirmed) {
            return;
        }
        if self.teardown_output(Duration::ZERO).confirmed() {
            // The mixer drops both track handles and then the manager. Only
            // after that can voice identities and protective PCM be released.
            self.output = Output::Disabled;
            self.voices.retain(|_| {
                report.reclaimed_voices += 1;
                false
            });
            self.reclaim_sounds(report);
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn drain_errors<E: std::fmt::Display>(
    report: &mut PollReport,
    dropped: Option<u64>,
    mut next: impl FnMut() -> Option<E>,
) {
    report.dropped_stream_errors = dropped;
    for _ in 0..16 {
        let Some(error) = next() else {
            break;
        };
        report.stream_errors += 1;
        report.last_stream_error = Some(error.to_string());
    }
}
