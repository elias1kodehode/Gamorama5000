use std::error::Error;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::backend::{Contexts, Face, Ink, Shaped, check_text};
use super::{FontHandle, LayoutError};

const MAX_INPUT: usize = 16 * 1024;
const MAX_LINES: usize = 64;
const MAX_GLYPHS: usize = 4096;

/// Horizontal alignment of a line or of an entire layout.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HorizontalAlign {
    #[default]
    Start,
    Center,
    End,
}

/// Vertical alignment of an entire layout.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VerticalAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Logical font size and alignment of shorter lines within the layout width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Local units per em, in the inclusive range 1 to 256.
    pub size: f32,
    pub line_align: HorizontalAlign,
}

/// Overall local-unit measurements of a layout in Y-down coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextMetrics {
    size: [f32; 2],
    first_baseline: Option<f32>,
    line_count: usize,
    ink_bounds: Option<[f32; 4]>,
    glyph_count: usize,
    missing_glyphs: usize,
    unavailable_outlines: usize,
}

impl TextMetrics {
    /// Maximum line advance and height through the last descent.
    pub fn size(self) -> [f32; 2] {
        self.size
    }

    /// Distance from the layout top to the first line's baseline.
    pub fn first_baseline(self) -> Option<f32> {
        self.first_baseline
    }

    pub fn line_count(self) -> usize {
        self.line_count
    }

    /// Visible bounds as [left, top, right, bottom], including fallback ink.
    /// Bounds can extend beyond the logical advance box.
    pub fn ink_bounds(self) -> Option<[f32; 4]> {
        self.ink_bounds
    }

    /// Number of positioned glyphs, including blank glyphs and missing glyphs.
    /// Tabs and line separators are layout operations.
    pub fn glyph_count(self) -> usize {
        self.glyph_count
    }

    /// Number of positioned glyphs shaped to the font's missing glyph ID.
    pub fn missing_glyphs(self) -> usize {
        self.missing_glyphs
    }

    /// Number of glyphs for which outline processing could not yield an outline.
    /// A missing glyph can also count here if its glyph-zero data is malformed.
    pub fn unavailable_outlines(self) -> usize {
        self.unavailable_outlines
    }
}

/// A failed rectangle or baseline placement request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PlacementError {
    InvalidRectangle,
    InvalidAnchor,
    NoBaseline,
    Unrepresentable,
}

impl fmt::Display for PlacementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRectangle => {
                "expected finite rectangle coordinates and nonnegative dimensions"
            }
            Self::InvalidAnchor => "expected a finite baseline anchor",
            Self::NoBaseline => "an empty layout has no baseline",
            Self::Unrepresentable => "text placement exceeds the coordinate range",
        })
    }
}

impl Error for PlacementError {}

/// Immutable positioned Latin text. Cloning shares the layout and validated face.
#[derive(Clone)]
pub struct TextLayout(Arc<LayoutData>);

impl TextLayout {
    pub(crate) fn glyphs(&self) -> &[Glyph] {
        &self.0.glyphs
    }

    pub(crate) fn drawable_count(&self) -> usize {
        self.0.drawable_indices.len()
    }

    #[cfg(feature = "profiling")]
    pub(crate) fn empty_outline_count(&self) -> usize {
        self.0.empty_outline_count
    }

    pub(crate) fn drawable_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.drawable_indices.iter().copied().map(usize::from)
    }

    pub(crate) fn font(&self) -> FontHandle {
        self.0.font
    }

    pub(crate) fn local_em(&self) -> f32 {
        self.0.style.size
    }

    pub(super) fn face(&self) -> &Face {
        &self.0.face
    }

    /// The unchanged UTF-8 source, including separators and tabs.
    pub fn text(&self) -> &str {
        &self.0.text
    }

    pub fn metrics(&self) -> TextMetrics {
        self.0.metrics
    }

    /// Compute a top-left anchor inside [x, y, width, height]. If the layout
    /// is larger than the rectangle, alignment can place it past the edges.
    pub fn anchor_in(
        &self,
        rect: [f32; 4],
        horizontal: HorizontalAlign,
        vertical: VerticalAlign,
    ) -> Result<[f32; 2], PlacementError> {
        let [x, y, width, height] = rect;
        if !rect.into_iter().all(f32::is_finite) || width < 0.0 || height < 0.0 {
            return Err(PlacementError::InvalidRectangle);
        }
        let [text_width, text_height] = self.metrics().size.map(f64::from);
        let y_factor = match vertical {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Middle => 0.5,
            VerticalAlign::Bottom => 1.0,
        };
        finite_anchor([
            f64::from(x) + (f64::from(width) - text_width) * horizontal.factor(),
            f64::from(y) + (f64::from(height) - text_height) * y_factor,
        ])
    }

    /// Place the first baseline at [x, y] relative to the layout's left edge.
    pub fn anchor_at_baseline(&self, anchor: [f32; 2]) -> Result<[f32; 2], PlacementError> {
        if !anchor.into_iter().all(f32::is_finite) {
            return Err(PlacementError::InvalidAnchor);
        }
        let [x, y] = anchor.map(f64::from);
        let baseline = self
            .metrics()
            .first_baseline
            .ok_or(PlacementError::NoBaseline)?;
        finite_anchor([x, y - f64::from(baseline)])
    }
}

