use super::TextLayout;
use swash::scale::{ScaleContext, outline::Outline};
use swash::zeno::{Format, Mask, Origin, Scratch};

const MAX_PADDED: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RasterError {
    InvalidOutline,
    DimensionLimit,
    Allocation,
}

/// Dimensions include the guard. Bearings refer to the unpadded mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MaskInfo {
    pub size: [u16; 2],
    pub left: i32,
    pub top: i32,
}

fn padded(value: u32) -> Result<u16, RasterError> {
    value
        .checked_add(2)
        .filter(|&n| n <= MAX_PADDED)
        .map(|n| n as u16)
        .ok_or(RasterError::DimensionLimit)
}

/// One reusable staging tile. The renderer consumes the borrow before the next miss.
#[derive(Default)]
pub(crate) struct Rasterizer {
    context: ScaleContext,
    outline: Outline,
    scratch: Scratch,
    coverage: Vec<u8>,
}

impl Rasterizer {
    /// The layout has already classified blank, empty and fallback descriptors.
    pub(crate) fn mask(
        &mut self,
        layout: &TextLayout,
        id: u16,
        ppem: u16,
    ) -> Result<(MaskInfo, &[u8]), RasterError> {
        let face = layout.face();
        self.outline.clear();
        if id >= face.glyph_count
            || !self
                .context
                .builder(face.borrowed())
                .size(f32::from(ppem))
                .hint(false)
                .build()
                .scale_outline_into(id, &mut self.outline)
        {
            return Err(RasterError::InvalidOutline);
        }
        let points = self.outline.points();
        if points.is_empty()
            || points.len() > 16_384
            || points.iter().any(|p| {
                ![p.x, p.y]
                    .into_iter()
                    .all(|v| v.is_finite() && v.abs() <= 8192.0)
            })
        {
            return Err(RasterError::InvalidOutline);
        }
        let mut mask = Mask::with_scratch(self.outline.path(), &mut self.scratch);
        let mut dimensions = [0; 2];
        mask.format(Format::Alpha)
            .origin(Origin::BottomLeft)
            .inspect(|_, w, h| dimensions = [w, h]);
        let [w, h] = dimensions;
        if w == 0 || h == 0 {
            return Err(RasterError::InvalidOutline);
        }
        let size = [padded(w)?, padded(h)?];
        let pitch = usize::from(size[0]);
        let bytes = pitch
            .checked_mul(usize::from(size[1]))
            .ok_or(RasterError::DimensionLimit)?;
        self.coverage.clear();
        self.coverage
            .try_reserve_exact(bytes)
            .map_err(|_| RasterError::Allocation)?;
        self.coverage.resize(bytes, 0);
        let placement = mask.render_into(&mut self.coverage[pitch + 1..], Some(pitch));
        if [placement.width, placement.height] != dimensions {
            return Err(RasterError::InvalidOutline);
        }
        Ok((
            MaskInfo {
                size,
                left: placement.left,
                top: placement.top,
            },
            &self.coverage,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_dimension_limit_and_overflow() {
        assert_eq!(padded(254), Ok(256));
        for n in [255, 256, u32::MAX] {
            assert_eq!(padded(n), Err(RasterError::DimensionLimit));
        }
    }
}
