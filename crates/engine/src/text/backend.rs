use std::ops::Range;
use std::sync::Arc;

use swash::scale::ScaleContext;
use swash::scale::outline::Outline;
use swash::shape::{Direction, ShapeContext};
use swash::text::{Category, Codepoint, Script};
use swash::zeno::{Fill, Scratch};
use swash::{CacheKey, FontRef};

use super::{FontError, LayoutError};

/// CPU ownership and the stable backend identity for a single admitted face.
pub(super) struct Face {
    pub bytes: Arc<[u8]>,
    offset: u32,
    key: CacheKey,
    pub units_per_em: u16,
    pub glyph_count: u16,
    pub line_metrics: [f32; 3],
    loca: Range<usize>,
    glyf: Range<usize>,
    long_loca: bool,
}

impl Face {
    pub fn new(bytes: Arc<[u8]>, index: usize) -> Result<Self, FontError> {
        let admission = validate(&bytes, index)?;
        let font =
            FontRef::from_index(&bytes, index).ok_or(FontError::InvalidFont("face rejected"))?;
        let metrics = font.metrics(&[]);
        let line = [metrics.ascent, metrics.descent, metrics.leading];
        if metrics.units_per_em != admission.units_per_em
            || metrics.glyph_count != admission.glyph_count
            || line != admission.line.map(f32::from)
        {
            return Err(FontError::InvalidFont("inconsistent backend metrics"));
        }
        let (offset, key) = (font.offset, font.key);
        Ok(Self {
            bytes,
            offset,
            key,
            units_per_em: metrics.units_per_em,
            glyph_count: metrics.glyph_count,
            line_metrics: [line[0], line[1], line[2].max(0.0)],
            loca: admission.loca,
            glyf: admission.glyf,
            long_loca: admission.long_loca,
        })
    }

    pub(super) fn borrowed(&self) -> FontRef<'_> {
        FontRef {
            data: &self.bytes,
            offset: self.offset,
            key: self.key,
        }
    }

    pub fn space_advance(&self, scale: f32) -> f32 {
        let font = self.borrowed();
        let id = font.charmap().map(' ');
        let advance = font.glyph_metrics(&[]).advance_width(id);
        if id == 0 || !advance.is_finite() || advance <= 0.0 {
            0.6 * f32::from(self.units_per_em) * scale
        } else {
            advance * scale
        }
    }

    #[cfg(test)]
    pub fn same_cache_identity(&self, other: &Self) -> bool {
        self.borrowed().key == other.borrowed().key
    }

    fn glyph_data(&self, id: u16) -> &[u8] {
        let loca = &self.bytes[self.loca.clone()];
        let n = usize::from(id);
        let start = glyph_offset(loca, n, self.long_loca);
        let end = glyph_offset(loca, n + 1, self.long_loca);
        &self.bytes[self.glyf.start + start..self.glyf.start + end]
    }
}

struct Admission {
    units_per_em: u16,
    glyph_count: u16,
    line: [i16; 3],
    loca: Range<usize>,
    glyf: Range<usize>,
    long_loca: bool,
}

