use crate::text::{HorizontalAlign, TextLayout, VerticalAlign};
use crate::viewport::{LogicalPoint, ViewportMapping, WindowMetrics};

/// A finite, half-open rectangle in Y-down client-logical coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRect([f32; 4]);

impl UiRect {
    /// Coordinates are [left, top, width, height]. Zero extents are empty.
    pub fn new([x, y, w, h]: [f32; 4]) -> Option<Self> {
        let right = x + w;
        let bottom = y + h;
        ([x, y, w, h, right, bottom].into_iter().all(f32::is_finite)
            && w >= 0.0
            && h >= 0.0
            && (w == 0.0 || right > x)
            && (h == 0.0 || bottom > y))
            .then_some(Self([x, y, w, h]))
    }

    pub fn bounds(self) -> [f32; 4] {
        self.0
    }

    pub fn contains(self, LogicalPoint([x, y]): LogicalPoint) -> bool {
        let [left, top, w, h] = self.0;
        (f64::from(left)..f64::from(left + w)).contains(&x)
            && (f64::from(top)..f64::from(top + h)).contains(&y)
    }

    /// Inset by client-logical padding. Oversized padding collapses the axis
    /// at its midpoint.
    pub fn inset(self, padding: f32) -> Option<Self> {
        if !padding.is_finite() || padding < 0.0 {
            return None;
        }
        let [left, top, w, h] = self.0;
        let x = padding.min(w * 0.5);
        let y = padding.min(h * 0.5);
        Self::new([left + x, top + y, w - 2.0 * x, h - 2.0 * y])
    }

    pub fn window(metrics: WindowMetrics) -> Option<Self> {
        let [w, h] = metrics.logical_size().map(|v| v as f32);
        Self::new([0.0, 0.0, w, h])
    }

    /// The continuous world content rectangle in client-logical coordinates.
    pub fn content(mapping: ViewportMapping) -> Option<Self> {
        let rect = mapping.content();
        let metrics = mapping.metrics();
        let LogicalPoint([x, y]) = metrics.physical_to_logical(rect.min())?;
        let [w, h] = rect.size().map(|n| n / metrics.scale_factor());
        Self::new([x as f32, y as f32, w as f32, h as f32])
    }
}

/// Application-selected logical units per UI design unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiScale(f32);

impl UiScale {
    pub const ONE: Self = Self(1.0);

    pub fn new(scale: f32) -> Option<Self> {
        (scale.is_finite() && scale > 0.0).then_some(Self(scale))
    }

    pub fn factor(self) -> f32 {
        self.0
    }

    /// Place a design-size rectangle relative to a logical container. Offset
    /// is in design units with positive X right and positive Y down.
    pub fn place(
        self,
        container: UiRect,
        size: [f32; 2],
        offset: [f32; 2],
        horizontal: HorizontalAlign,
        vertical: VerticalAlign,
    ) -> Option<UiRect> {
        if !size.into_iter().all(|n| n.is_finite() && n >= 0.0) {
            return None;
        }
        let [left, top, w, h] = container.0;
        let [width, height] = size.map(|n| n * self.0);
        let [dx, dy] = offset.map(|n| n * self.0);
        let x = match horizontal {
            HorizontalAlign::Start => 0.0,
            HorizontalAlign::Center => 0.5,
            HorizontalAlign::End => 1.0,
        };
        let y = match vertical {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Middle => 0.5,
            VerticalAlign::Bottom => 1.0,
        };
        UiRect::new([
            left + (w - width) * x + dx,
            top + (h - height) * y + dy,
            width,
            height,
        ])
    }

    /// Button size in design units with uniform padding.
    pub fn label_size(label: &TextLayout, padding: f32) -> Option<[f32; 2]> {
        let size = label.metrics().size().map(|n| n + 2.0 * padding);
        (padding >= 0.0 && size.into_iter().all(f32::is_finite)).then_some(size)
    }
}
