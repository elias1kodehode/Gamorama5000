use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use swash::scale::ScaleContext;
use swash::scale::outline::Outline;
use swash::shape::{Direction, ShapeContext};
use swash::text::Script;
use swash::zeno::{Mask, Origin, Placement, Scratch};
use swash::{CacheKey, FontRef, Metrics};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const FILE_LIMIT: usize = 8 * 1024 * 1024;
const BITMAP_LIMIT: u32 = 254; // Leave one texel of guard on each edge.

pub fn read_bounded(path: &Path) -> Result<Arc<[u8]>> {
    let file = File::open(path).map_err(|_| "open font")?;
    if file.metadata().map_err(|_| "font metadata")?.len() > FILE_LIMIT as u64 {
        return Err("font byte limit");
    }
    let mut bytes = Vec::new();
    file.take((FILE_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "read font")?;
    if bytes.len() > FILE_LIMIT {
        return Err("font byte limit");
    }
    Ok(Arc::from(bytes))
}

pub struct Face {
    bytes: Arc<[u8]>,
    offset: u32,
    key: CacheKey,
    pub metrics: Metrics,
}

impl Face {
    pub fn new(bytes: Arc<[u8]>, index: usize) -> Result<Self> {
        check_static(&bytes, index)?;
        let font = FontRef::from_index(&bytes, index).ok_or("Swash rejected face")?;
        let metrics = font.metrics(&[]);
        if metrics.ascent <= 0.0
            || metrics.descent < 0.0
            || metrics.glyph_count == 0
            || ![metrics.ascent, metrics.descent, metrics.leading]
                .iter()
                .all(|v| v.is_finite())
        {
            return Err("invalid metrics");
        }
        let (offset, key) = (font.offset, font.key);
        Ok(Self {
            bytes,
            offset,
            key,
            metrics,
        })
    }

    pub fn font(&self) -> FontRef<'_> {
        FontRef {
            data: &self.bytes,
            offset: self.offset,
            key: self.key,
        }
    }

    pub fn nominal(&self, ch: char) -> (u16, f32, f32) {
        let font = self.font();
        let id = font.charmap().map(ch);
        let metrics = font.glyph_metrics(&[]);
        (id, metrics.advance_width(id), metrics.lsb(id))
    }
}

