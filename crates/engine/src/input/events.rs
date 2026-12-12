use crate::application::{CloseRequest, WindowChange, WindowState};
use crate::viewport::{LogicalPoint, PhysicalPoint, WindowMetrics};

use super::{Key, MouseButton};

/// The aggregate native modifier state. The left and right physical keys
/// remain individually queryable through [`crate::InputState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyTransition {
    Pressed,
    Repeated,
    Released,
}

/// The origin of a digital transition. Synthetic releases also update held
/// state and the legacy release queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputOrigin {
    Native,
    FocusLost,
    CaptureLost,
    Cancelled,
}

/// One signed pointer position relative to the client-area origin.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PointerLocation {
    pub physical: PhysicalPoint,
    pub logical: LogicalPoint,
    pub in_client: bool,
}

impl PointerLocation {
    /// Convert an observation using the same physical client and DPI scale as
    /// presentation. Outside positions remain available for captured drags.
    pub fn from_physical(physical: PhysicalPoint, metrics: WindowMetrics) -> Option<Self> {
        let logical = metrics.physical_to_logical(physical)?;
        let in_client = physical
            .0
            .into_iter()
            .zip(metrics.physical_size())
            .all(|(v, extent)| (0.0..f64::from(extent)).contains(&v));
        Some(Self {
            physical,
            logical,
            in_client,
        })
    }
}

/// Scroll displacement in the platform's native unit family. Both variants
/// use positive values for left and up, in `[horizontal, vertical]` order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelDelta {
    /// Fractional line/notch units. On Windows, one notch is one unit.
    Lines([f64; 2]),
    /// Physical-pixel deltas from native pixel-based scrolling.
    Pixels([f64; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum WheelPosition {
    /// A location attached to the native wheel message.
    AtMessage(PointerLocation),
    /// The last observed client motion, which may precede the wheel message.
    LastMotion(PointerLocation),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrollPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct WheelEvent {
    pub delta: WheelDelta,
    pub position: Option<WheelPosition>,
    pub modifiers: Modifiers,
    pub phase: ScrollPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CaptureChange {
    Acquired,
    Released,
    Lost,
}

/// The retained native interaction stream for one application update.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum InputEvent {
    Key {
        key: Key,
        transition: KeyTransition,
        modifiers: Modifiers,
        origin: InputOrigin,
    },
    ModifiersChanged(Modifiers),
    Button {
        button: MouseButton,
        pressed: bool,
        position: Option<PointerLocation>,
        modifiers: Modifiers,
        origin: InputOrigin,
    },
    PointerMoved(PointerLocation),
    PointerEntered,
    PointerLeft,
    Wheel(WheelEvent),
    TextCommitted(String),
    /// In-progress IME text. Selection endpoints are UTF-8 byte offsets.
    /// Empty preedit removes the previous composition.
    TextComposition {
        text: String,
        selection: Option<(usize, usize)>,
    },
    ImeAvailable(bool),
    FocusChanged(bool),
    CaptureChanged(CaptureChange),
    Window {
        change: WindowChange,
        state: WindowState,
    },
    CloseRequested(CloseRequest),
}

impl InputEvent {
    fn critical(&self) -> bool {
        matches!(
            self,
            Self::FocusChanged(_)
                | Self::CaptureChanged(_)
                | Self::Window { .. }
                | Self::CloseRequested(_)
                | Self::ImeAvailable(false)
        )
    }

    fn text_bytes(&self) -> usize {
        match self {
            Self::TextCommitted(text) | Self::TextComposition { text, .. } => text.len(),
            _ => 0,
        }
    }
}

/// Diagnostics for the pending batch. Loss is observable even when the event
/// itself could not be retained. Held state and close requests stay current.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct InputDiagnostics {
    pub dropped_events: usize,
    pub dropped_lifecycle: usize,
    pub dropped_text: usize,
    pub coalesced_moves: usize,
    pub high_water: usize,
    pub retained_text_bytes: usize,
    pub reserved_events: usize,
    pub malformed_utf16_units: usize,
    pub unavailable_wheel_positions: usize,
    pub failed_capture_releases: usize,
}

pub(super) const EVENT_LIMIT: usize = 256;
const ORDINARY_LIMIT: usize = 224;
const TEXT_LIMIT: usize = 32 * 1024;

#[derive(Default)]
pub(super) struct EventBatch {
    pub events: Vec<InputEvent>,
    pub stats: InputDiagnostics,
}

impl EventBatch {
    pub fn push(&mut self, event: InputEvent) {
        if matches!(event, InputEvent::PointerMoved(_))
            && let Some(last @ InputEvent::PointerMoved(_)) = self.events.last_mut()
        {
            *last = event;
            self.stats.coalesced_moves = self.stats.coalesced_moves.saturating_add(1);
            return;
        }
        let limit = if event.critical() {
            EVENT_LIMIT
        } else {
            ORDINARY_LIMIT
        };
        if self.events.len() >= limit {
            if !event.critical() {
                self.drop_event(&event);
                return;
            }
            // Preserve the latest lifecycle state, preferring to retain earlier
            // lifecycle records over ordinary input when the reserve fills.
            let index = self
                .events
                .iter()
                .position(|event| !event.critical())
                .unwrap_or(0);
            let removed = self.events.remove(index);
            self.stats.retained_text_bytes -= removed.text_bytes();
            self.drop_event(&removed);
        }
        if self.events.len() == self.events.capacity() {
            let additional = self
                .events
                .capacity()
                .max(8)
                .min(EVENT_LIMIT - self.events.len());
            if self.events.try_reserve_exact(additional).is_err() {
                self.drop_event(&event);
                return;
            }
        }
        self.stats.retained_text_bytes += event.text_bytes();
        self.events.push(event);
        self.stats.high_water = self.stats.high_water.max(self.events.len());
    }

    pub fn text_budget(&self) -> usize {
        TEXT_LIMIT - self.stats.retained_text_bytes
    }

    pub fn drop_text(&mut self) {
        self.stats.dropped_events = self.stats.dropped_events.saturating_add(1);
        self.stats.dropped_text = self.stats.dropped_text.saturating_add(1);
    }

    fn drop_event(&mut self, event: &InputEvent) {
        self.stats.dropped_events = self.stats.dropped_events.saturating_add(1);
        self.stats.dropped_lifecycle += usize::from(event.critical());
        self.stats.dropped_text += usize::from(matches!(
            event,
            InputEvent::TextCommitted(_) | InputEvent::TextComposition { .. }
        ));
    }

    pub fn finish(&mut self) {
        self.events.clear();
        self.stats = InputDiagnostics::default();
    }
}
