//! Window-free 2D projection, physical coverage and picking.
//!
//! A mapping is a value snapshot. The caller supplies client metrics, a panel
//! and a camera. Rendering and picking can use the same immutable value.

#![forbid(unsafe_code)]

use crate::Camera2d;
use std::fmt;

/// Continuous position relative to the top-left client edge, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalPoint(pub [f64; 2]);

impl PhysicalPoint {
    /// Returns the center of a pixel addressed by zero-based client indices.
    /// The indices can be outside a particular client's bounds.
    pub fn pixel_center([x, y]: [u32; 2]) -> Self {
        Self([f64::from(x) + 0.5, f64::from(y) + 0.5])
    }
}

/// Continuous position relative to the top-left client edge, in OS logical units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalPoint(pub [f64; 2]);

/// Continuous position relative to the virtual viewport's top-left edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportPoint(pub [f64; 2]);

/// Integer rectangle used for client panel placement or pixel-index coverage.
/// A mapping validates caller-supplied panel bounds during construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalRect {
    pub origin: [u32; 2],
    pub size: [u32; 2],
}

/// Continuous content edges in physical client pixels. The lower edges are
/// inclusive and the upper edges are exclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentRect {
    min: PhysicalPoint,
    max: PhysicalPoint,
}

impl ContentRect {
    pub fn min(self) -> PhysicalPoint {
        self.min
    }

    pub fn max(self) -> PhysicalPoint {
        self.max
    }

    pub fn size(self) -> [f64; 2] {
        [self.max.0[0] - self.min.0[0], self.max.0[1] - self.min.0[1]]
    }

    pub fn contains(self, PhysicalPoint(point): PhysicalPoint) -> bool {
        (0..2).all(|axis| self.min.0[axis] <= point[axis] && point[axis] < self.max.0[axis])
    }

    fn pixel_coverage(self, client_size: [u32; 2]) -> Result<PhysicalRect, ViewportError> {
        let mut origin = [0; 2];
        let mut size = [0; 2];
        for axis in 0..2 {
            let limit = f64::from(client_size[axis]);
            let start = (self.min.0[axis] - 0.5).ceil().clamp(0.0, limit);
            let end = (self.max.0[axis] - 0.5).ceil().clamp(0.0, limit);
            if !start.is_finite() || !end.is_finite() {
                return Err(ViewportError::Unrepresentable);
            }
            if end <= start {
                return Err(ViewportError::NoRasterCoverage);
            }
            // The bounds are finite integers in 0..=the u32 client dimension.
            origin[axis] = start as u32;
            size[axis] = (end - start) as u32;
        }
        Ok(PhysicalRect { origin, size })
    }
}

/// Physical client dimensions and the OS scale observed together by the caller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowMetrics {
    physical_size: [u32; 2],
    scale_factor: f64,
}

impl WindowMetrics {
    pub fn new(physical_size: [u32; 2], scale_factor: f64) -> Result<Self, ViewportError> {
        if physical_size.contains(&0) {
            return Err(ViewportError::EmptyClient);
        }
        if !scale_factor.is_finite() || scale_factor <= 0.0 {
            return Err(ViewportError::InvalidScaleFactor);
        }
        let metrics = Self {
            physical_size,
            scale_factor,
        };
        if !positive_extent(metrics.logical_size()) {
            return Err(ViewportError::Unrepresentable);
        }
        Ok(metrics)
    }

    pub fn physical_size(self) -> [u32; 2] {
        self.physical_size
    }

    pub fn logical_size(self) -> [f64; 2] {
        self.physical_size
            .map(|extent| f64::from(extent) / self.scale_factor)
    }

    pub fn scale_factor(self) -> f64 {
        self.scale_factor
    }

    pub fn full_panel(self) -> PhysicalRect {
        PhysicalRect {
            origin: [0, 0],
            size: self.physical_size,
        }
    }

    /// Unrestricted conversion with no panel clipping.
    pub fn logical_to_physical(self, LogicalPoint(point): LogicalPoint) -> Option<PhysicalPoint> {
        finite_point(point.map(|v| v * self.scale_factor)).map(PhysicalPoint)
    }

    /// Unrestricted conversion with no panel clipping.
    pub fn physical_to_logical(self, PhysicalPoint(point): PhysicalPoint) -> Option<LogicalPoint> {
        finite_point(point.map(|v| v / self.scale_factor)).map(LogicalPoint)
    }
}

/// A caller-owned identity for an observed set of window metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowMetricsGeneration(pub u64);

/// A caller-owned identity for a particular frame and its view state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PresentationFrameId(pub u64);

