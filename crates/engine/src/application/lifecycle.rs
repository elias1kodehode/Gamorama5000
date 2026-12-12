use crate::viewport::WindowMetrics;

/// The live native client and presentation availability.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct WindowState {
    pub physical_size: [u32; 2],
    pub scale_factor: f64,
    pub focused: bool,
    /// Top-level native activation when the platform reports it separately.
    pub active: Option<bool>,
    pub minimized: Option<bool>,
    pub maximized: bool,
    pub occluded: bool,
    pub drawable: bool,
}

impl WindowState {
    /// The current physical client size and DPI scale for coordinate conversion.
    /// A zero-sized client has no usable metrics.
    pub fn metrics(self) -> Option<WindowMetrics> {
        WindowMetrics::new(self.physical_size, self.scale_factor).ok()
    }
}

/// A native window observation made since the preceding update.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum WindowChange {
    Resized([u32; 2]),
    ScaleFactorChanged(f64),
    Moved([i32; 2]),
    VisibilityChanged,
    Activated(bool),
    Destroyed,
}

/// One pending, coalesced close request. IDs are local to one application run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CloseRequest {
    pub id: u64,
    pub attempts: u32,
    pub deferred: bool,
}

#[derive(Default)]
pub(super) struct CloseState {
    pub pending: Option<CloseRequest>,
    next_id: u64,
    exit: bool,
}

impl CloseState {
    pub fn request(&mut self) -> CloseRequest {
        if let Some(request) = &mut self.pending {
            request.attempts = request.attempts.saturating_add(1);
            *request
        } else {
            self.next_id = self.next_id.saturating_add(1);
            let request = CloseRequest {
                id: self.next_id,
                attempts: 1,
                deferred: false,
            };
            self.pending = Some(request);
            request
        }
    }

    pub fn defer(&mut self) {
        if let Some(request) = &mut self.pending {
            request.deferred = true;
        }
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    pub fn exit(&mut self) {
        self.exit = true;
    }

    pub fn finish_update(&self) -> bool {
        self.exit || self.pending.is_some_and(|request| !request.deferred)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_requests_default_to_exit_and_deferred_repetitions_keep_identity() {
        let mut state = CloseState::default();
        assert!(!state.finish_update());
        let first = state.request();
        assert!(state.finish_update());
        state.defer();
        let second = state.request();
        assert_eq!(first.id, second.id);
        assert_eq!(second.attempts, 2);
        assert!(second.deferred);
        assert!(!state.finish_update());
        state.cancel();
        assert!(!state.finish_update());
        assert_ne!(state.request().id, first.id);
        state.defer();
        state.exit();
        assert!(state.finish_update());
    }
}
