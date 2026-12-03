use swash::shape::ShapeContext;

use crate::face::{Face, Glyph, Raster, Result, shape};

#[derive(Clone, Copy, Debug)]
pub enum Alignment {
    Start,
    Center,
    End,
}

#[derive(Debug)]
pub struct PositionedGlyph {
    pub shaped: Glyph,
    pub origin: [f32; 2],
    pub ink: Option<[f32; 4]>,
    pub synthetic_missing: bool,
}

#[derive(Debug)]
pub struct Line {
    pub advance: f32,
    pub baseline: f32,
}

#[derive(Debug)]
pub struct Layout {
    pub size_em: f32,
    pub lines: Vec<Line>,
    pub glyphs: Vec<PositionedGlyph>,
    pub advance_width: f32,
    pub height: f32,
    pub ink: Option<[f32; 4]>,
}

pub fn layout(
    text: &str,
    face: &Face,
    shaper: &mut ShapeContext,
    raster: &mut Raster,
    size: f32,
    alignment: Alignment,
) -> Result<Layout> {
    if !size.is_finite() || !(1.0..=256.0).contains(&size) {
        return Err("invalid logical em");
    }
    if text.len() > 16 * 1024 {
        return Err("layout byte limit");
    }
    let mut out = Layout {
        size_em: size,
        lines: Vec::new(),
        glyphs: Vec::new(),
        advance_width: 0.0,
        height: 0.0,
        ink: None,
    };
    if text.is_empty() {
        return Ok(out);
    }
    let metrics = face.metrics.scale(size);
    let stride = metrics.ascent + metrics.descent + metrics.leading.max(0.0);
    let tab = face.nominal(' ').1 * size / f32::from(metrics.units_per_em) * 4.0;
    if !tab.is_finite() || tab <= 0.0 {
        return Err("missing valid space advance");
    }
    let mut line_byte = 0;
    let mut line_starts = Vec::new();
    for raw in text.split('\n') {
        if out.lines.len() >= 64 {
            return Err("layout line limit");
        }
        line_starts.push(out.glyphs.len());
        let ended_with_lf = line_byte + raw.len() < text.len();
        let line = if ended_with_lf {
            raw.strip_suffix('\r').unwrap_or(raw)
        } else {
            raw
        };
        if line.chars().any(|c| c.is_control() && c != '\t') {
            return Err("unsupported control");
        }
        let baseline = metrics.ascent + out.lines.len() as f32 * stride;
        let mut pen = 0.0;
        let mut fragment_byte = line_byte;
        for (index, fragment) in line.split('\t').enumerate() {
            if index > 0 {
                pen = ((pen / tab).floor() + 1.0) * tab;
            }
            for mut glyph in shape(shaper, face.font(), fragment, size, &[]) {
                if out.glyphs.len() >= 4096 {
                    return Err("layout glyph limit");
                }
                glyph.source = glyph.source.start + fragment_byte..glyph.source.end + fragment_byte;
                for component in &mut glyph.components {
                    component.start += fragment_byte;
                    component.end += fragment_byte;
                }
                if ![glyph.advance, glyph.offset[0], glyph.offset[1]]
                    .into_iter()
                    .all(f32::is_finite)
                {
                    return Err("nonfinite shaping position");
                }
                let bounds = raster.bounds(face, glyph.id, size)?;
                let synthetic_missing = glyph.id == 0 && bounds.is_none();
                let bounds = if synthetic_missing {
                    glyph.advance = 0.6 * size;
                    Some([0.08 * size, -0.7 * size, 0.52 * size, 0.0])
                } else {
                    bounds
                };
                let origin = [pen + glyph.offset[0], baseline + glyph.offset[1]];
                pen += glyph.advance;
                out.glyphs.push(PositionedGlyph {
                    shaped: glyph,
                    origin,
                    ink: bounds,
                    synthetic_missing,
                });
            }
            fragment_byte += fragment.len() + 1;
        }
        out.advance_width = out.advance_width.max(pen);
        out.lines.push(Line {
            advance: pen,
            baseline,
        });
        line_byte += raw.len() + 1;
    }
    out.height = out.lines.last().unwrap().baseline + metrics.descent;
    line_starts.push(out.glyphs.len());
    for (line, span) in out.lines.iter().zip(line_starts.windows(2)) {
        let align = match alignment {
            Alignment::Start => 0.0,
            Alignment::Center => (out.advance_width - line.advance) * 0.5,
            Alignment::End => out.advance_width - line.advance,
        };
        for glyph in &mut out.glyphs[span[0]..span[1]] {
            glyph.origin[0] += align;
            if let Some(mut ink) = glyph.ink {
                for i in 0..4 {
                    ink[i] += glyph.origin[i % 2];
                }
                out.ink = Some(out.ink.map_or(ink, |old| {
                    [
                        old[0].min(ink[0]),
                        old[1].min(ink[1]),
                        old[2].max(ink[2]),
                        old[3].max(ink[3]),
                    ]
                }));
            }
        }
    }
    Ok(out)
}

const PPEM: [u32; 18] = [
    8, 10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128,
];

pub fn bucket(size: f64, physical_scale: f64) -> Result<u32> {
    let target = size * physical_scale;
    if !target.is_finite() || target <= 0.0 || size <= 0.0 || physical_scale <= 0.0 {
        return Err("invalid projected size");
    }
    Ok(PPEM
        .into_iter()
        .find(|&value| f64::from(value) >= target)
        .unwrap_or(128))
}

pub fn quad(origin: [f32; 2], local_em: f32, ppem: u32, mask: swash::zeno::Placement) -> [f32; 4] {
    let scale = local_em / ppem as f32;
    [
        origin[0] + mask.left as f32 * scale,
        origin[1] - mask.top as f32 * scale,
        mask.width as f32 * scale,
        mask.height as f32 * scale,
    ]
}
