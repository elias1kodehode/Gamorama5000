//! CPU sprite authoring kit: [`SpriteImage`], ASCII [`PixelSprite`], and
//! geometric [`SpriteCanvas`] baking directly to GPU textures.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::error::Error;
use std::fmt;

use crate::{Color, TextureError, TextureFilter, TextureHandle, TextureRegistry};

const MAX_SPRITE_DIMENSION: u32 = 4096;

fn color_to_rgba8(color: Color) -> [u8; 4] {
    color
        .components()
        .map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn checked_byte_len(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 || width > MAX_SPRITE_DIMENSION || height > MAX_SPRITE_DIMENSION {
        return None;
    }
    usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)
}

/// Owned, top-down RGBA8 CPU image for procedural sprite authoring, cleanup,
/// strip packing, and single-call GPU upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl SpriteImage {
    /// Allocates a `width x height` fully transparent RGBA8 image.
    ///
    /// Returns `None` if either dimension is zero or exceeds `4096`.
    pub fn new_transparent(width: u32, height: u32) -> Option<Self> {
        let bytes = checked_byte_len(width, height)?;
        Some(Self {
            width,
            height,
            rgba: vec![0; bytes],
        })
    }

    /// Wraps an existing tightly packed top-down RGBA8 buffer.
    ///
    /// Returns `None` if dimensions are invalid or `rgba.len() != width * height * 4`.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = checked_byte_len(width, height)?;
        if rgba.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Copies a [`crate::assets::DecodedPng`] into an editable [`SpriteImage`].
    #[cfg(feature = "asset-png")]
    pub fn from_decoded_png(png: &crate::assets::DecodedPng) -> Self {
        let [width, height] = png.size();
        Self {
            width,
            height,
            rgba: png.rgba().to_vec(),
        }
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub const fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }

    fn pixel_offset(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some((y as usize * self.width as usize + x as usize) * 4)
    }

    /// Returns the `[r, g, b, a]` pixel at `(x, y)` (top-left origin), or `None`
    /// if out of bounds.
    pub fn get_pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let offset = self.pixel_offset(x, y)?;
        Some([
            self.rgba[offset],
            self.rgba[offset + 1],
            self.rgba[offset + 2],
            self.rgba[offset + 3],
        ])
    }

    /// Overwrites the pixel at `(x, y)` with raw RGBA8 bytes. Returns `false` if out of bounds.
    pub fn set_pixel_rgba(&mut self, x: u32, y: u32, rgba: [u8; 4]) -> bool {
        let Some(offset) = self.pixel_offset(x, y) else {
            return false;
        };
        self.rgba[offset..offset + 4].copy_from_slice(&rgba);
        true
    }

    /// Overwrites the pixel at `(x, y)` with `color`. Returns `false` if out of bounds.
    pub fn set_pixel(&mut self, x: u32, y: u32, color: Color) -> bool {
        self.set_pixel_rgba(x, y, color_to_rgba8(color))
    }

    /// Returns a copy of this image mirrored horizontally (left-to-right).
    pub fn flip_horizontal(&self) -> Self {
        let mut out =
            Self::new_transparent(self.width, self.height).expect("valid existing dimensions");
        for y in 0..self.height {
            for x in 0..self.width {
                let px = self.get_pixel(x, y).expect("in bounds");
                out.set_pixel_rgba(self.width - 1 - x, y, px);
            }
        }
        out
    }

    /// Treats `self` as the left half of a symmetric sprite and returns a
    /// horizontally symmetric `(2 * width) x height` image with the mirrored
    /// copy placed on the right. Returns `None` if `2 * width` exceeds `4096`.
    pub fn mirror_left_to_right(&self) -> Option<Self> {
        let full_w = self.width.checked_mul(2)?;
        let mut out = Self::new_transparent(full_w, self.height)?;
        for y in 0..self.height {
            for x in 0..self.width {
                let px = self.get_pixel(x, y).expect("in bounds");
                out.set_pixel_rgba(x, y, px);
                out.set_pixel_rgba(full_w - 1 - x, y, px);
            }
        }
        Some(out)
    }

    /// Adds a 1px 4-neighbor silhouette outline around every non-transparent
    /// pixel (`alpha > 0`) into transparent neighbors, expanding the canvas by
    /// 1 pixel on each side (`(width + 2) x (height + 2)`) so edge pixels are
    /// never clipped.
    pub fn with_outline(&self, color: Color) -> Self {
        let Some(padded_w) = self.width.checked_add(2) else {
            return self.with_outline_in_place(color);
        };
        let Some(padded_h) = self.height.checked_add(2) else {
            return self.with_outline_in_place(color);
        };
        let Some(mut padded) = Self::new_transparent(padded_w, padded_h) else {
            return self.with_outline_in_place(color);
        };
        for y in 0..self.height {
            for x in 0..self.width {
                let px = self.get_pixel(x, y).expect("in bounds");
                padded.set_pixel_rgba(x + 1, y + 1, px);
            }
        }
        padded.with_outline_in_place(color)
    }

    /// Adds a 1px 4-neighbor silhouette outline into transparent neighbors
    /// without changing the image dimensions.
    pub fn with_outline_in_place(&self, color: Color) -> Self {
        let outline = color_to_rgba8(color);
        let mut out = self.clone();
        for y in 0..self.height {
            for x in 0..self.width {
                let px = self.get_pixel(x, y).expect("in bounds");
                if px[3] != 0 {
                    continue;
                }
                let has_opaque_neighbor = (x > 0 && self.get_pixel(x - 1, y).unwrap()[3] > 0)
                    || (x + 1 < self.width && self.get_pixel(x + 1, y).unwrap()[3] > 0)
                    || (y > 0 && self.get_pixel(x, y - 1).unwrap()[3] > 0)
                    || (y + 1 < self.height && self.get_pixel(x, y + 1).unwrap()[3] > 0);
                if has_opaque_neighbor {
                    out.set_pixel_rgba(x, y, outline);
                }
            }
        }
        out
    }

    /// Integer nearest-neighbor upscale (`(width * factor) x (height * factor)`).
    ///
    /// Returns `None` if `factor == 0` or the resulting dimensions exceed `4096`.
    pub fn scale_nearest(&self, factor: u32) -> Option<Self> {
        if factor == 0 {
            return None;
        }
        let dst_w = self.width.checked_mul(factor)?;
        let dst_h = self.height.checked_mul(factor)?;
        let mut out = Self::new_transparent(dst_w, dst_h)?;
        for y in 0..self.height {
            for x in 0..self.width {
                let px = self.get_pixel(x, y).expect("in bounds");
                for dy in 0..factor {
                    for dx in 0..factor {
                        out.set_pixel_rgba(x * factor + dx, y * factor + dy, px);
                    }
                }
            }
        }
        Some(out)
    }

    /// BFS flood-fills from all 4 corners, turning connected non-transparent
    /// background pixels whose RGB channels stay within `tolerance` (max
    /// per-channel absolute difference) of their starting corner color
    /// completely transparent (`[0, 0, 0, 0]`).
    pub fn flood_fill_transparent_from_corners(&mut self, tolerance: u8) {
        let w = self.width;
        let h = self.height;
        let mut visited = vec![false; (w as usize) * (h as usize)];
        let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
        let mut queue = VecDeque::new();

        for (sx, sy) in corners {
            let start_idx = sy as usize * w as usize + sx as usize;
            if visited[start_idx] {
                continue;
            }
            let seed = self.get_pixel(sx, sy).expect("corner in bounds");
            if seed[3] == 0 {
                continue;
            }
            let reference = [seed[0], seed[1], seed[2]];
            visited[start_idx] = true;
            queue.push_back((sx, sy));

            while let Some((x, y)) = queue.pop_front() {
                self.set_pixel_rgba(x, y, [0, 0, 0, 0]);
                let neighbors = [
                    x.checked_sub(1).map(|nx| (nx, y)),
                    (x + 1 < w).then_some((x + 1, y)),
                    y.checked_sub(1).map(|ny| (x, ny)),
                    (y + 1 < h).then_some((x, y + 1)),
                ];
                for (nx, ny) in neighbors.into_iter().flatten() {
                    let nidx = ny as usize * w as usize + nx as usize;
                    if visited[nidx] {
                        continue;
                    }
                    let px = self.get_pixel(nx, ny).expect("neighbor in bounds");
                    if px[3] > 0
                        && rgb_within_tolerance([px[0], px[1], px[2]], reference, tolerance)
                    {
                        visited[nidx] = true;
                        queue.push_back((nx, ny));
                    }
                }
            }
        }
    }

    /// Crops empty transparent (`alpha == 0`) outer margins.
    ///
    /// If every pixel is transparent, returns a `1 x 1` transparent image.
    pub fn trim_transparent(&self) -> Self {
        let mut min_x = self.width;
        let mut min_y = self.height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut found = false;

        for y in 0..self.height {
            for x in 0..self.width {
                if self.get_pixel(x, y).expect("in bounds")[3] > 0 {
                    found = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if !found {
            return Self::new_transparent(1, 1).expect("1x1 is valid");
        }
        let crop_w = max_x - min_x + 1;
        let crop_h = max_y - min_y + 1;
        let mut out = Self::new_transparent(crop_w, crop_h).expect("cropped bounds are valid");
        for y in 0..crop_h {
            for x in 0..crop_w {
                let px = self.get_pixel(min_x + x, min_y + y).expect("in bounds");
                out.set_pixel_rgba(x, y, px);
            }
        }
        out
    }

    /// Packs identically sized animation `frames` left-to-right into a single
    /// horizontal spritesheet strip ready for `SpriteSheet::grid(tex, frames.len() as u32, 1)`.
    ///
    /// Returns `None` if `frames` is empty, frame dimensions differ, or the
    /// packed width exceeds `4096`.
    pub fn pack_strip(frames: &[Self]) -> Option<Self> {
        let first = frames.first()?;
        let frame_w = first.width;
        let frame_h = first.height;
        if frames
            .iter()
            .any(|f| f.width != frame_w || f.height != frame_h)
        {
            return None;
        }
        let count = u32::try_from(frames.len()).ok()?;
        let total_w = frame_w.checked_mul(count)?;
        let mut strip = Self::new_transparent(total_w, frame_h)?;
        for (i, frame) in frames.iter().enumerate() {
            let x_offset = i as u32 * frame_w;
            for y in 0..frame_h {
                for x in 0..frame_w {
                    let px = frame.get_pixel(x, y).expect("in bounds");
                    strip.set_pixel_rgba(x_offset + x, y, px);
                }
            }
        }
        Some(strip)
    }

    /// Uploads this image to `registry` as an immutable GPU texture.
    pub fn upload(
        &self,
        registry: &mut TextureRegistry<'_>,
        filter: TextureFilter,
    ) -> Result<TextureHandle, TextureError> {
        registry.register_sprite_image(self, filter)
    }
}

fn rgb_within_tolerance(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a[0].abs_diff(b[0]) <= tolerance
        && a[1].abs_diff(b[1]) <= tolerance
        && a[2].abs_diff(b[2]) <= tolerance
}

/// Failure when parsing an ASCII pixel-art sprite via [`PixelSprite`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpriteParseError {
    /// No rows were provided or the rows had zero width.
    Empty,
    /// A row's character count did not match the first row.
    RaggedRow {
        row: usize,
        expected_width: usize,
        actual_width: usize,
    },
    /// A character was neither in the palette nor a default transparent marker (`.` or space).
    UnknownChar { row: usize, col: usize, ch: char },
    /// Resulting sprite dimensions exceed the supported limit (`4096 x 4096`).
    TooLarge { width: usize, height: usize },
}

impl fmt::Display for SpriteParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("pixel sprite must have at least one non-empty row"),
            Self::RaggedRow {
                row,
                expected_width,
                actual_width,
            } => write!(
                f,
                "pixel sprite row {row} has width {actual_width}, expected {expected_width}"
            ),
            Self::UnknownChar { row, col, ch } => write!(
                f,
                "unknown palette character {ch:?} at row {row}, column {col}"
            ),
            Self::TooLarge { width, height } => write!(
                f,
                "pixel sprite dimensions {width}x{height} exceed limit {MAX_SPRITE_DIMENSION}"
            ),
        }
    }
}