/// Window metrics can stay constant while a new frame changes its camera.
/// Values are scoped to one window by the integration that assigns them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PresentationIdentity {
    pub metrics_generation: WindowMetricsGeneration,
    pub frame_id: PresentationFrameId,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Visibility2d {
    /// Follow the panel's logical size using the existing f32 camera extent.
    LegacyLogical,
    /// Fit and center the entire reference image without changing its aspect.
    Fit { reference: [f64; 2] },
    /// Use the entire panel with a fixed vertical camera extent.
    FixedHeight { height: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewportError {
    EmptyClient,
    InvalidScaleFactor,
    InvalidPanel,
    InvalidReferenceExtent,
    Unrepresentable,
    NoRasterCoverage,
}

impl fmt::Display for ViewportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyClient => "physical client dimensions must be positive",
            Self::InvalidScaleFactor => "OS scale factor must be finite and positive",
            Self::InvalidPanel => "panel must be nonempty and contained in the physical client",
            Self::InvalidReferenceExtent => "reference extent must be finite and positive",
            Self::Unrepresentable => "viewport metrics or derived coordinates are unrepresentable",
            Self::NoRasterCoverage => "the content rectangle covers no physical pixel centers",
        })
    }
}

impl std::error::Error for ViewportError {}

/// Mathematical picking outcome. The world point is suitable for a subsequent
/// application query. Object selection and occlusion are separate operations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick2d {
    Inside {
        world: [f64; 2],
    },
    Bar,
    OutsidePanel,
    /// The caller has no current mapping, or the position cannot be converted.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportMapping {
    metrics: WindowMetrics,
    panel: PhysicalRect,
    content: ContentRect,
    raster_coverage: PhysicalRect,
    reference_extent: [f64; 2],
    physical_per_view: [f64; 2],
    camera: Camera2d,
}

impl ViewportMapping {
    /// Prepares a view from caller-supplied state, without accessing platform or
    /// GPU resources. This returns an error for unsupported numerical domains
    /// or content with no covered pixel centers.
    pub fn new(
        metrics: WindowMetrics,
        panel: PhysicalRect,
        visibility: Visibility2d,
        camera: Camera2d,
    ) -> Result<Self, ViewportError> {
        let mut end = [0; 2];
        for (axis, edge) in end.iter_mut().enumerate() {
            *edge = panel.origin[axis]
                .checked_add(panel.size[axis])
                .filter(|&value| value <= metrics.physical_size[axis] && panel.size[axis] > 0)
                .ok_or(ViewportError::InvalidPanel)?;
        }
        let size = panel.size.map(f64::from);
        let panel_min = panel.origin.map(f64::from);
        let panel_max = end.map(f64::from);
        let reference_extent = match visibility {
            Visibility2d::LegacyLogical => {
                size.map(|v| f64::from((v / metrics.scale_factor) as f32))
            }
            Visibility2d::Fit { reference } => {
                if !positive_extent(reference) {
                    return Err(ViewportError::InvalidReferenceExtent);
                }
                reference
            }
            Visibility2d::FixedHeight { height } => {
                if !height.is_finite() || height <= 0.0 {
                    return Err(ViewportError::InvalidReferenceExtent);
                }
                [height * (size[0] / size[1]), height]
            }
        };
        if !positive_extent(reference_extent) {
            return Err(ViewportError::Unrepresentable);
        }
        let (min, max) = if matches!(visibility, Visibility2d::Fit { .. }) {
            let scales = std::array::from_fn::<_, 2, _>(|i| size[i] / reference_extent[i]);
            let limiting = usize::from(scales[1] < scales[0]);
            let scale = scales[limiting];
            if !scale.is_finite() || scale <= 0.0 {
                return Err(ViewportError::Unrepresentable);
            }
            // Fill the limiting axis exactly. Compute the other extent as
            // a product followed by a division to preserve exact half-pixel
            // edges when the client and reference produce a rational fit.
            let other = 1 - limiting;
            let numerator = size[limiting] * reference_extent[other];
            let fitted = if numerator.is_finite() {
                numerator / reference_extent[limiting]
            } else {
                scale * reference_extent[other]
            };
            let mut margin = [0.0; 2];
            margin[other] = (size[other] - fitted.min(size[other])) * 0.5;
            (
                std::array::from_fn(|i| panel_min[i] + margin[i]),
                std::array::from_fn(|i| panel_max[i] - margin[i]),
            )
        } else {
            (panel_min, panel_max)
        };
        Self::with_content(
            metrics,
            panel,
            reference_extent,
            camera,
            ContentRect {
                min: PhysicalPoint(min),
                max: PhysicalPoint(max),
            },
        )
    }

    /// Replace only the displayed content, preserving the outer panel for picking.
    pub(crate) fn with_integer_content(self, rect: PhysicalRect) -> Result<Self, ViewportError> {
        let min = rect.origin.map(f64::from);
        let max = std::array::from_fn(|i| min[i] + f64::from(rect.size[i]));
        if (0..2).any(|i| {
            rect.size[i] == 0
                || rect.origin[i] < self.panel.origin[i]
                || max[i] > f64::from(self.panel.origin[i]) + f64::from(self.panel.size[i])
        }) {
            return Err(ViewportError::InvalidPanel);
        }
        Self::with_content(
            self.metrics,
            self.panel,
            self.reference_extent,
            self.camera,
            ContentRect {
                min: PhysicalPoint(min),
                max: PhysicalPoint(max),
            },
        )
    }