impl fmt::Debug for TextLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextLayout")
            .field("font", &self.0.font)
            .field("text", &self.0.text)
            .field("metrics", &self.0.metrics)
            .finish_non_exhaustive()
    }
}

fn finite_anchor(anchor: [f64; 2]) -> Result<[f32; 2], PlacementError> {
    if anchor.into_iter().all(|v| v.abs() <= f64::from(f32::MAX)) {
        Ok(anchor.map(|v| v as f32))
    } else {
        Err(PlacementError::Unrepresentable)
    }
}

impl HorizontalAlign {
    fn factor(self) -> f64 {
        match self {
            Self::Start => 0.0,
            Self::Center => 0.5,
            Self::End => 1.0,
        }
    }
}

struct LayoutData {
    font: FontHandle,
    face: Arc<Face>,
    style: TextStyle,
    text: String,
    metrics: TextMetrics,
    drawable_indices: Vec<u16>,
    #[cfg(feature = "profiling")]
    empty_outline_count: usize,
    glyphs: Vec<Glyph>,
    lines: Vec<Line>,
}

#[derive(Debug)]
#[allow(
    dead_code,
    reason = "Source, glyph ID and placement retained for deferred rendering"
)]
pub(crate) struct Glyph {
    pub(crate) id: u16,
    source: Range<usize>,
    pub(crate) origin: [f32; 2],
    offset: [f32; 2],
    advance: f32,
    pub(crate) ink: GlyphInk,
}

#[derive(Debug)]
pub(crate) enum GlyphInk {
    Whitespace,
    EmptyOutline,
    Outline([f32; 4]),
    MissingOutline([f32; 4]),
    MissingBox([f32; 4]),
    UnavailableBox([f32; 4]),
}

impl GlyphInk {
    fn bounds(&self) -> Option<[f32; 4]> {
        match *self {
            Self::Whitespace | Self::EmptyOutline => None,
            Self::Outline(bounds)
            | Self::MissingOutline(bounds)
            | Self::MissingBox(bounds)
            | Self::UnavailableBox(bounds) => Some(bounds),
        }
    }
}

struct Line {
    glyphs: Range<usize>,
    advance: f64,
    baseline: f32,
}

pub(super) fn build(
    font: FontHandle,
    face: Arc<Face>,
    contexts: &mut Contexts,
    input: &str,
    style: TextStyle,
) -> Result<TextLayout, LayoutError> {
    if !(1.0..=256.0).contains(&style.size) {
        return Err(LayoutError::InvalidSize);
    }
    if input.len() > MAX_INPUT {
        return Err(LayoutError::InputLimit);
    }
    let line_count = if input.is_empty() {
        0
    } else {
        1 + input.bytes().filter(|&b| b == b'\n').count()
    };
    if line_count > MAX_LINES {
        return Err(LayoutError::LineLimit);
    }
    let mut text = String::new();
    text.try_reserve_exact(input.len())
        .map_err(|_| LayoutError::Allocation)?;
    text.push_str(input);
    let mut data = LayoutData {
        font,
        face,
        style,
        text,
        metrics: TextMetrics {
            line_count,
            ..TextMetrics::default()
        },
        glyphs: Vec::new(),
        drawable_indices: Vec::new(),
        #[cfg(feature = "profiling")]
        empty_outline_count: 0,
        lines: Vec::new(),
    };
    if input.is_empty() {
        return Ok(TextLayout(Arc::new(data)));
    }

    data.lines
        .try_reserve_exact(line_count)
        .map_err(|_| LayoutError::Allocation)?;
    let scale = style.size / f32::from(data.face.units_per_em);
    let [ascent, descent, gap] = data.face.line_metrics.map(|v| v * scale);
    let space = data.face.space_advance(scale);
    let tab_width = f64::from(space) * 4.0;
    let line_spacing = ascent + descent + gap;
    let mut start = 0;
    let mut shaped = Vec::new();
    let mut width: f64 = 0.0;
    for (line_number, raw_line) in input.split('\n').enumerate() {
        let line = if line_number + 1 < line_count {
            raw_line.strip_suffix('\r').unwrap_or(raw_line)
        } else {
            raw_line
        };
        let first = data.glyphs.len();
        let mut position = Line {
            glyphs: first..first,
            advance: 0.0,
            baseline: ascent + line_number as f32 * line_spacing,
        };
        let mut fragment_start = start;
        for (fragment_number, fragment) in line.split('\t').enumerate() {
            if fragment_number > 0 {
                position.advance = ((position.advance / tab_width).floor() + 1.0) * tab_width;
            }
            if !fragment.is_empty() {
                check_text(fragment, fragment_start)?;
                contexts.shape(
                    &data.face,
                    fragment,
                    style.size,
                    MAX_GLYPHS - data.glyphs.len(),
                    &mut shaped,
                )?;
                data.append_fragment(contexts, fragment_start, &shaped, &mut position, space)?;
            }
            fragment_start += fragment.len() + 1;
        }
        if !position.advance.is_finite() || position.advance < 0.0 {
            return Err(LayoutError::InvalidBackendOutput);
        }
        width = width.max(position.advance);
        position.glyphs.end = data.glyphs.len();
        data.lines.push(position);
        start += raw_line.len() + 1;
    }
    data.finish(width, ascent, descent);
    Ok(TextLayout(Arc::new(data)))
}