impl Error for SpriteParseError {}

/// ASCII + palette pixel-art parser producing [`SpriteImage`] values.
///
/// `.` and `' '` default to transparent unless overridden in `palette`.
pub struct PixelSprite;

impl PixelSprite {
    /// Parses `rows` using `palette` into a [`SpriteImage`].
    pub fn parse(
        palette: &[(char, Color)],
        rows: &[&str],
    ) -> Result<SpriteImage, SpriteParseError> {
        if rows.is_empty() {
            return Err(SpriteParseError::Empty);
        }
        let width = rows[0].chars().count();
        let height = rows.len();
        if width == 0 {
            return Err(SpriteParseError::Empty);
        }
        for (row_idx, row) in rows.iter().enumerate() {
            let len = row.chars().count();
            if len != width {
                return Err(SpriteParseError::RaggedRow {
                    row: row_idx,
                    expected_width: width,
                    actual_width: len,
                });
            }
        }
        let w = u32::try_from(width).ok();
        let h = u32::try_from(height).ok();
        let Some(mut image) = w
            .zip(h)
            .and_then(|(w, h)| SpriteImage::new_transparent(w, h))
        else {
            return Err(SpriteParseError::TooLarge { width, height });
        };

        for (row_idx, row) in rows.iter().enumerate() {
            for (col_idx, ch) in row.chars().enumerate() {
                if let Some(&(_, color)) = palette.iter().rev().find(|&&(key, _)| key == ch) {
                    image.set_pixel(col_idx as u32, row_idx as u32, color);
                } else if ch == '.' || ch == ' ' {
                    // Transparent by default.
                } else {
                    return Err(SpriteParseError::UnknownChar {
                        row: row_idx,
                        col: col_idx,
                        ch,
                    });
                }
            }
        }
        Ok(image)
    }

