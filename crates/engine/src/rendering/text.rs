use crate::Transform2d;
use crate::presentation::NativeViewport;
use crate::text::{GlyphInk, Rasterizer, TextLayout};
use crate::viewport::WindowMetrics;

mod atlas;
mod native;
use atlas::{Atlas, Entry, Key, Tile};
pub(super) use native::NativeText;

const BUCKETS: [u16; 18] = [
    8, 10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Bucket(u16);

impl Bucket {
    fn select(local_em: f32, uniform: f64, pixels_per_unit: [f64; 2]) -> Option<Self> {
        if ![
            f64::from(local_em),
            uniform,
            pixels_per_unit[0],
            pixels_per_unit[1],
        ]
        .into_iter()
        .all(|v| v.is_finite() && v > 0.0)
        {
            return None;
        }
        // The object/camera transform is a similarity. The largest stretch
        // of the final diagonal viewport map is its larger axis, for any rotation.
        let target = (uniform * pixels_per_unit[0].max(pixels_per_unit[1])) * f64::from(local_em);
        Some(Self(
            BUCKETS
                .into_iter()
                .find(|&b| f64::from(b) >= target)
                .unwrap_or(128),
        ))
    }

    pub(super) fn overlay(
        local_em: f32,
        object: Transform2d,
        metrics: WindowMetrics,
    ) -> Option<Self> {
        Self::select(local_em, object.uniform_scale, [metrics.scale_factor(); 2])
    }

    pub(super) fn world(
        local_em: f32,
        transform: Transform2d,
        extent: [f64; 2],
        viewport: NativeViewport,
    ) -> Option<Self> {
        Self::select(
            local_em,
            transform.uniform_scale,
            std::array::from_fn(|i| f64::from(viewport.size[i]) / extent[i]),
        )
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Quad {
    pub local: [[f32; 2]; 2],
    pub uv: [[f32; 2]; 2],
    pub page: u8,
}

impl Quad {
    fn new(tile: Tile, [x, y]: [f32; 2], ratio: f32) -> Self {
        let mask = tile.mask;
        let left = x + (mask.left as f32 - 1.0) * ratio;
        let top = y - (mask.top as f32 + 1.0) * ratio;
        let [w, h] = mask.size.map(f32::from);
        let [u, v] = tile.origin.map(f32::from);
        let edge = f32::from(atlas::PAGE_SIZE);
        Self {
            page: tile.page,
            local: [[left, top], [left + w * ratio, top + h * ratio]],
            uv: [[u / edge, v / edge], [(u + w) / edge, (v + h) / edge]],
        }
    }
}

/// Axis-aligned hollow box, as four disjoint rectangles in layout-local units.
fn box_edges(origin: [f32; 2], bounds: [f32; 4], em: f32) -> [[f32; 4]; 4] {
    let [x, y] = origin;
    let [l, t, r, b] = bounds;
    let (l, t, r, b) = (x + l, y + t, x + r, y + b);
    let stroke = (em / 16.0).min((r - l) * 0.5).min((b - t) * 0.5);
    [
        [l, t, r, t + stroke],
        [l, b - stroke, r, b],
        [l, t + stroke, l + stroke, b - stroke],
        [r - stroke, t + stroke, r, b - stroke],
    ]
}

#[derive(Debug, PartialEq)]
pub(super) enum PreparedGlyph {
    Whitespace,
    Empty,
    Coverage { quad: Quad, missing: bool },
    Box { edges: [[f32; 4]; 4], missing: bool },
    Deferred,
    Rejected(atlas::Rejection),
}

#[derive(Default)]
pub(super) struct GlyphCache {
    raster: Rasterizer,
    atlas: Atlas,
    #[cfg(feature = "profiling")]
    raster_time: Option<std::time::Duration>,
}

impl GlyphCache {
    pub(super) fn begin_redraw(&mut self) {
        self.atlas.begin_redraw();
    }

    pub(super) fn begin_redraw_unbounded(&mut self) {
        self.atlas
            .begin_redraw_with_budget(atlas::RedrawBudget::Unbounded);
    }

    /// Upload must accept the complete initialized tile before it can be referenced.
    pub(super) fn prepare<E>(
        &mut self,
        layout: &TextLayout,
        index: usize,
        bucket: Bucket,
        upload: impl FnOnce(Tile, &[u8]) -> Result<(), E>,
    ) -> Result<PreparedGlyph, E> {
        let glyph = &layout.glyphs()[index];
        let missing = matches!(
            glyph.ink,
            GlyphInk::MissingOutline(_) | GlyphInk::MissingBox(_)
        );
        match glyph.ink {
            GlyphInk::Whitespace => return Ok(PreparedGlyph::Whitespace),
            GlyphInk::MissingBox(bounds) | GlyphInk::UnavailableBox(bounds) => {
                return Ok(PreparedGlyph::Box {
                    edges: box_edges(glyph.origin, bounds, layout.local_em()),
                    missing,
                });
            }
            _ => {}
        }
        let key = Key {
            face: layout.font(),
            id: glyph.id,
            bucket,
        };
        let entry = self.atlas.resolve(
            key,
            matches!(glyph.ink, GlyphInk::EmptyOutline),
            || {
                #[cfg(feature = "profiling")]
                let started = self.raster_time.map(|_| std::time::Instant::now());
                let result = self.raster.mask(layout, glyph.id, bucket.0);
                #[cfg(feature = "profiling")]
                if let (Some(total), Some(started)) = (&mut self.raster_time, started) {
                    *total += started.elapsed();
                }
                result
            },
            upload,
        )?;
        Ok(match entry {
            Some(Entry::Resident(tile)) => PreparedGlyph::Coverage {
                quad: Quad::new(tile, glyph.origin, layout.local_em() / f32::from(bucket.0)),
                missing,
            },
            Some(Entry::Empty) => PreparedGlyph::Empty,
            Some(Entry::Rejected(reason)) => PreparedGlyph::Rejected(reason),
            None => PreparedGlyph::Deferred,
        })
    }
}

#[cfg(test)]
mod tests;
