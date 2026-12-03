use super::PresentedFrame;
use crate::MouseButton;
use crate::viewport::{
    LogicalPoint, PhysicalPoint, Pick2d, PresentationIdentity, WindowMetrics,
    WindowMetricsGeneration,
};

/// An observed cursor motion in one client's coordinate system. Its frame
/// identity, if any, identifies the application-side presentation at motion time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerObservation {
    physical: PhysicalPoint,
    logical: LogicalPoint,
    generation: WindowMetricsGeneration,
    presentation: Option<PresentationIdentity>,
}

impl PointerObservation {
    pub(super) fn new(
        physical: PhysicalPoint,
        metrics: WindowMetrics,
        generation: WindowMetricsGeneration,
        presentation: Option<PresentationIdentity>,
    ) -> Option<Self> {
        Some(Self {
            physical,
            logical: metrics.physical_to_logical(physical)?,
            generation,
            presentation,
        })
    }

    /// Native position in physical pixels relative to the client origin.
    pub fn physical(self) -> PhysicalPoint {
        self.physical
    }

    /// Position in client-logical units at the scale observed with the motion.
    /// Coordinates are usable for overlays even within presentation bars.
    pub fn logical(self) -> LogicalPoint {
        self.logical
    }

    pub fn metrics_generation(self) -> WindowMetricsGeneration {
        self.generation
    }

    pub fn observed_presentation(self) -> Option<PresentationIdentity> {
        self.presentation
    }

    /// Pick through an explicitly selected snapshot from the same window and
    /// metrics generation. A newer frame in that generation may move the world
    /// point under the cursor without moving its overlay coordinates.
    pub fn pick_in(self, presented: Option<PresentedFrame>) -> Pick2d {
        presented
            .filter(|frame| frame.identity.metrics_generation == self.generation)
            .map_or(Pick2d::Unavailable, |frame| {
                frame.mapping.pick(self.physical)
            })
    }
}

/// A native mouse button transition retained for one update. The position is
/// the last valid observed cursor motion at transition time. The snapshot is the
/// last matching successful application-side presentation at transition time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerButtonEvent {
    pub button: MouseButton,
    pub pressed: bool,
    pub metrics_generation: WindowMetricsGeneration,
    position: Option<PointerObservation>,
    presented: Option<PresentedFrame>,
}

impl PointerButtonEvent {
    /// The last observed position, if still usable when the transition arrived.
    /// Its motion-time identity can differ from the transition-time identity.
    pub fn position(&self) -> Option<PointerObservation> {
        self.position
    }

    /// The transition-time snapshot, which can exist without a usable position.
    pub fn presentation(&self) -> Option<&PresentedFrame> {
        self.presented.as_ref()
    }

    /// Pick through this event's own historical mapping.
    pub fn pick(&self) -> Pick2d {
        self.position
            .map_or(Pick2d::Unavailable, |point| point.pick_in(self.presented))
    }
}

const RETAINED_BUTTON_EVENTS: usize = 64;

pub(super) struct PresentationInput {
    pub(super) latest: Option<PointerObservation>,
    pub(super) events: Vec<PointerButtonEvent>,
    pub(super) dropped: u64,
}

impl PresentationInput {
    pub(super) fn new() -> Self {
        Self {
            latest: None,
            events: Vec::with_capacity(RETAINED_BUTTON_EVENTS),
            dropped: 0,
        }
    }

    pub(super) fn record(
        &mut self,
        button: MouseButton,
        pressed: bool,
        generation: WindowMetricsGeneration,
        presented: Option<PresentedFrame>,
    ) {
        if self.events.len() == RETAINED_BUTTON_EVENTS {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.events.push(PointerButtonEvent {
            button,
            pressed,
            metrics_generation: generation,
            position: self.latest,
            presented,
        });
    }
}

#[cfg(test)]
mod tests;