    /// Parses the left half of a horizontally symmetric sprite and mirrors it
    /// left-to-right into a `(2 * half_width) x height` [`SpriteImage`].
    pub fn parse_mirrored_x(
        palette: &[(char, Color)],
        left_half_rows: &[&str],
    ) -> Result<SpriteImage, SpriteParseError> {
        let half = Self::parse(palette, left_half_rows)?;
        let full_w = half.width() as usize * 2;
        let height = half.height() as usize;
        half.mirror_left_to_right()
            .ok_or(SpriteParseError::TooLarge {
                width: full_w,
                height,
            })
    }
}

/// Deterministic CPU 2D shape-to-texture baker with straight-alpha source-over
/// blending and smooth 1px edge anti-aliasing.
#[derive(Clone, Debug)]
pub struct SpriteCanvas {
    image: SpriteImage,
}

impl SpriteCanvas {
    /// Creates a transparent `width x height` drawing canvas.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Some(Self {
            image: SpriteImage::new_transparent(width, height)?,
        })
    }

    /// Wraps an existing [`SpriteImage`] for further drawing.
    pub fn from_image(image: SpriteImage) -> Self {
        Self { image }
    }

    pub const fn width(&self) -> u32 {
        self.image.width()
    }

    pub const fn height(&self) -> u32 {
        self.image.height()
    }

    pub fn as_image(&self) -> &SpriteImage {
        &self.image
    }

    pub fn into_image(self) -> SpriteImage {
        self.image
    }

    /// Overwrites every pixel with `color`.
    pub fn clear(&mut self, color: Color) {
        let rgba = color_to_rgba8(color);
        for chunk in self.image.rgba.as_chunks_mut::<4>().0 {
            *chunk = rgba;
        }
    }

    /// Fills the axis-aligned rectangle `[x, x + w) x [y, y + h)`.
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if ![x, y, w, h].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let x0 = x.floor().max(0.0) as u32;
        let y0 = y.floor().max(0.0) as u32;
        let x1 = ((x + w).ceil().max(0.0) as u32).min(self.width());
        let y1 = ((y + h).ceil().max(0.0) as u32).min(self.height());
        let right = x + w;
        let bottom = y + h;
        for py in y0..y1 {
            let cy = py as f32 + 0.5;
            if cy < y || cy >= bottom {
                continue;
            }
            for px in x0..x1 {
                let cx = px as f32 + 0.5;
                if cx >= x && cx < right {
                    self.blend_pixel(px, py, color);
                }
            }
        }
    }

    /// Fills a rounded rectangle with corner `radius` clamped to `0..=min(w, h) / 2`.
    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) {
        if ![x, y, w, h, radius].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = radius.clamp(0.0, 0.5 * w.min(h));
        let half_w = w * 0.5;
        let half_h = h * 0.5;
        let mid_x = x + half_w;
        let mid_y = y + half_h;
        let inner_w = half_w - r;
        let inner_h = half_h - r;

        let x0 = (x - 1.0).floor().max(0.0) as u32;
        let y0 = (y - 1.0).floor().max(0.0) as u32;
        let x1 = ((x + w + 1.0).ceil().max(0.0) as u32).min(self.width());
        let y1 = ((y + h + 1.0).ceil().max(0.0) as u32).min(self.height());

        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - mid_y).abs() - inner_h;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - mid_x).abs() - inner_w;
                let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color.with_alpha(color.a() * cov));
                }
            }
        }
    }

    /// Fills a circle centered at `(cx, cy)` with `radius`.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        if ![cx, cy, radius].into_iter().all(f32::is_finite) || radius <= 0.0 {
            return;
        }
        let pad = radius + 1.0;
        let x0 = (cx - pad).floor().max(0.0) as u32;
        let y0 = (cy - pad).floor().max(0.0) as u32;
        let x1 = ((cx + pad).ceil().max(0.0) as u32).min(self.width());
        let y1 = ((cy + pad).ceil().max(0.0) as u32).min(self.height());

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = dx.hypot(dy) - radius;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color.with_alpha(color.a() * cov));
                }
            }
        }
    }

    /// Strokes a circle centered at `(cx, cy)` with `radius` and centered ring `thickness`.
    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, color: Color) {
        if ![cx, cy, radius, thickness].into_iter().all(f32::is_finite)
            || radius <= 0.0
            || thickness <= 0.0
        {
            return;
        }
        let half_t = thickness * 0.5;
        let pad = radius + half_t + 1.0;
        let x0 = (cx - pad).floor().max(0.0) as u32;
        let y0 = (cy - pad).floor().max(0.0) as u32;
        let x1 = ((cx + pad).ceil().max(0.0) as u32).min(self.width());
        let y1 = ((cy + pad).ceil().max(0.0) as u32).min(self.height());

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = (dx.hypot(dy) - radius).abs() - half_t;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color.with_alpha(color.a() * cov));
                }
            }
        }
    }

    /// Strokes a rounded-cap line segment from `(x0, y0)` to `(x1, y1)` with `thickness`.
    pub fn stroke_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        color: Color,
    ) {
        if ![x0, y0, x1, y1, thickness].into_iter().all(f32::is_finite) || thickness <= 0.0 {
            return;
        }
        let half_t = thickness * 0.5;
        let pad = half_t + 1.0;
        let min_x = (x0.min(x1) - pad).floor().max(0.0) as u32;
        let min_y = (y0.min(y1) - pad).floor().max(0.0) as u32;
        let max_x = ((x0.max(x1) + pad).ceil().max(0.0) as u32).min(self.width());
        let max_y = ((y0.max(y1) + pad).ceil().max(0.0) as u32).min(self.height());
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        for py in min_y..max_y {
            let sy = py as f32 + 0.5;
            for px in min_x..max_x {
                let sx = px as f32 + 0.5;
                let t = if len_sq > 0.0 {
                    (((sx - x0) * vx + (sy - y0) * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = x0 + t * vx;
                let cy = y0 + t * vy;
                let dist = (sx - cx).hypot(sy - cy) - half_t;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color.with_alpha(color.a() * cov));
                }
            }
        }
    }

    /// Fills a closed polygon defined by `points` using deterministic 2×2
    /// supersampled even-odd rasterization.
    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3
            || points
                .iter()
                .any(|&(x, y)| !x.is_finite() || !y.is_finite())
        {
            return;
        }
        let mut min_xf = f32::INFINITY;
        let mut min_yf = f32::INFINITY;
        let mut max_xf = f32::NEG_INFINITY;
        let mut max_yf = f32::NEG_INFINITY;
        for &(x, y) in points {
            min_xf = min_xf.min(x);
            min_yf = min_yf.min(y);
            max_xf = max_xf.max(x);
            max_yf = max_yf.max(y);
        }
        let x0 = min_xf.floor().max(0.0) as u32;
        let y0 = min_yf.floor().max(0.0) as u32;
        let x1 = (max_xf.ceil().max(0.0) as u32).min(self.width());
        let y1 = (max_yf.ceil().max(0.0) as u32).min(self.height());

        const SUBSAMPLES: [(f32, f32); 4] =
            [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
        for py in y0..y1 {
            for px in x0..x1 {
                let mut hits = 0u32;
                for (ox, oy) in SUBSAMPLES {
                    if point_in_polygon(px as f32 + ox, py as f32 + oy, points) {
                        hits += 1;
                    }
                }
                if hits > 0 {
                    let cov = hits as f32 * 0.25;
                    self.blend_pixel(px, py, color.with_alpha(color.a() * cov));
                }
            }
        }
    }

    fn blend_pixel(&mut self, x: u32, y: u32, color: Color) {
        let [sr, sg, sb, sa] = color.components();
        if sa <= 0.0 {
            return;
        }
        if sa >= 1.0 {
            self.image.set_pixel_rgba(x, y, color_to_rgba8(color));
            return;
        }
        let Some([dr8, dg8, db8, da8]) = self.image.get_pixel(x, y) else {
            return;
        };
        let dr = f32::from(dr8) / 255.0;
        let dg = f32::from(dg8) / 255.0;
        let db = f32::from(db8) / 255.0;
        let da = f32::from(da8) / 255.0;

        let inv_sa = 1.0 - sa;
        let out_a = sa + da * inv_sa;
        if out_a <= 0.0 {
            self.image.set_pixel_rgba(x, y, [0, 0, 0, 0]);
            return;
        }
        let out_r = (sr * sa + dr * da * inv_sa) / out_a;
        let out_g = (sg * sa + dg * da * inv_sa) / out_a;
        let out_b = (sb * sa + db * da * inv_sa) / out_a;
        self.image
            .set_pixel(x, y, Color::rgba(out_r, out_g, out_b, out_a));
    }
}