fn check_static(bytes: &[u8], index: usize) -> Result<()> {
    if bytes.len() > FILE_LIMIT {
        return Err("font byte limit");
    }
    if bytes.len() < 12 || !bytes.starts_with(b"\0\x01\0\0") {
        return Err("unsupported or truncated static TrueType header");
    }
    if index != 0 {
        return Err("single face requires index zero");
    }
    let count = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    let directory = bytes
        .get(12..12 + count * 16)
        .ok_or("truncated table directory")?;
    let mut required = [None; 7];
    for record in directory.as_chunks::<16>().0 {
        let offset = u32::from_be_bytes(record[8..12].try_into().unwrap()) as usize;
        let length = u32::from_be_bytes(record[12..16].try_into().unwrap()) as usize;
        let end = offset.checked_add(length).ok_or("table range overflow")?;
        let data = bytes.get(offset..end).ok_or("table range out of file")?;
        if matches!(&record[..4], b"fvar" | b"gvar" | b"CFF " | b"CFF2") {
            return Err("unsupported outline format");
        }
        for (slot, tag) in required.iter_mut().zip([
            b"head", b"hhea", b"maxp", b"cmap", b"hmtx", b"loca", b"glyf",
        ]) {
            if &record[..4] == tag && slot.replace(data).is_some() {
                return Err("duplicate required table");
            }
        }
    }
    for (data, minimum) in required.iter().zip([54, 36, 6, 4, 4, 2, 1]) {
        if data.is_none_or(|bytes| bytes.len() < minimum) {
            return Err("missing or truncated required table");
        }
    }
    let head = required[0].unwrap();
    let em = u16::from_be_bytes([head[18], head[19]]);
    if !(16..=16384).contains(&em) {
        return Err("invalid units per em");
    }
    let descender = &required[1].unwrap()[6..8];
    if descender == i16::MIN.to_be_bytes() {
        return Err("unrepresentable signed descender");
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Glyph {
    pub id: u16,
    pub source: Range<usize>,
    pub components: Vec<Range<usize>>,
    pub offset: [f32; 2],
    pub advance: f32,
    pub attached_mark: bool,
}

pub fn shape(
    context: &mut ShapeContext,
    face: FontRef<'_>,
    text: &str,
    size: f32,
    features: &[(&str, u16)],
) -> Vec<Glyph> {
    let mut shaper = context
        .builder(face)
        .script(Script::Latin)
        .direction(Direction::LeftToRight)
        .size(size)
        .features(features.iter().copied())
        .build();
    shaper.add_str(text);
    let mut glyphs = Vec::new();
    shaper.shape_with(|cluster| {
        let source = cluster.source.to_range();
        assert!(
            text.get(source.clone()).is_some(),
            "invalid UTF-8 source range"
        );
        for glyph in cluster.glyphs {
            glyphs.push(Glyph {
                id: glyph.id,
                source: source.clone(),
                components: cluster
                    .components
                    .iter()
                    .map(|component| component.to_range())
                    .collect(),
                // OpenType glyph offsets are Y-up. The layout uses Y-down.
                offset: [glyph.x, -glyph.y],
                advance: glyph.advance,
                attached_mark: glyph.info.is_mark(),
            });
        }
    });
    glyphs
}

#[derive(Default)]
pub struct Raster {
    context: ScaleContext,
    outline: Outline,
    scratch: Scratch,
    data: Vec<u8>,
}

impl Raster {
    fn outline(&mut self, face: FontRef<'_>, id: u16, size: f32, hinted: bool) -> Result<bool> {
        self.outline.clear();
        let ok = self
            .context
            .builder(face)
            .size(size)
            .hint(hinted)
            .build()
            .scale_outline_into(id, &mut self.outline);
        if !ok || self.outline.points().is_empty() {
            return Ok(false);
        }
        if self.outline.points().len() > 16384
            || self.outline.points().iter().any(|p| {
                ![p.x, p.y]
                    .iter()
                    .all(|c| c.is_finite() && c.abs() <= 8192.0)
            })
        {
            return Err("outline complexity or coordinate limit");
        }
        Ok(true)
    }

    pub fn bounds(&mut self, face: &Face, id: u16, size: f32) -> Result<Option<[f32; 4]>> {
        if !self.outline(face.font(), id, size, false)? {
            return Ok(None);
        }
        let b = self.outline.bounds();
        Ok(Some([b.min.x, -b.max.y, b.max.x, -b.min.y]))
    }

    pub fn mask(
        &mut self,
        face: FontRef<'_>,
        id: u16,
        ppem: u32,
        hinted: bool,
    ) -> Result<Option<(Placement, &[u8])>> {
        if !(8..=128).contains(&ppem) {
            return Err("invalid raster size");
        }
        if !self.outline(face, id, ppem as f32, hinted)? {
            return Ok(None);
        }
        let mut mask = Mask::with_scratch(self.outline.path(), &mut self.scratch);
        let mut dimensions = [0; 2];
        mask.origin(Origin::BottomLeft)
            .inspect(|_, w, h| dimensions = [w, h]);
        let [w, h] = dimensions;
        if w > BITMAP_LIMIT || h > BITMAP_LIMIT {
            return Err("bitmap dimension limit");
        }
        if w == 0 || h == 0 {
            return Ok(None);
        }
        self.data.clear();
        self.data
            .try_reserve(w as usize * h as usize)
            .map_err(|_| "bitmap allocation")?;
        self.data.resize(w as usize * h as usize, 0);
        let placement = mask.render_into(&mut self.data, None);
        if [placement.width, placement.height] != dimensions {
            return Err("bitmap placement changed");
        }
        Ok(Some((placement, &self.data)))
    }
}