fn validate(data: &[u8], index: usize) -> Result<Admission, FontError> {
    if data.len() < 12 {
        return Err(FontError::InvalidFont("truncated sfnt header"));
    }
    if !data.starts_with(b"\0\x01\0\0") {
        return Err(FontError::UnsupportedFormat);
    }
    if index != 0 {
        return Err(FontError::InvalidFaceIndex { index });
    }
    let tags = [
        b"head", b"hhea", b"maxp", b"cmap", b"hmtx", b"loca", b"glyf", b"OS/2", b"vhea",
    ];
    let directory_end = 12 + usize::from(u16_at(data, 4)) * 16;
    let dir = data
        .get(12..directory_end)
        .ok_or(FontError::InvalidFont("truncated table directory"))?;
    let mut ranges = [const { None }; 9];
    for row in dir.as_chunks::<16>().0 {
        let tag = &row[..4];
        if matches!(tag, b"fvar" | b"gvar" | b"avar" | b"CFF " | b"CFF2") {
            return Err(FontError::UnsupportedFormat);
        }
        let start = u32_at(row, 8) as usize;
        let len = u32_at(row, 12) as usize;
        let end = start
            .checked_add(len)
            .ok_or(FontError::InvalidFont("table range overflow"))?;
        if end > data.len() || (len != 0 && start < directory_end) {
            return Err(FontError::InvalidFont("table range outside font data"));
        }
        if let Some(slot) = tags.iter().position(|&required| required == tag)
            && ranges[slot].replace(start..end).is_some()
        {
            return Err(FontError::InvalidFont("duplicate font table"));
        }
    }
    for (range, min) in ranges.iter().zip([54, 36, 6, 4, 4, 2, 1]) {
        if range.as_ref().is_none_or(|r| r.len() < min) {
            return Err(FontError::InvalidFont(
                "missing or truncated required table",
            ));
        }
    }
    let table = |slot: usize| &data[ranges[slot].as_ref().unwrap().clone()];
    let head = table(0);
    let units_per_em = u16_at(head, 18);
    if !(16..=16384).contains(&units_per_em) || u32_at(head, 12) != 0x5f0f_3cf5 {
        return Err(FontError::InvalidFont("invalid head table"));
    }
    let long_loca = match i16_at(head, 50) {
        0 => false,
        1 => true,
        _ => return Err(FontError::InvalidFont("invalid loca format")),
    };
    let glyph_count = u16_at(table(2), 4);
    let hhea = table(1);
    let full_metrics = usize::from(u16_at(hhea, 34));
    let count = usize::from(glyph_count);
    if full_metrics == 0 || full_metrics > count || table(4).len() < count * 2 + full_metrics * 2 {
        return Err(FontError::InvalidFont("invalid horizontal advance table"));
    }
    validate_cmap(table(3), glyph_count)?;

    let hhea_line = [i16_at(hhea, 4), i16_at(hhea, 6), i16_at(hhea, 8)];
    let mut selected = hhea_line;
    if ranges[7].is_some() {
        let os2 = table(7);
        if os2.len() < 78 {
            return Err(FontError::InvalidFont("truncated OS/2 table"));
        }
        if u16_at(os2, 62) & 0x80 != 0 {
            selected = [i16_at(os2, 68), i16_at(os2, 70), i16_at(os2, 72)];
        }
    }
    if !valid_line(selected) {
        return Err(FontError::InvalidFont("invalid selected line metrics"));
    }
    // Swash materializes vertical metrics even for a horizontal layout.
    if ranges[8].is_some() {
        let vhea = table(8);
        if vhea.len() < 36 || i16_at(vhea, 6) == i16::MIN {
            return Err(FontError::InvalidFont("invalid vertical metrics table"));
        }
    }
    let loca = table(5);
    let glyf_len = table(6).len();
    let entry_bytes = if long_loca { 4 } else { 2 };
    if loca.len() < (count + 1) * entry_bytes {
        return Err(FontError::InvalidFont("truncated glyph location table"));
    }
    let mut previous = 0;
    for i in 0..=count {
        let next = glyph_offset(loca, i, long_loca);
        if next < previous || next > glyf_len {
            return Err(FontError::InvalidFont("invalid glyph location"));
        }
        previous = next;
    }
    if previous == glyph_offset(loca, 0, long_loca) {
        return Err(FontError::InvalidFont("font has no outline data"));
    }
    Ok(Admission {
        units_per_em,
        glyph_count,
        long_loca,
        line: [selected[0], -selected[1], selected[2]],
        loca: ranges[5].take().unwrap(),
        glyf: ranges[6].take().unwrap(),
    })
}

fn valid_line([ascent, descent, _]: [i16; 3]) -> bool {
    ascent > 0 && descent <= 0 && descent != i16::MIN
}