fn point_in_polygon(px: f32, py: f32, points: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = points.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = points[i];
        let (xj, yj) = points[j];
        let crosses = (yi > py) != (yj > py);
        if crosses {
            let x_intersect = (xj - xi) * (py - yi) / (yj - yi) + xi;
            if px < x_intersect {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_sprite_parse_and_mirrored_x_validate_and_populate_pixels() {
        let red = Color::rgba(1.0, 0.0, 0.0, 1.0);
        let cyan = Color::rgba(0.0, 1.0, 1.0, 1.0);
        let palette = [('R', red), ('C', cyan)];

        assert_eq!(
            PixelSprite::parse(&palette, &[]),
            Err(SpriteParseError::Empty)
        );
        assert_eq!(
            PixelSprite::parse(&palette, &[""]),
            Err(SpriteParseError::Empty)
        );
        assert_eq!(
            PixelSprite::parse(&palette, &["R.", "R"]),
            Err(SpriteParseError::RaggedRow {
                row: 1,
                expected_width: 2,
                actual_width: 1,
            })
        );
        assert_eq!(
            PixelSprite::parse(&palette, &["R.", ".X"]),
            Err(SpriteParseError::UnknownChar {
                row: 1,
                col: 1,
                ch: 'X',
            })
        );

        let parsed = PixelSprite::parse(&palette, &["R ", ".C"]).unwrap();
        assert_eq!(parsed.size(), [2, 2]);
        assert_eq!(parsed.get_pixel(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(parsed.get_pixel(1, 0), Some([0, 0, 0, 0]));
        assert_eq!(parsed.get_pixel(0, 1), Some([0, 0, 0, 0]));
        assert_eq!(parsed.get_pixel(1, 1), Some([0, 255, 255, 255]));

        let mirrored = PixelSprite::parse_mirrored_x(&palette, &[".R", "RC"]).unwrap();
        assert_eq!(mirrored.size(), [4, 2]);
        // Row 0: . R R .
        assert_eq!(mirrored.get_pixel(0, 0), Some([0, 0, 0, 0]));
        assert_eq!(mirrored.get_pixel(1, 0), Some([255, 0, 0, 255]));
        assert_eq!(mirrored.get_pixel(2, 0), Some([255, 0, 0, 255]));
        assert_eq!(mirrored.get_pixel(3, 0), Some([0, 0, 0, 0]));
        // Row 1: R C C R
        assert_eq!(mirrored.get_pixel(0, 1), Some([255, 0, 0, 255]));
        assert_eq!(mirrored.get_pixel(1, 1), Some([0, 255, 255, 255]));
        assert_eq!(mirrored.get_pixel(2, 1), Some([0, 255, 255, 255]));
        assert_eq!(mirrored.get_pixel(3, 1), Some([255, 0, 0, 255]));
    }

    #[test]
    fn sprite_image_outline_scale_pack_cleanup_and_trim() {
        let white = Color::WHITE;
        let black = Color::rgba(0.0, 0.0, 0.0, 1.0);
        let dot = PixelSprite::parse(&[('W', white)], &["W"]).unwrap();

        // Padded outline turns 1x1 into 3x3 cross silhouette.
        let outlined = dot.with_outline(black);
        assert_eq!(outlined.size(), [3, 3]);
        assert_eq!(outlined.get_pixel(1, 1), Some([255, 255, 255, 255]));
        for (x, y) in [(1, 0), (0, 1), (2, 1), (1, 2)] {
            assert_eq!(outlined.get_pixel(x, y), Some([0, 0, 0, 255]));
        }
        for (x, y) in [(0, 0), (2, 0), (0, 2), (2, 2)] {
            assert_eq!(outlined.get_pixel(x, y), Some([0, 0, 0, 0]));
        }

        // Nearest-neighbor scaling.
        assert!(dot.scale_nearest(0).is_none());
        let scaled = outlined.scale_nearest(2).unwrap();
        assert_eq!(scaled.size(), [6, 6]);
        assert_eq!(scaled.get_pixel(2, 2), Some([255, 255, 255, 255]));
        assert_eq!(scaled.get_pixel(3, 3), Some([255, 255, 255, 255]));
        assert_eq!(scaled.get_pixel(0, 0), Some([0, 0, 0, 0]));

        // Strip packing rejects empty or mismatched sizes and packs matching frames.
        assert!(SpriteImage::pack_strip(&[]).is_none());
        assert!(SpriteImage::pack_strip(&[dot.clone(), outlined.clone()]).is_none());
        let green = Color::rgba(0.0, 1.0, 0.0, 1.0);
        let dot2 = PixelSprite::parse(&[('G', green)], &["G"]).unwrap();
        let strip = SpriteImage::pack_strip(&[dot, dot2]).unwrap();
        assert_eq!(strip.size(), [2, 1]);
        assert_eq!(strip.get_pixel(0, 0), Some([255, 255, 255, 255]));
        assert_eq!(strip.get_pixel(1, 0), Some([0, 255, 0, 255]));

        // Corner flood-fill removes connected solid background (within tolerance)
        // without touching interior enclosed background pixels.
        let mut bg_img = SpriteImage::new_transparent(5, 5).unwrap();
        for y in 0..5 {
            for x in 0..5 {
                // Slightly noisy magenta background around a white ring with a magenta center.
                let delta = ((x + y) % 3) as u8;
                bg_img.set_pixel_rgba(x, y, [250 + delta, 10, 250 - delta, 255]);
            }
        }
        for (x, y) in [
            (1, 1),
            (2, 1),
            (3, 1),
            (1, 2),
            (3, 2),
            (1, 3),
            (2, 3),
            (3, 3),
        ] {
            bg_img.set_pixel_rgba(x, y, [255, 255, 255, 255]);
        }
        bg_img.flood_fill_transparent_from_corners(6);
        // Outer corners are now transparent; ring and enclosed center (2, 2) stay opaque.
        assert_eq!(bg_img.get_pixel(0, 0), Some([0, 0, 0, 0]));
        assert_eq!(bg_img.get_pixel(4, 4), Some([0, 0, 0, 0]));
        assert_eq!(bg_img.get_pixel(1, 1), Some([255, 255, 255, 255]));
        assert_eq!(bg_img.get_pixel(2, 2).unwrap()[3], 255);

        let trimmed = bg_img.trim_transparent();
        assert_eq!(trimmed.size(), [3, 3]);
        assert_eq!(trimmed.get_pixel(0, 0), Some([255, 255, 255, 255]));
        assert_eq!(trimmed.get_pixel(2, 2), Some([255, 255, 255, 255]));

        // Fully transparent image trims safely to 1x1 transparent.
        let empty = SpriteImage::new_transparent(8, 6).unwrap();
        let trimmed_empty = empty.trim_transparent();
        assert_eq!(trimmed_empty.size(), [1, 1]);
        assert_eq!(trimmed_empty.get_pixel(0, 0), Some([0, 0, 0, 0]));
    }

    #[test]
    fn sprite_canvas_renders_primitives_and_source_over_alpha() {
        let mut canvas = SpriteCanvas::new(32, 32).unwrap();
        canvas.clear(Color::rgba(0.0, 0.0, 0.0, 1.0));
        canvas.fill_rect(2.0, 2.0, 10.0, 10.0, Color::rgba(1.0, 0.0, 0.0, 1.0));
        // Semi-transparent blue over opaque red -> purple (~128, 0, 128, 255).
        canvas.fill_rect(4.0, 4.0, 6.0, 6.0, Color::rgba(0.0, 0.0, 1.0, 0.5));
        let blended = canvas.as_image().get_pixel(6, 6).unwrap();
        assert!(
            (120..=136).contains(&blended[0]),
            "blended red: {blended:?}"
        );
        assert_eq!(blended[1], 0);
        assert!(
            (120..=136).contains(&blended[2]),
            "blended blue: {blended:?}"
        );
        assert_eq!(blended[3], 255);

        // Rounded rect leaves outer corner untouched and fills center.
        let mut rr = SpriteCanvas::new(24, 24).unwrap();
        rr.fill_rounded_rect(2.0, 2.0, 20.0, 20.0, 6.0, Color::WHITE);
        assert_eq!(rr.as_image().get_pixel(2, 2), Some([0, 0, 0, 0]));
        assert_eq!(rr.as_image().get_pixel(12, 12), Some([255, 255, 255, 255]));

        // Filled circle + stroked ring + line + polygon.
        let mut shapes = SpriteCanvas::new(40, 40).unwrap();
        shapes.fill_circle(10.0, 10.0, 5.0, Color::rgba(0.0, 1.0, 0.0, 1.0));
        assert_eq!(shapes.as_image().get_pixel(10, 10), Some([0, 255, 0, 255]));
        assert_eq!(shapes.as_image().get_pixel(0, 0), Some([0, 0, 0, 0]));

        shapes.stroke_circle(28.0, 10.0, 6.0, 2.0, Color::rgba(1.0, 1.0, 0.0, 1.0));
        assert_eq!(shapes.as_image().get_pixel(28, 10), Some([0, 0, 0, 0]));
        assert!(shapes.as_image().get_pixel(34, 10).unwrap()[0] > 180);

        shapes.stroke_line(4.0, 24.0, 20.0, 24.0, 3.0, Color::rgba(0.0, 1.0, 1.0, 1.0));
        assert_eq!(
            shapes.as_image().get_pixel(12, 24),
            Some([0, 255, 255, 255])
        );

        shapes.fill_polygon(
            &[(24.0, 24.0), (36.0, 24.0), (30.0, 36.0)],
            Color::rgba(1.0, 0.0, 1.0, 1.0),
        );
        assert_eq!(
            shapes.as_image().get_pixel(30, 28),
            Some([255, 0, 255, 255])
        );
        assert_eq!(shapes.as_image().get_pixel(24, 36), Some([0, 0, 0, 0]));
    }
}
