use crate::{
    Color,
    viewport::{ContentRect, PhysicalRect, Visibility2d},
};

const SIZE_LIMIT: u32 = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum WorldRenderMode {
    /// Render the world directly into the surface.
    #[default]
    Direct,
    /// Rasterize to an opaque world attachment at a fixed texel extent.
    Fixed(FixedWorldTarget),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositeSampling {
    Nearest,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositePlacement {
    /// Preserve the continuous Fit destination. Fractional scaling is allowed.
    ContinuousFit,
    /// Use the largest integral magnification. A smaller panel reports TooSmall.
    IntegerFit,
}

/// Validated application settings. GPU capability checks occur at redraw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedWorldTarget {
    size: [u32; 2],
    sampling: CompositeSampling,
    placement: CompositePlacement,
    clear: Color,
}

impl FixedWorldTarget {
    pub fn new(
        size: [u32; 2],
        sampling: CompositeSampling,
        placement: CompositePlacement,
        clear: Color,
    ) -> Result<Self, WorldRenderSettingsError> {
        use WorldRenderSettingsError as Error;
        if !size.into_iter().all(|n| (1..=SIZE_LIMIT).contains(&n)) {
            return Err(Error::TargetDimensions);
        }
        if clear.components()[3] != 1.0 {
            return Err(Error::TransparentClear);
        }
        if placement == CompositePlacement::IntegerFit && sampling != CompositeSampling::Nearest {
            return Err(Error::IntegerNeedsNearest);
        }
        Ok(Self {
            size,
            sampling,
            placement,
            clear,
        })
    }
    pub fn size(self) -> [u32; 2] {
        self.size
    }
    pub fn sampling(self) -> CompositeSampling {
        self.sampling
    }
    pub fn placement(self) -> CompositePlacement {
        self.placement
    }
    pub fn clear(self) -> Color {
        self.clear
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WorldRenderSettingsError {
    TargetDimensions,
    TransparentClear,
    IntegerNeedsNearest,
    IncompatibleVisibility,
    IncompatibleAspect,
}

impl std::fmt::Display for WorldRenderSettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TargetDimensions => "world target dimensions must be in 1..=4096",
            Self::TransparentClear => "world target clear must be opaque",
            Self::IntegerNeedsNearest => "integer fit requires nearest composite sampling",
            Self::IncompatibleVisibility => "fixed world rendering requires Fit visibility",
            Self::IncompatibleAspect => {
                "fixed world target and Fit reference must have compatible aspects"
            }
        })
    }
}

impl std::error::Error for WorldRenderSettingsError {}

impl WorldRenderMode {
    pub(super) fn check_visibility(
        self,
        visibility: Visibility2d,
    ) -> Result<(), WorldRenderSettingsError> {
        let Self::Fixed(fixed) = self else {
            return Ok(());
        };
        let Visibility2d::Fit { reference: [x, y] } = visibility else {
            return Err(WorldRenderSettingsError::IncompatibleVisibility);
        };
        let [w, h] = fixed.size.map(f64::from);
        let units = x / w;
        if !units.is_finite() || units <= 0.0 || units != y / h {
            return Err(WorldRenderSettingsError::IncompatibleAspect);
        }
        Ok(())
    }
}

/// Recoverable reasons an attempted redraw displayed no new image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WorldRenderIssue {
    DrawableUnavailable,
    SurfaceUnavailable,
    InvalidDestination,
    IncompatibleSettings,
    TooSmall,
    UnsupportedSurfaceFormat,
    UnsupportedAttachmentFormat,
    DeviceDimensions,
    PayloadBudget,
    AllocationFailed,
    RetirementPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldRenderOutcome {
    Presented,
    Skipped(WorldRenderIssue),
}

/// Live raw payload and cumulative counters for one renderer.
/// The peak includes candidate reservations. Driver memory is separate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldAttachmentStats {
    pub active_bytes: u64,
    pub retired_bytes: u64,
    pub peak_reserved_bytes: u64,
    pub allocations: u64,
    pub reuses: u64,
    pub replacements: u64,
    pub retirements: u64,
    pub retirement_completions: u64,
    pub allocation_rejections: u64,
    pub skipped: u64,
    /// Most recent retired target's final offscreen submission ordinal.
    pub retired_last_use: u64,
    /// Ordinal associated with the most recently collected retirement.
    pub completed_last_use: u64,
}

/// Configured redraw outcome. Use the presentation snapshot for picking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldRenderReport {
    pub(crate) mode: WorldRenderMode,
    pub(crate) outcome: WorldRenderOutcome,
    pub(crate) requested: Option<ContentRect>,
    pub(crate) displayed: Option<ContentRect>,
    pub(crate) attachments: WorldAttachmentStats,
}

impl WorldRenderReport {
    pub fn mode(self) -> WorldRenderMode {
        self.mode
    }
    pub fn outcome(self) -> WorldRenderOutcome {
        self.outcome
    }
    /// Continuous destination requested for this attempt, when representable.
    pub fn requested_destination(self) -> Option<ContentRect> {
        self.requested
    }
    /// Actual world destination for a successfully presented attempt.
    pub fn displayed_destination(self) -> Option<ContentRect> {
        self.displayed
    }
    pub fn attachments(self) -> WorldAttachmentStats {
        self.attachments
    }
}

pub(super) type PreparationIssue = (WorldRenderIssue, Option<ContentRect>);

pub(super) fn integer_destination(
    panel: PhysicalRect,
    target: [u32; 2],
) -> Result<PhysicalRect, WorldRenderIssue> {
    let k = (panel.size[0] / target[0]).min(panel.size[1] / target[1]);
    if k == 0 {
        return Err(WorldRenderIssue::TooSmall);
    }
    // These products fit the validated panel. Center toward top/left.
    let size = target.map(|n| n * k);
    let origin = std::array::from_fn(|i| panel.origin[i] + (panel.size[i] - size[i]) / 2);
    Ok(PhysicalRect { origin, size })
}

#[cfg(test)]
mod tests;