fn validate_cmap(cmap: &[u8], glyph_count: u16) -> Result<(), FontError> {
    let count = usize::from(u16_at(cmap, 2));
    let end = 4 + count * 8;
    let rows = cmap
        .get(4..end)
        .ok_or(FontError::InvalidFont("truncated cmap directory"))?;
    if count == 0 || u16_at(cmap, 0) != 0 {
        return Err(FontError::InvalidFont("invalid cmap header"));
    }
    let mut supported = false;
    let mut checked = Vec::new();
    for row in rows.as_chunks::<8>().0 {
        let platform = u16_at(row, 0);
        let encoding = u16_at(row, 2);
        let offset = u32_at(row, 4) as usize;
        let subtable = cmap
            .get(offset..)
            .filter(|s| offset >= end && s.len() >= 4)
            .ok_or(FontError::InvalidFont("cmap subtable outside table"))?;
        let format = u16_at(subtable, 0);
        if matches!(format as u8, 4 | 12) && !matches!(format, 4 | 12) {
            return Err(FontError::InvalidFont("invalid cmap format"));
        }
        if platform == 3 && encoding == 0 && matches!(format, 4 | 12) {
            return Err(FontError::InvalidFont("symbol cmap overrides Unicode cmap"));
        }
        if (platform == 0 || (platform == 3 && matches!(encoding, 1 | 10)))
            && matches!(format, 4 | 12)
        {
            supported = true;
        }
        // A Unicode subtable can be shared by multiple platform records.
        // Validate each referenced byte range once.
        if matches!(format, 4 | 12) {
            checked.try_reserve(1).map_err(|_| FontError::Allocation)?;
            checked.push(offset);
        }
    }
    if !supported {
        return Err(FontError::InvalidFont("no supported Unicode cmap"));
    }
    checked.sort_unstable();
    checked.dedup();
    for offset in checked {
        let subtable = &cmap[offset..];
        if u16_at(subtable, 0) == 4 {
            validate_cmap4(subtable)?;
        } else {
            validate_cmap12(subtable, glyph_count)?;
        }
    }
    Ok(())
}

fn validate_cmap4(data: &[u8]) -> Result<(), FontError> {
    let invalid = FontError::InvalidFont("invalid format 4 cmap range");
    let data = data
        .get(..usize::from(u16_at(data, 2)))
        .filter(|d| d.len() >= 16)
        .ok_or(invalid)?;
    let doubled = usize::from(u16_at(data, 6));
    if doubled == 0 || doubled % 2 != 0 || data.len() < 16 + 4 * doubled {
        return Err(FontError::InvalidFont("invalid format 4 cmap segments"));
    }
    let start_base = 16 + doubled;
    let range_base = start_base + 2 * doubled;
    let mut previous = None;
    for index in (0..doubled).step_by(2) {
        let start = u16_at(data, start_base + index);
        let end = u16_at(data, 14 + index);
        let displacement = usize::from(u16_at(data, range_base + index));
        if start > end
            || previous.is_some_and(|p| start <= p)
            || (displacement > 0
                && (displacement % 2 != 0
                    || range_base + index + displacement < range_base + doubled
                    || range_base + index + displacement + 2 * usize::from(end - start) + 2
                        > data.len()))
        {
            return Err(FontError::InvalidFont("invalid format 4 cmap segment"));
        }
        previous = Some(end);
    }
    Ok(())
}

fn validate_cmap12(data: &[u8], glyph_count: u16) -> Result<(), FontError> {
    let invalid = || FontError::InvalidFont("invalid format 12 cmap range");
    if data.len() < 16 {
        return Err(invalid());
    }
    let data = data
        .get(..u32_at(data, 4) as usize)
        .filter(|d| d.len() >= 16)
        .ok_or_else(invalid)?;
    let count = u32_at(data, 12) as usize;
    if count == 0 || count > (data.len() - 16) / 12 {
        return Err(invalid());
    }
    let mut previous = None;
    for group in data[16..16 + 12 * count].as_chunks::<12>().0 {
        let start = u32_at(group, 0);
        let end = u32_at(group, 4);
        let first = u32_at(group, 8);
        if start > end
            || end > 0x10ffff
            || previous.is_some_and(|p| start <= p)
            || first
                .checked_add(end - start)
                .is_none_or(|last| last >= u32::from(glyph_count))
        {
            return Err(invalid());
        }
        previous = Some(end);
    }
    Ok(())
}

fn glyph_offset(data: &[u8], index: usize, long: bool) -> usize {
    if long {
        u32_at(data, index * 4) as usize
    } else {
        usize::from(u16_at(data, index * 2)) * 2
    }
}

fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([data[offset], data[offset + 1]])
}

fn i16_at(data: &[u8], offset: usize) -> i16 {
    i16::from_be_bytes([data[offset], data[offset + 1]])
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap())
}