impl LayoutData {
    fn append_fragment(
        &mut self,
        contexts: &mut Contexts,
        start: usize,
        shaped: &[Shaped],
        line: &mut Line,
        space: f32,
    ) -> Result<(), LayoutError> {
        self.glyphs
            .try_reserve(shaped.len())
            .map_err(|_| LayoutError::Allocation)?;
        let scale = self.style.size / f32::from(self.face.units_per_em);
        for glyph in shaped {
            let source = start + glyph.source.start..start + glyph.source.end;
            let blank = self.text[source.clone()].bytes().all(|byte| byte == b' ');
            let missing = glyph.id == 0;
            self.metrics.missing_glyphs += usize::from(missing);
            let mut advance = glyph.advance;
            let ink = if blank {
                if advance <= 0.0 || missing {
                    advance = space;
                }
                GlyphInk::Whitespace
            } else {
                let outline = contexts.glyph_ink(&self.face, glyph.id, scale);
                self.metrics.unavailable_outlines +=
                    usize::from(matches!(outline, Ink::Unavailable));
                match outline {
                    Ink::Outline(bounds) if !missing => GlyphInk::Outline(bounds),
                    Ink::Outline(bounds) if advance > 0.0 => GlyphInk::MissingOutline(bounds),
                    _ if missing => {
                        advance = self.style.size * 0.6;
                        GlyphInk::MissingBox(fallback_box(advance, self.style.size))
                    }
                    Ink::Unavailable => {
                        let box_width = if advance > 0.0 {
                            advance
                        } else {
                            self.style.size * 0.6
                        };
                        GlyphInk::UnavailableBox(fallback_box(box_width, self.style.size))
                    }
                    Ink::Empty => GlyphInk::EmptyOutline,
                    Ink::Outline(_) => unreachable!("ordinary outlines were matched above"),
                }
            };
            let origin = [
                (line.advance + f64::from(glyph.offset[0])) as f32,
                line.baseline + glyph.offset[1],
            ];
            if !origin.into_iter().all(f32::is_finite) {
                return Err(LayoutError::InvalidBackendOutput);
            }
            line.advance += f64::from(advance);
            #[cfg(feature = "profiling")]
            {
                self.empty_outline_count += usize::from(matches!(ink, GlyphInk::EmptyOutline));
            }
            if ink.bounds().is_some() {
                self.drawable_indices
                    .try_reserve(1)
                    .map_err(|_| LayoutError::Allocation)?;
                self.drawable_indices.push(self.glyphs.len() as u16);
            }
            self.glyphs.push(Glyph {
                id: glyph.id,
                source,
                origin,
                offset: glyph.offset,
                advance,
                ink,
            });
        }
        Ok(())
    }

    fn finish(&mut self, width: f64, ascent: f32, descent: f32) {
        let factor = self.style.line_align.factor();
        for line in &self.lines {
            let shift = ((width - line.advance) * factor) as f32;
            for glyph in &mut self.glyphs[line.glyphs.clone()] {
                glyph.origin[0] += shift;
                if let Some([left, top, right, bottom]) = glyph.ink.bounds() {
                    let [x, y] = glyph.origin;
                    let bounds = [x + left, y + top, x + right, y + bottom];
                    self.metrics.ink_bounds = Some(match self.metrics.ink_bounds {
                        Some([old_left, old_top, old_right, old_bottom]) => [
                            old_left.min(bounds[0]),
                            old_top.min(bounds[1]),
                            old_right.max(bounds[2]),
                            old_bottom.max(bounds[3]),
                        ],
                        None => bounds,
                    });
                }
            }
        }
        self.metrics.size = [width as f32, self.lines.last().unwrap().baseline + descent];
        self.metrics.first_baseline = Some(ascent);
        self.metrics.glyph_count = self.glyphs.len();
    }
}

fn fallback_box(width: f32, size: f32) -> [f32; 4] {
    [0.0, -0.75 * size, width, 0.0]
}

#[cfg(test)]
mod tests;