    fn with_content(
        metrics: WindowMetrics,
        panel: PhysicalRect,
        reference_extent: [f64; 2],
        camera: Camera2d,
        content: ContentRect,
    ) -> Result<Self, ViewportError> {
        let raster_coverage = content.pixel_coverage(metrics.physical_size)?;
        let extent = content.size();
        let physical_per_view = std::array::from_fn(|i| extent[i] / reference_extent[i]);
        if !positive_extent(physical_per_view)
            || !positive_extent(physical_per_view.map(f64::recip))
        {
            return Err(ViewportError::Unrepresentable);
        }
        let mapping = Self {
            metrics,
            panel,
            content,
            raster_coverage,
            reference_extent,
            physical_per_view,
            camera,
        };
        // Check corner round trips in physical-pixel units. Measuring the
        // difference before adding the panel offset preserves small residuals.
        // The relative cap also protects an axis narrower than one pixel.
        let tolerance = extent.map(|pixels| (pixels / 8.0).min(0.25));
        let [width, height] = reference_extent;
        for view in [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]] {
            let world = mapping
                .viewport_to_world(ViewportPoint(view))
                .ok_or(ViewportError::Unrepresentable)?;
            let ViewportPoint(round_trip) = mapping
                .world_to_viewport(world)
                .ok_or(ViewportError::Unrepresentable)?;
            if (0..2).any(|i| (round_trip[i] - view[i]).abs() * physical_per_view[i] > tolerance[i])
            {
                return Err(ViewportError::Unrepresentable);
            }
        }
        Ok(mapping)
    }

    pub fn metrics(&self) -> WindowMetrics {
        self.metrics
    }

    pub fn panel(&self) -> PhysicalRect {
        self.panel
    }

    pub fn content(&self) -> ContentRect {
        self.content
    }

    /// Bounds on integer pixel indices whose centers lie inside content.
    /// These bounds can serve as a scissor. Preserve the continuous rectangle
    /// for positioning the viewport and for the inverse mapping.
    pub fn raster_coverage(&self) -> PhysicalRect {
        self.raster_coverage
    }

    pub fn reference_extent(&self) -> [f64; 2] {
        self.reference_extent
    }

    pub fn camera(&self) -> Camera2d {
        self.camera
    }

    /// Unrestricted world projection to virtual viewport coordinates.
    pub fn world_to_viewport(&self, world: [f64; 2]) -> Option<ViewportPoint> {
        self.camera
            .world_to_view(world, self.reference_extent.map(|v| v * 0.5))
            .map(ViewportPoint)
    }

    /// Unrestricted inverse of the camera projection.
    pub fn viewport_to_world(&self, ViewportPoint(point): ViewportPoint) -> Option<[f64; 2]> {
        self.camera
            .view_to_world(point, self.reference_extent.map(|v| v * 0.5))
    }

    /// Unrestricted continuous projection to client pixels.
    pub fn viewport_to_physical(
        &self,
        ViewportPoint(point): ViewportPoint,
    ) -> Option<PhysicalPoint> {
        finite_point(std::array::from_fn(|i| {
            self.content.min.0[i] + point[i] * self.physical_per_view[i]
        }))
        .map(PhysicalPoint)
    }

    /// Unrestricted inverse of the continuous physical projection.
    pub fn physical_to_viewport(
        &self,
        PhysicalPoint(point): PhysicalPoint,
    ) -> Option<ViewportPoint> {
        finite_point(std::array::from_fn(|i| {
            (point[i] - self.content.min.0[i]) / self.physical_per_view[i]
        }))
        .map(ViewportPoint)
    }

    /// Projects a world point without testing content or panel membership.
    pub fn world_to_physical(&self, world: [f64; 2]) -> Option<PhysicalPoint> {
        self.viewport_to_physical(self.world_to_viewport(world)?)
    }

    /// Unprojects a position even in bars or outside the panel, for uses such
    /// as a captured drag. Ordinary pointer interactions should use pick.
    pub fn physical_to_world_unrestricted(&self, point: PhysicalPoint) -> Option<[f64; 2]> {
        self.viewport_to_world(self.physical_to_viewport(point)?)
    }

    /// Applies half-open continuous panel and content bounds before unprojecting.
    pub fn pick(&self, point: PhysicalPoint) -> Pick2d {
        if finite_point(point.0).is_none() {
            return Pick2d::Unavailable;
        }
        if !(0..2).all(|i| {
            let start = f64::from(self.panel.origin[i]);
            start <= point.0[i] && point.0[i] < start + f64::from(self.panel.size[i])
        }) {
            return Pick2d::OutsidePanel;
        }
        if !self.content.contains(point) {
            return Pick2d::Bar;
        }
        match self.physical_to_world_unrestricted(point) {
            Some(world) => Pick2d::Inside { world },
            None => Pick2d::Unavailable,
        }
    }
}

fn positive_extent(extent: [f64; 2]) -> bool {
    extent.into_iter().all(|v| v.is_finite() && v > 0.0)
}

fn finite_point(point: [f64; 2]) -> Option<[f64; 2]> {
    point.into_iter().all(f64::is_finite).then_some(point)
}

#[cfg(test)]
mod tests;
