//! Painting and development-mode stylesheet replacement for retained trees.
use super::{
    UiRect,
    gcss::{MAX_BYTES, Stylesheet},
    tree::{WidgetId, WidgetTree},
};
use crate::{
    Color,
    presentation::DrawLayer2d,
    text::{FontHandle, Fonts, HorizontalAlign, LayoutError, TextLayout, TextStyle},
};
use std::{
    collections::BTreeMap,
    io::Read,
    path::PathBuf,
    time::{Duration, Instant},
};

pub struct ThemeFiles {
    paths: Vec<PathBuf>,
    bytes: Vec<Vec<u8>>,
    next: Instant,
}
impl ThemeFiles {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        Self {
            paths,
            bytes: vec![],
            next: Instant::now(),
        }
    }
    /// A forced load or an explicitly requested development poll. Errors leave the active sheet intact.
    pub fn reload(&mut self, tree: &mut WidgetTree, force: bool) -> Result<bool, String> {
        let now = Instant::now();
        if !force && now < self.next {
            return Ok(false);
        }
        self.next = now + Duration::from_millis(350);
        let bytes = self
            .paths
            .iter()
            .map(|p| {
                let mut data = vec![];
                std::fs::File::open(p)?
                    .take(MAX_BYTES as u64 + 1)
                    .read_to_end(&mut data)?;
                Ok(data)
            })
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        if bytes == self.bytes {
            return Ok(false);
        }
        let mut sheet = Stylesheet::default();
        for (p, b) in self.paths.iter().zip(&bytes) {
            sheet.append(
                Stylesheet::parse(&p.display().to_string(), b).map_err(|e| e.to_string())?,
            )?;
        }
        tree.stylesheet(sheet).map_err(|e| e.to_string())?;
        self.bytes = bytes;
        Ok(true)
    }
}
/// Split oversized lines on grapheme boundaries to stay within the text renderer's per-layout budget.
fn fragments(line: &str) -> impl Iterator<Item = &str> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut rest = line;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = if rest.len() <= 2048 {
            rest.len()
        } else {
            rest.grapheme_indices(true)
                .map(|(i, _)| i)
                .find(|i| *i >= 2048)
                .unwrap_or(rest.len())
        };
        let (chunk, tail) = rest.split_at(end);
        rest = tail;
        Some(chunk)
    })
}
pub struct WidgetPainter {
    fonts: Fonts,
    font: FontHandle,
    cache: BTreeMap<(u32, String), TextLayout>,
}
impl WidgetPainter {
    pub fn new(font: FontHandle, fonts: Fonts) -> Self {
        Self {
            fonts,
            font,
            cache: Default::default(),
        }
    }
    pub fn measure(&mut self, text: &str, size: f32) -> Option<TextLayout> {
        if text.len() > 65536 {
            return None;
        }
        let key = (size.to_bits(), text.to_owned());
        if let Some(layout) = self.cache.get(&key) {
            return Some(layout.clone());
        }
        let mut display = std::borrow::Cow::Borrowed(text);
        loop {
            match self.fonts.layout(
                self.font,
                &display,
                TextStyle {
                    size,
                    line_align: HorizontalAlign::Start,
                },
            ) {
                Ok(l) => {
                    if self.cache.len() >= 512 {
                        self.cache.clear();
                    }
                    self.cache.insert(key, l.clone());
                    return Some(l);
                }
                Err(LayoutError::UnsupportedCharacter { .. })
                    if matches!(display, std::borrow::Cow::Borrowed(_)) =>
                {
                    use unicode_segmentation::UnicodeSegmentation;
                    let mut clean = String::with_capacity(text.len());
                    for cluster in text.graphemes(true) {
                        if cluster == "\n"
                            || cluster == "\t"
                            || crate::text::supported_fragment(cluster)
                        {
                            clean.push_str(cluster);
                        } else {
                            clean.push('?');
                        }
                    }
                    display = std::borrow::Cow::Owned(clean);
                }
                _ => return None,
            }
        }
    }
    /// The preferred border-box dimensions for unwrapped text at this style.
    pub fn intrinsic_size(&mut self, text: &str, style: &super::gcss::Style) -> Option<[f32; 2]> {
        let layout = self.measure(text, style.font_size)?;
        let metrics = layout.metrics();
        let [advance, height] = metrics.size();
        let [left, top, right, bottom] = metrics.ink_bounds().unwrap_or([0., 0., advance, height]);
        let extra_lines = metrics.line_count().saturating_sub(1);
        let line_spacing = style.line_height.unwrap_or(style.font_size * 1.4).max(1.);
        let row_height = if extra_lines == 0 {
            height.max(bottom) - top.min(0.)
        } else {
            height
                .max(bottom)
                .max(extra_lines as f32 * line_spacing + line_spacing)
                - top.min(0.)
        };
        let [t, r, b, l] = style.padding;
        Some([
            advance.max(right) - left.min(0.) + l + r + 2. * style.border,
            row_height + t + b + 2. * style.border,
        ])
    }
    pub fn byte_at_x(&mut self, text: &str, size: f32, x: f32) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let mut offsets: Vec<_> = text.grapheme_indices(true).map(|(i, _)| i).collect();
        offsets.push(text.len());
        let idx = offsets.partition_point(|&i| self.advance(&text[..i], size) < x);
        if idx == 0 {
            return 0;
        }
        if idx == offsets.len() {
            return text.len();
        }
        let (before, after) = (offsets[idx - 1], offsets[idx]);
        if x - self.advance(&text[..before], size) < self.advance(&text[..after], size) - x {
            before
        } else {
            after
        }
    }
    pub fn paint(&mut self, tree: &WidgetTree, d: &mut DrawLayer2d<'_>) {
        for &id in tree.order() {
            self.paint_widget(tree, id, d);
        }
    }
    pub fn paint_widget(&mut self, tree: &WidgetTree, id: WidgetId, d: &mut DrawLayer2d<'_>) {
        self.draw(tree, id, d, None)
    }
    pub fn paint_field(
        &mut self,
        tree: &WidgetTree,
        id: WidgetId,
        d: &mut DrawLayer2d<'_>,
        buffer: &super::edit::TextBuffer,
    ) {
        self.draw(tree, id, d, Some(buffer))
    }
    fn draw(
        &mut self,
        tree: &WidgetTree,
        id: WidgetId,
        d: &mut DrawLayer2d<'_>,
        buffer: Option<&super::edit::TextBuffer>,
    ) {
        let Some(w) = tree.widget(id) else {
            return;
        };
        let s = tree.computed(id).unwrap();
        if !s.visible {
            return;
        }
        let clip = tree.clipped(id).unwrap();
        let [cx, cy, cw, ch] = clip.bounds();
        if cw <= 0. || ch <= 0. {
            return;
        }
        let [x, y, width, height] = tree.bounds(id).unwrap().bounds();
        let fade = |c: Color| {
            let [r, g, b, a] = c.components();
            Color::rgba(r, g, b, a * s.opacity)
        };
        if s.radius > 0. {
            super::rounded::paint(
                d,
                tree.bounds(id).unwrap(),
                clip,
                s.radius,
                s.border,
                [fade(s.background), fade(s.border_color)],
            );
        } else if s.background.components()[3] > 0. {
            d.fill_rectangle(cx, cy, cw, ch, fade(s.background));
        }
        let stroke = |d: &mut DrawLayer2d<'_>, thick: f32, color: Color| {
            if thick <= 0. {
                return;
            }
            for [l, t, r, b] in [
                [x, y, x + width, y + thick],
                [x, y + height - thick, x + width, y + height],
                [x, y, x + thick, y + height],
                [x + width - thick, y, x + width, y + height],
            ] {
                let (l, t, r, b) = (l.max(cx), t.max(cy), r.min(cx + cw), b.min(cy + ch));
                if r > l && b > t {
                    d.fill_rectangle(l, t, r - l, b - t, fade(color));
                }
            }
        };
        if s.radius == 0. {
            stroke(d, s.border, s.border_color);
        }
        stroke(d, s.outline, s.outline_color);
        if let Some(buf) = buffer {
            self.draw_edit(tree, id, d, buf);
            return;
        }
        if w.label.is_empty() {
            return;
        }
        let [t, r, b, left] = s.padding;
        let start = x + left + s.border;
        let avail = (width - left - r - 2. * s.border).max(0.);
        let top = y + t + s.border;
        let bottom = (y + height - b - s.border).min(cy + ch);
        let lx = start.max(cx);
        let region = UiRect::new([
            lx,
            cy.max(top),
            (start + avail).min(cx + cw) - lx,
            bottom - cy.max(top),
        ]);
        let Some(region) = region else { return };
        if avail <= 0. {
            return;
        }
        let spacing = s.line_height.unwrap_or(s.font_size * 1.4).max(1.);
        let content_height = (y + height - b - s.border - top).max(0.);
        let text_height = if s.vertical_align != "start" && !s.wrap {
            self.intrinsic_size(&w.label, s)
                .map_or(0., |size| size[1] - t - b - 2. * s.border)
        } else {
            0.
        };
        let slack = if text_height > 0. {
            (content_height - text_height).max(0.)
        } else {
            0.
        };
        let mut py = top
            + match s.vertical_align.as_str() {
                "center" => slack / 2.,
                "end" => slack,
                _ => 0.,
            };
        for paragraph in w.label.split('\n') {
            let mut remaining = paragraph;
            loop {
                if py >= bottom {
                    return;
                }
                let mut suffix = "";
                let line = if (s.wrap || s.ellipsis) && self.advance(remaining, s.font_size) > avail
                {
                    if s.wrap {
                        use unicode_segmentation::UnicodeSegmentation;
                        let end = self.fitting_prefix(remaining, s.font_size, avail);
                        let end = remaining[..end]
                            .rfind(char::is_whitespace)
                            .filter(|i| *i > 0)
                            .unwrap_or_else(|| {
                                end.max(remaining.graphemes(true).next().map_or(0, str::len))
                            });
                        let (line, rest) = remaining.split_at(end);
                        remaining = rest.trim_start();
                        line
                    } else {
                        suffix = "...";
                        let space = avail - self.advance(suffix, s.font_size);
                        let end = self.fitting_prefix(remaining, s.font_size, space);
                        let line = &remaining[..end];
                        remaining = "";
                        line
                    }
                } else {
                    std::mem::take(&mut remaining)
                };
                if py + spacing > cy {
                    let text = if suffix.is_empty() {
                        std::borrow::Cow::Borrowed(line)
                    } else {
                        std::borrow::Cow::Owned(format!("{line}{suffix}"))
                    };
                    if let Some(layout) = self.measure(&text, s.font_size) {
                        let free = avail - layout.metrics().size()[0];
                        let dx = match s.text_align.as_str() {
                            "center" => free / 2.,
                            "end" => free,
                            _ => 0.,
                        };
                        let _ = d.draw_layout_region(
                            &layout,
                            [start + dx, py],
                            fade(s.color),
                            Some(region),
                        );
                    }
                }
                py += spacing;
                if remaining.is_empty() {
                    break;
                }
            }
        }
    }
    fn fitting_prefix(&mut self, text: &str, size: f32, available: f32) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let offsets: Vec<_> = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
            .collect();
        let i = offsets.partition_point(|&i| {
            self.measure(&text[..i], size)
                .is_some_and(|l| l.metrics().size()[0] <= available)
        });
        offsets[i.saturating_sub(1)]
    }
    fn advance(&mut self, text: &str, size: f32) -> f32 {
        fragments(text)
            .filter_map(|part| self.measure(part, size))
            .map(|l| l.metrics().size()[0])
            .sum()
    }
    fn field_origin(
        &mut self,
        tree: &WidgetTree,
        id: WidgetId,
        buf: &super::edit::TextBuffer,
    ) -> Option<([f32; 2], f32, UiRect)> {
        let st = tree.computed(id)?;
        let [x, y, w, h] = tree.bounds(id)?.bounds();
        let [cx, cy, cw, ch] = tree.clipped(id)?.bounds();
        let [t, r, b, l] = st.padding;
        let left = x + l + st.border;
        let top = y + t + st.border;
        let right = x + w - r - st.border;
        let bottom = y + h - b - st.border;
        let line_height = st.line_height.unwrap_or(st.font_size * 1.4).max(1.);
        let prefix = &buf.text()[..buf.caret()];
        let row = prefix.bytes().filter(|x| *x == b'\n').count();
        let last = prefix.rsplit('\n').next().unwrap();
        let dx = (self.advance(last, st.font_size) + 2. - (right - left)).max(0.);
        let dy = ((row + 1) as f32 * line_height - (bottom - top)).max(0.);
        let cl = left.max(cx);
        let ct = top.max(cy);
        let clip = UiRect::new([
            cl,
            ct,
            ((cx + cw).min(right) - cl).max(0.),
            ((cy + ch).min(bottom) - ct).max(0.),
        ])
        .unwrap_or_else(|| UiRect::new([0.; 4]).unwrap());
        Some(([left - dx, top - dy], line_height, clip))
    }
    pub fn field_byte_at(
        &mut self,
        tree: &WidgetTree,
        id: WidgetId,
        buf: &super::edit::TextBuffer,
        p: [f32; 2],
    ) -> usize {
        let Some((at, h, _)) = self.field_origin(tree, id, buf) else {
            return 0;
        };
        let Some(st) = tree.computed(id) else {
            return 0;
        };
        let row = ((p[1] - at[1]) / h).max(0.) as usize;
        let mut base = 0;
        for (i, line) in buf.text().split('\n').enumerate() {
            if i == row {
                return base + self.byte_at_x(line, st.font_size, p[0] - at[0]);
            }
            base += line.len() + 1;
        }
        buf.text().len()
    }
    fn draw_edit(
        &mut self,
        tree: &WidgetTree,
        id: WidgetId,
        d: &mut DrawLayer2d<'_>,
        buf: &super::edit::TextBuffer,
    ) {
        let Some((at, h, clip)) = self.field_origin(tree, id, buf) else {
            return;
        };
        let [cx, cy, cw, ch] = clip.bounds();
        let Some(st) = tree.computed(id) else {
            return;
        };
        let focused = tree.focus() == Some(id);
        let selection = buf.selection();
        let mut base = 0;
        for (i, line) in buf.text().split('\n').enumerate() {
            let y = at[1] + i as f32 * h;
            if y >= cy + ch {
                break;
            }
            let end = base + line.len();
            if y + h > cy {
                let paint_rect = |d: &mut DrawLayer2d<'_>, x: f32, w: f32, color| {
                    let l = x.max(cx);
                    let t = y.max(cy);
                    let r = (x + w).min(cx + cw);
                    let b = (y + h).min(cy + ch);
                    if r > l && b > t {
                        d.fill_rectangle(l, t, r - l, b - t, color);
                    }
                };
                let lo = selection.start.max(base);
                let hi = selection.end.min(end);
                if focused && lo < hi {
                    let x = self.advance(&line[..lo - base], st.font_size);
                    let r = self.advance(&line[..hi - base], st.font_size);
                    paint_rect(d, at[0] + x, r - x, Color::rgba(0.23, 0.39, 0.47, 0.9));
                }
                let mut left = at[0];
                for part in fragments(line) {
                    if left >= cx + cw {
                        break;
                    }
                    if let Some(layout) = self.measure(part, st.font_size) {
                        let advance = layout.metrics().size()[0];
                        if left + advance > cx {
                            let _ = d.draw_layout_region(&layout, [left, y], st.color, Some(clip));
                        }
                        left += advance;
                    }
                }
                if focused && (base..=end).contains(&buf.caret()) {
                    let x = at[0] + self.advance(&line[..buf.caret() - base], st.font_size);
                    paint_rect(d, x, 1.5, st.color);
                    if !buf.preedit().is_empty()
                        && let Some(layout) = self.measure(buf.preedit(), st.font_size)
                    {
                        let _ = d.draw_layout_region(&layout, [x, y], st.outline_color, Some(clip));
                    }
                }
            }
            base = end + 1;
        }
    }
}