/// One source fragment under the Latin left-to-right contract.
pub(super) fn check_text(fragment: &str, start: usize) -> Result<(), LayoutError> {
    let mut latin_base = false;
    for (offset, ch) in fragment.char_indices() {
        let latin = ch.script() == Script::Latin
            && matches!(
                ch.category(),
                Category::LowercaseLetter
                    | Category::ModifierLetter
                    | Category::OtherLetter
                    | Category::TitlecaseLetter
                    | Category::UppercaseLetter
            );
        if latin {
            latin_base = true;
        } else if latin_base
            && matches!(ch, '\u{0300}'..='\u{036f}')
            && ch != '\u{034f}'
            && ch.script() == Script::Inherited
            && ch.category() == Category::NonspacingMark
        {
            continue;
        } else if ch == ' '
            || ch.is_ascii_digit()
            || ch.is_ascii_punctuation()
            || "¡¿«»‘’“”‐‑–—…·£€".contains(ch)
        {
            latin_base = false;
        } else {
            return Err(LayoutError::UnsupportedCharacter {
                byte: start + offset,
                character: ch,
            });
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Contexts {
    shape: ShapeContext,
    scale: ScaleContext,
    outline: Outline,
    scratch: Scratch,
}

#[derive(Debug)]
pub(super) enum Ink {
    Empty,
    Outline([f32; 4]),
    Unavailable,
}

#[derive(Debug)]
pub(super) struct Shaped {
    pub id: u16,
    pub source: Range<usize>,
    pub offset: [f32; 2],
    pub advance: f32,
}

impl Contexts {
    pub fn shape(
        &mut self,
        face: &Face,
        input: &str,
        size: f32,
        max: usize,
        glyphs: &mut Vec<Shaped>,
    ) -> Result<(), LayoutError> {
        glyphs.clear();
        let mut shaper = self
            .shape
            .builder(face.borrowed())
            .script(Script::Latin)
            .direction(Direction::LeftToRight)
            .size(size)
            .build();
        shaper.add_str(input);
        let mut state = Ok(());
        shaper.shape_with(|cluster| {
            if state.is_err() {
                return;
            }
            state = (|| {
                let range = cluster.source.to_range();
                if range.is_empty()
                    || input.get(range.clone()).is_none()
                    || cluster
                        .components
                        .iter()
                        .any(|part| input.get(part.to_range()).is_none())
                {
                    return Err(LayoutError::InvalidBackendOutput);
                }
                if cluster.glyphs.len() > max - glyphs.len() {
                    return Err(LayoutError::GlyphLimit);
                }
                glyphs
                    .try_reserve(cluster.glyphs.len())
                    .map_err(|_| LayoutError::Allocation)?;
                for glyph in cluster.glyphs {
                    if glyph.id >= face.glyph_count
                        || ![glyph.advance, glyph.x, glyph.y]
                            .into_iter()
                            .all(f32::is_finite)
                    {
                        return Err(LayoutError::InvalidBackendOutput);
                    }
                    glyphs.push(Shaped {
                        id: glyph.id,
                        source: range.clone(),
                        offset: [glyph.x, -glyph.y],
                        advance: glyph.advance,
                    });
                }
                Ok(())
            })();
        });
        state
    }

    pub fn glyph_ink(&mut self, face: &Face, id: u16, scale: f32) -> Ink {
        let data = face.glyph_data(id);
        if data.is_empty() || (data.len() >= 10 && i16_at(data, 0) == 0) {
            return Ink::Empty;
        }
        if data.len() < 10 {
            return Ink::Unavailable;
        }
        let contours = i16_at(data, 0);
        if contours > 0 && data.len() < 12 + 2 * contours as usize {
            return Ink::Unavailable;
        }
        self.outline.clear();
        if !self
            .scale
            .builder(face.borrowed())
            .build()
            .scale_outline_into(id, &mut self.outline)
            || self.outline.points().len() > 16384
            || self.outline.points().iter().any(|p| {
                ![p.x, p.y]
                    .into_iter()
                    .all(|v| v.is_finite() && v.abs() <= 131_072.0)
            })
        {
            return Ink::Unavailable;
        }
        if self.outline.points().is_empty() {
            return Ink::Unavailable;
        }
        let bounds = self
            .scratch
            .bounds(self.outline.path(), Fill::NonZero, None);
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            Ink::Empty
        } else {
            Ink::Outline([
                bounds.min.x * scale,
                -bounds.max.y * scale,
                bounds.max.x * scale,
                -bounds.min.y * scale,
            ])
        }
    }
}
