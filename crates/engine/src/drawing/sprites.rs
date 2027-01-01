use std::ops::Range;

use super::{Color, Draw2d, Vertex, geometry};
use crate::{Camera2d, TextureHandle, Transform2d};

/// Normalized UV sub-region (`0.0..=1.0`) inside a sprite texture, with
/// optional horizontal and vertical mirroring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteRegion {
    u_min: f32,
    v_min: f32,
    u_max: f32,
    v_max: f32,
    flip_x: bool,
    flip_y: bool,
}

impl SpriteRegion {
    /// The full unflipped texture (`[0.0..1.0, 0.0..1.0]`).
    pub const FULL: Self = Self {
        u_min: 0.0,
        v_min: 0.0,
        u_max: 1.0,
        v_max: 1.0,
        flip_x: false,
        flip_y: false,
    };

    /// Creates a validated normalized UV region where `0.0 <= u_min < u_max <= 1.0`
    /// and `0.0 <= v_min < v_max <= 1.0`.
    pub fn from_uv(u_min: f32, v_min: f32, u_max: f32, v_max: f32) -> Option<Self> {
        let valid = [u_min, v_min, u_max, v_max].into_iter().all(f32::is_finite)
            && (0.0..=1.0).contains(&u_min)
            && (0.0..=1.0).contains(&u_max)
            && (0.0..=1.0).contains(&v_min)
            && (0.0..=1.0).contains(&v_max)
            && u_min < u_max
            && v_min < v_max;
        valid.then_some(Self {
            u_min,
            v_min,
            u_max,
            v_max,
            flip_x: false,
            flip_y: false,
        })
    }

    /// Creates a validated UV region from top-left pixel coordinates inside a
    /// `tex_width x tex_height` image.
    pub fn from_pixels(
        tex_width: u32,
        tex_height: u32,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let right = x.checked_add(width)?;
        let bottom = y.checked_add(height)?;
        if tex_width == 0
            || tex_height == 0
            || width == 0
            || height == 0
            || right > tex_width
            || bottom > tex_height
        {
            return None;
        }
        Self::from_uv(
            (f64::from(x) / f64::from(tex_width)) as f32,
            (f64::from(y) / f64::from(tex_height)) as f32,
            (f64::from(right) / f64::from(tex_width)) as f32,
            (f64::from(bottom) / f64::from(tex_height)) as f32,
        )
    }

    /// Returns a copy of this region with explicit horizontal and vertical flip flags.
    pub const fn flipped(mut self, flip_x: bool, flip_y: bool) -> Self {
        self.flip_x = flip_x;
        self.flip_y = flip_y;
        self
    }

    /// Returns a copy of this region with its horizontal flip flag set.
    pub const fn with_flip_x(mut self, flip_x: bool) -> Self {
        self.flip_x = flip_x;
        self
    }

    /// Returns a copy of this region with its vertical flip flag set.
    pub const fn with_flip_y(mut self, flip_y: bool) -> Self {
        self.flip_y = flip_y;
        self
    }

    pub const fn u_min(&self) -> f32 {
        self.u_min
    }

    pub const fn v_min(&self) -> f32 {
        self.v_min
    }

    pub const fn u_max(&self) -> f32 {
        self.u_max
    }

    pub const fn v_max(&self) -> f32 {
        self.v_max
    }

    pub const fn flip_x(&self) -> bool {
        self.flip_x
    }

    pub const fn flip_y(&self) -> bool {
        self.flip_y
    }

    pub(crate) fn uv_bounds(self) -> [[f32; 2]; 2] {
        let (left, right) = if self.flip_x {
            (self.u_max, self.u_min)
        } else {
            (self.u_min, self.u_max)
        };
        let (top, bottom) = if self.flip_y {
            (self.v_max, self.v_min)
        } else {
            (self.v_min, self.v_max)
        };
        [[left, top], [right, bottom]]
    }
}

/// Source selector for [`Draw2d::draw_sprite_region`] and
/// [`crate::presentation::DrawLayer2d::draw_sprite_region`].
///
/// Accepts either top-left pixel coordinates `[x, y, width, height]` or a
/// normalized [`SpriteRegion`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpriteSource {
    Pixels([u32; 4]),
    Region(SpriteRegion),
}

impl From<[u32; 4]> for SpriteSource {
    fn from(pixels: [u32; 4]) -> Self {
        Self::Pixels(pixels)
    }
}

impl From<SpriteRegion> for SpriteSource {
    fn from(region: SpriteRegion) -> Self {
        Self::Region(region)
    }
}

/// Regular grid slicer over a single [`TextureHandle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteSheet {
    texture: TextureHandle,
    columns: u32,
    rows: u32,
    margin: [u32; 2],
    spacing: [u32; 2],
    cell_size: Option<[u32; 2]>,
}

impl SpriteSheet {
    /// Slices `texture` into a uniform `columns x rows` grid of equal UV cells.
    ///
    /// Returns `None` if `columns == 0`, `rows == 0`, or the frame count overflows.
    pub fn grid(texture: TextureHandle, columns: u32, rows: u32) -> Option<Self> {
        if columns == 0 || rows == 0 {
            return None;
        }
        usize::try_from(columns)
            .ok()?
            .checked_mul(usize::try_from(rows).ok()?)?;
        // Verify at least the first cell produces a valid non-collapsed UV range.
        SpriteRegion::from_uv(
            0.0,
            0.0,
            (1.0 / f64::from(columns)) as f32,
            (1.0 / f64::from(rows)) as f32,
        )?;
        Some(Self {
            texture,
            columns,
            rows,
            margin: [0, 0],
            spacing: [0, 0],
            cell_size: None,
        })
    }

    /// Slices `texture` using explicit pixel `cell_size`, `columns x rows`,
    /// outer `margin`, and inter-cell `spacing`. Returns `None` if any cell
    /// would exceed the texture dimensions or overflow.
    pub fn grid_with_padding(
        texture: TextureHandle,
        cell_size: [u32; 2],
        columns: u32,
        rows: u32,
        margin: [u32; 2],
        spacing: [u32; 2],
    ) -> Option<Self> {
        if columns == 0 || rows == 0 || cell_size[0] == 0 || cell_size[1] == 0 {
            return None;
        }
        usize::try_from(columns)
            .ok()?
            .checked_mul(usize::try_from(rows).ok()?)?;
        let [tex_w, tex_h] = texture.size();
        let total_w = margin[0]
            .checked_add(columns.checked_mul(cell_size[0])?)?
            .checked_add((columns - 1).checked_mul(spacing[0])?)?;
        let total_h = margin[1]
            .checked_add(rows.checked_mul(cell_size[1])?)?
            .checked_add((rows - 1).checked_mul(spacing[1])?)?;
        if total_w > tex_w || total_h > tex_h {
            return None;
        }
        Some(Self {
            texture,
            columns,
            rows,
            margin,
            spacing,
            cell_size: Some(cell_size),
        })
    }

    pub const fn texture(&self) -> TextureHandle {
        self.texture
    }

    pub const fn columns(&self) -> u32 {
        self.columns
    }

    pub const fn rows(&self) -> u32 {
        self.rows
    }

    pub fn frame_count(&self) -> usize {
        (self.columns as usize) * (self.rows as usize)
    }

    /// Returns the UV region at grid coordinate `(col, row)` (0-based, top-left origin).
    pub fn region(&self, col: u32, row: u32) -> Option<SpriteRegion> {
        if col >= self.columns || row >= self.rows {
            return None;
        }
        if let Some([cell_w, cell_h]) = self.cell_size {
            let [tex_w, tex_h] = self.texture.size();
            let x = self.margin[0]
                .checked_add(col.checked_mul(cell_w.checked_add(self.spacing[0])?)?)?;
            let y = self.margin[1]
                .checked_add(row.checked_mul(cell_h.checked_add(self.spacing[1])?)?)?;
            return SpriteRegion::from_pixels(tex_w, tex_h, x, y, cell_w, cell_h);
        }
        let cols = f64::from(self.columns);
        let rows = f64::from(self.rows);
        SpriteRegion::from_uv(
            (f64::from(col) / cols) as f32,
            (f64::from(row) / rows) as f32,
            (f64::from(col + 1) / cols) as f32,
            (f64::from(row + 1) / rows) as f32,
        )
    }

    /// Returns the UV region for row-major frame `index` (`0..self.frame_count()`).
    pub fn frame(&self, index: usize) -> Option<SpriteRegion> {
        if index >= self.frame_count() {
            return None;
        }
        let cols = self.columns as usize;
        let col = (index % cols) as u32;
        let row = (index / cols) as u32;
        self.region(col, row)
    }
}

/// Deterministic frame-sequence animation player for [`SpriteSheet`] animations.
#[derive(Clone, Debug, PartialEq)]
pub struct Flipbook {
    frames: Vec<usize>,
    fps: f64,
    looping: bool,
    cursor: usize,
    accumulator: f64,
    finished: bool,
}

impl Flipbook {
    /// Creates a flipbook over `frames` playing at `fps` frames per second.
    ///
    /// Returns `None` if `frames` is empty or `fps` is non-finite or `<= 0.0`.
    pub fn new(frames: impl Into<Vec<usize>>, fps: f64, looping: bool) -> Option<Self> {
        let frames = frames.into();
        if frames.is_empty() || !fps.is_finite() || fps <= 0.0 {
            return None;
        }
        Some(Self {
            frames,
            fps,
            looping,
            cursor: 0,
            accumulator: 0.0,
            finished: false,
        })
    }

    /// Creates a flipbook over the contiguous frame range `range`.
    pub fn from_range(range: Range<usize>, fps: f64, looping: bool) -> Option<Self> {
        let frames: Vec<usize> = range.collect();
        Self::new(frames, fps, looping)
    }

    /// Advances the animation deterministically by `dt_seconds`.
    ///
    /// Non-finite or non-positive deltas are ignored. Looping flipbooks wrap
    /// seamlessly; non-looping flipbooks clamp to the final frame and mark
    /// [`Self::is_finished`] once the final frame's full duration elapses.
    pub fn advance(&mut self, dt_seconds: f64) {
        if self.finished || !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return;
        }
        self.accumulator += dt_seconds;
        let scaled = self.accumulator * self.fps;
        if !scaled.is_finite() {
            if self.looping {
                self.accumulator = 0.0;
            } else {
                self.cursor = self.frames.len() - 1;
                self.accumulator = 0.0;
                self.finished = true;
            }
            return;
        }
        // Small tolerance prevents 6 * (1.0/60.0) = 0.09999999999999999 from
        // lagging a frame behind an exact integer frame boundary.
        let steps = (scaled + 1e-12).floor() as u64;
        if steps == 0 {
            return;
        }
        self.accumulator = (self.accumulator - (steps as f64) / self.fps).max(0.0);
        let len = self.frames.len() as u64;
        if self.looping {
            self.cursor = ((self.cursor as u64).saturating_add(steps) % len) as usize;
        } else {
            let next = (self.cursor as u64).saturating_add(steps);
            if next >= len {
                self.cursor = self.frames.len() - 1;
                self.accumulator = 0.0;
                self.finished = true;
            } else {
                self.cursor = next as usize;
            }
        }
    }

    /// Returns the currently active sheet frame index.
    pub fn current_frame(&self) -> usize {
        self.frames[self.cursor]
    }

    /// Looks up the active frame's [`SpriteRegion`] in `sheet`.
    pub fn current_region(&self, sheet: &SpriteSheet) -> Option<SpriteRegion> {
        sheet.frame(self.current_frame())
    }

    /// Returns `true` when a non-looping animation has completed all frames.
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    pub const fn is_looping(&self) -> bool {
        self.looping
    }

    pub const fn fps(&self) -> f64 {
        self.fps
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Rewinds the animation to its first frame and clears finished state.
    pub fn reset(&mut self) {
        self.cursor = 0;
        self.accumulator = 0.0;
        self.finished = false;
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LayerProjection {
    Legacy((f32, f32)),
    Configured {
        extent: [f64; 2],
        camera: Option<Camera2d>,
    },
}

impl LayerProjection {
    fn transform(self, space: super::DrawSpace) -> Option<Transform2d> {
        match self {
            Self::Legacy(viewport) => match space.camera {
                Some(camera) => camera.local_to_screen(space.transform, viewport),
                None => Some(space.transform),
            },
            Self::Configured { extent, camera } => match camera {
                Some(camera) => camera.local_to_view(space.transform, extent.map(|v| v * 0.5)),
                None => Some(space.transform),
            },
        }
    }
}

impl Draw2d {
    /// Draws the full texture. Destination is [x, y, width, height] in the
    /// active drawing space. Use Color::WHITE for the original image colors.
    /// Returns false for an invalid destination or a foreign texture handle.
    pub fn draw_sprite(
        &mut self,
        texture: TextureHandle,
        destination: [f32; 4],
        tint: Color,
    ) -> bool {
        self.draw_sprite_region(texture, SpriteRegion::FULL, destination, tint)
    }

    /// Draws the full texture rotated clockwise by `rotation` radians around
    /// the center of `destination` (`[x, y, width, height]`).
    pub fn draw_sprite_rotated(
        &mut self,
        texture: TextureHandle,
        destination: [f32; 4],
        rotation: f32,
        tint: Color,
    ) -> bool {
        self.draw_sprite_region_rotated(texture, SpriteRegion::FULL, destination, rotation, tint)
    }

    /// Draws a sub-region of `texture` into `[x, y, width, height]`.
    ///
    /// `source` accepts either a pixel rectangle `[x, y, width, height]` or a
    /// normalized [`SpriteRegion`] (including flipped regions). Rejects empty
    /// or out-of-bounds pixel regions, invalid destinations, and foreign
    /// handles. Negative destination dimensions are invalid.
    pub fn draw_sprite_region(
        &mut self,
        texture: TextureHandle,
        source: impl Into<SpriteSource>,
        destination: [f32; 4],
        tint: Color,
    ) -> bool {
        self.draw_sprite_region_rotated(texture, source, destination, 0.0, tint)
    }

    /// Draws a sub-region of `texture` rotated clockwise by `rotation` radians
    /// around the center of `destination` (`[x, y, width, height]`).
    pub fn draw_sprite_region_rotated(
        &mut self,
        texture: TextureHandle,
        source: impl Into<SpriteSource>,
        [x, y, width, height]: [f32; 4],
        rotation: f32,
        tint: Color,
    ) -> bool {
        let right = x + width;
        let bottom = y + height;
        if self.texture_owner != Some(texture.owner)
            || !rotation.is_finite()
            || !(x < right && y < bottom)
            || ![x, y, right, bottom].into_iter().all(f32::is_finite)
        {
            return false;
        }
        let uv = match source.into() {
            SpriteSource::Pixels(rect) => {
                let Some(uv) = texture.uv_bounds(rect) else {
                    return false;
                };
                uv
            }
            SpriteSource::Region(region) => region.uv_bounds(),
        };
        self.sprites.push(SpriteCommand {
            at: self.command_count(),
            texture: texture.index,
            corners: [[x, y], [right, bottom]],
            rotation,
            uv,
            tint,
        });
        true
    }

    pub(crate) fn generate_mixed(
        &mut self,
        viewport: (f32, f32),
        primitives: &mut Vec<Vertex>,
        frame: &mut SpriteFrame,
    ) {
        primitives.clear();
        frame.vertices.clear();
        frame.batches.clear();
        if crate::transform::viewport_center(viewport).is_none() {
            return;
        }
        self.append_layer(
            LayerProjection::Legacy(viewport),
            primitives,
            frame,
            #[cfg(feature = "text")]
            None,
        )
        .expect("legacy drawing has no text commands");
    }

    // Start a new batch scope so compatible textures cannot merge across
    // the boundary where the renderer changes viewport and scissor.
    pub(crate) fn append_layer(
        &mut self,
        projection: LayerProjection,
        primitives: &mut Vec<Vertex>,
        frame: &mut SpriteFrame,
        #[cfg(feature = "text")] mut prepare_text: Option<&mut super::PrepareText<'_>>,
    ) -> Result<(), String> {
        let first_batch = frame.batches.len();
        let total = self.command_count();
        let mut sprites = self.sprites.iter().peekable();
        #[cfg(feature = "text")]
        let mut text = self.text.iter().peekable();
        let mut spaces = self.spaces.iter().peekable();
        let mut transform = projection.transform(super::DrawSpace::default());
        let mut command = 0;
        let mut primitive = 0;
        while command < total {
            if let Some(span) = spaces.next_if(|span| span.start == command) {
                transform = projection.transform(span.space);
            }
            #[cfg(feature = "text")]
            if let Some(label) = text.next_if(|label| label.at == command) {
                if let (
                    Some(prepare),
                    Some(transform),
                    LayerProjection::Configured { extent, .. },
                ) = (prepare_text.as_deref_mut(), transform, projection)
                {
                    prepare(super::TextDraw {
                        command: label,
                        extent,
                        transform,
                        primitives,
                        frame,
                        first_batch,
                    })?;
                }
                command += 1;
                continue;
            }
            if let Some(sprite) = sprites.next_if(|sprite| sprite.at == command) {
                if let Some(transform) = transform {
                    frame.append_sprite(sprite, projection, transform, first_batch);
                }
                command += 1;
            } else {
                let end = sprites
                    .peek()
                    .map_or(total, |sprite| sprite.at)
                    .min(spaces.peek().map_or(total, |span| span.start));
                #[cfg(feature = "text")]
                let end = end.min(text.peek().map_or(total, |label| label.at));
                let next = primitive + (end - command);
                if let Some(transform) = transform {
                    let start = primitives.len();
                    let commands = &self.commands[primitive..next];
                    match projection {
                        LayerProjection::Legacy(viewport) => geometry::append_transformed(
                            commands,
                            viewport,
                            transform,
                            primitives,
                            &mut self.circle_directions,
                        ),
                        LayerProjection::Configured { extent, .. } => geometry::append_layer(
                            commands,
                            extent,
                            transform,
                            primitives,
                            &mut self.circle_directions,
                        ),
                    }
                    append_batch(
                        &mut frame.batches,
                        first_batch,
                        BatchKind::Primitive,
                        start..primitives.len(),
                    );
                }
                primitive = next;
                command = end;
            }
        }
        Ok(())
    }
}

pub(super) struct SpriteCommand {
    at: usize,
    texture: u32,
    corners: [[f32; 2]; 2],
    rotation: f32,
    uv: [[f32; 2]; 2],
    tint: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BatchKind {
    Primitive,
    Sprite(u32),
    #[cfg(feature = "text")]
    Text(u8),
    #[cfg(feature = "text")]
    TextFallback,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    pub kind: BatchKind,
    pub vertices: Range<usize>,
}

#[derive(Default)]
pub(crate) struct SpriteFrame {
    pub vertices: Vec<SpriteVertex>,
    pub batches: Vec<Batch>,
}

pub(crate) struct SpriteVertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl SpriteFrame {
    fn append_sprite(
        &mut self,
        sprite: &SpriteCommand,
        projection: LayerProjection,
        transform: Transform2d,
        first_batch: usize,
    ) {
        let (corners, effective_transform) = if sprite.rotation == 0.0 {
            (sprite.corners, transform)
        } else {
            let [[left, top], [right, bottom]] = sprite.corners;
            let cx = (f64::from(left) + f64::from(right)) * 0.5;
            let cy = (f64::from(top) + f64::from(bottom)) * 0.5;
            let half_w = (right - left) * 0.5;
            let half_h = (bottom - top) * 0.5;
            let Some(local) = Transform2d::new([cx, cy], f64::from(sprite.rotation), 1.0) else {
                return;
            };
            let Some(combined) = transform.compose(local) else {
                return;
            };
            ([[-half_w, -half_h], [half_w, half_h]], combined)
        };
        let positions = match projection {
            LayerProjection::Legacy(viewport) => {
                geometry::sprite_corners(corners, viewport, effective_transform)
            }
            LayerProjection::Configured { extent, .. } => {
                geometry::layer_sprite_corners(corners, extent, effective_transform)
            }
        };
        let Some(positions) = positions else {
            return;
        };
        self.append_quad(
            positions,
            sprite.uv,
            sprite.tint,
            BatchKind::Sprite(sprite.texture),
            first_batch,
        );
    }

    pub(super) fn append_quad(
        &mut self,
        positions: [[f32; 2]; 4],
        uv: [[f32; 2]; 2],
        tint: Color,
        kind: BatchKind,
        first_batch: usize,
    ) {
        let [[left, top], [right, bottom]] = uv;
        let uvs = [[left, top], [left, bottom], [right, top], [right, bottom]];
        let start = self.vertices.len();
        self.vertices
            .extend([0, 1, 2, 2, 1, 3].map(|i| SpriteVertex {
                position: positions[i],
                uv: uvs[i],
                color: tint.components(),
            }));
        append_batch(
            &mut self.batches,
            first_batch,
            kind,
            start..self.vertices.len(),
        );
    }
}

pub(super) fn append_batch(
    batches: &mut Vec<Batch>,
    first_batch: usize,
    kind: BatchKind,
    vertices: Range<usize>,
) {
    if vertices.is_empty() {
        return;
    }
    if let Some(previous) = batches[first_batch..].last_mut()
        && previous.kind == kind
    {
        previous.vertices.end = vertices.end;
    } else {
        batches.push(Batch { kind, vertices });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera2d;

    #[test]
    fn sprites_validate_owner_and_bounds_and_build_ordered_batches() {
        let mut drawing = Draw2d::default();
        let first = TextureHandle::test(1, 0, [3, 5]);
        let second = TextureHandle::test(1, 1, [1, 2]);
        let foreign = TextureHandle::test(2, 0, [3, 5]);
        let destination = [0.0, 0.0, 10.0, 10.0];
        assert!(!drawing.draw_sprite(first, destination, Color::WHITE));
        drawing.texture_owner = Some(1);
        assert!(!drawing.draw_sprite(foreign, destination, Color::WHITE));
        assert!(!drawing.draw_sprite(first, [f32::NAN, 0.0, 1.0, 1.0], Color::WHITE));
        assert!(!drawing.draw_sprite(first, [0.0, 0.0, -1.0, 1.0], Color::WHITE));
        assert!(!drawing.draw_sprite_region(first, [1, 0, 3, 5], destination, Color::WHITE));
        drawing.fill_rectangle(0.0, 0.0, 10.0, 10.0, Color::WHITE);
        assert!(drawing.draw_sprite(first, destination, Color::WHITE));
        drawing.set_transform(Transform2d::new([10.0, 0.0], 0.0, 1.0).unwrap());
        assert!(drawing.draw_sprite_region(first, [0, 1, 2, 2], destination, Color::WHITE));
        assert!(drawing.draw_sprite(second, destination, Color::WHITE));
        drawing.fill_circle(15.0, 15.0, 5.0, Color::WHITE);
        assert!(drawing.draw_sprite(first, destination, Color::WHITE));
        let mut vertices = Vec::new();
        let mut frame = SpriteFrame::default();
        drawing.generate_mixed((100.0, 100.0), &mut vertices, &mut frame);
        assert_eq!(
            frame
                .batches
                .iter()
                .map(|batch| batch.kind)
                .collect::<Vec<_>>(),
            [
                BatchKind::Primitive,
                BatchKind::Sprite(0),
                BatchKind::Sprite(1),
                BatchKind::Primitive,
                BatchKind::Sprite(0)
            ]
        );
        assert_eq!(frame.batches[1].vertices, 0..12);
        assert_eq!(frame.batches[2].vertices, 12..18);
        assert_eq!(frame.batches[4].vertices, 18..24);
        assert_eq!(frame.vertices[6].uv, [0.0, 0.2]);
        assert_eq!(frame.vertices[11].uv, [2.0 / 3.0, 0.6]);
        drawing.begin_frame((100.0, 100.0));
        assert!(drawing.draw_sprite(first, destination, Color::WHITE));
        drawing.generate_mixed((100.0, 100.0), &mut vertices, &mut frame);
        assert_eq!(frame.vertices.len(), 6);
        assert_eq!(frame.vertices[0].position, [-1.0, 1.0]);
        assert!(vertices.is_empty());
    }

    #[test]
    fn retained_sprite_corners_follow_camera_resize_and_preserve_uv_order_and_tint() {
        let mut drawing = Draw2d::default();
        let handle = TextureHandle::test(9, 0, [7, 3]);
        let tint = Color::rgba(0.1, 0.2, 0.3, 0.4);
        drawing.texture_owner = Some(9);
        let camera = Camera2d::new([20.0, 30.0], -0.14, 2.0).unwrap();
        let object = Transform2d::new([20.0, 30.0], 0.62, 1.7).unwrap();
        drawing.set_camera(camera);
        drawing.set_transform(object);
        assert!(drawing.draw_sprite(handle, [0.0, 0.0, 4.0, 5.0], tint));
        drawing.clear_camera();
        drawing.reset_transform();
        assert!(drawing.draw_sprite(handle, [10.0, 10.0, 10.0, 10.0], Color::WHITE));
        drawing.set_transform(Transform2d::new([f64::MAX, 0.0], 0.0, 1.0).unwrap());
        assert!(drawing.draw_sprite(handle, [10.0, 10.0, 10.0, 10.0], Color::WHITE));
        let mut frame = SpriteFrame::default();
        let expected_uvs = [
            [0.0, 0.0],
            [0.0, 1.0],
            [1.0, 0.0],
            [1.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0],
        ];
        let local = [
            [0.0, 0.0],
            [0.0, 5.0],
            [4.0, 0.0],
            [4.0, 0.0],
            [0.0, 5.0],
            [4.0, 5.0],
        ];
        for viewport in [(100.0, 100.0), (200.0, 150.0)] {
            drawing.generate_mixed(viewport, &mut Vec::new(), &mut frame);
            assert_eq!(frame.vertices.len(), 12);
            assert_eq!(frame.batches.len(), 1);
            for (i, vertex) in frame.vertices[..6].iter().enumerate() {
                let world = object.transform_point(local[i]).unwrap();
                let [x, y] = camera.world_to_screen(world, viewport).unwrap();
                let expected = [
                    2.0 * x / f64::from(viewport.0) - 1.0,
                    1.0 - 2.0 * y / f64::from(viewport.1),
                ];
                for (actual, expected) in vertex.position.into_iter().zip(expected) {
                    assert!((f64::from(actual) - expected).abs() < 1e-6);
                }
                assert_eq!(vertex.uv, expected_uvs[i]);
                assert_eq!(vertex.color, tint.components());
            }
            assert_eq!(
                frame.vertices[6].position,
                geometry::logical_to_ndc([10.0; 2], viewport)
            );
        }
    }

    #[test]
    fn sprite_region_validation_pixel_conversion_and_flipping() {
        assert_eq!(SpriteRegion::FULL.uv_bounds(), [[0.0, 0.0], [1.0, 1.0]]);
        assert!(SpriteRegion::from_uv(-0.1, 0.0, 1.0, 1.0).is_none());
        assert!(SpriteRegion::from_uv(0.0, 0.0, 1.1, 1.0).is_none());
        assert!(SpriteRegion::from_uv(0.5, 0.0, 0.5, 1.0).is_none());
        assert!(SpriteRegion::from_uv(0.7, 0.0, 0.3, 1.0).is_none());
        assert!(SpriteRegion::from_uv(f32::NAN, 0.0, 1.0, 1.0).is_none());

        assert!(SpriteRegion::from_pixels(0, 16, 0, 0, 4, 4).is_none());
        assert!(SpriteRegion::from_pixels(16, 16, 0, 0, 0, 4).is_none());
        assert!(SpriteRegion::from_pixels(16, 16, 12, 0, 8, 4).is_none());

        let r = SpriteRegion::from_pixels(16, 8, 4, 2, 8, 4).unwrap();
        assert_eq!(
            (
                r.u_min(),
                r.v_min(),
                r.u_max(),
                r.v_max(),
                r.flip_x(),
                r.flip_y()
            ),
            (0.25, 0.25, 0.75, 0.75, false, false)
        );
        assert_eq!(r.uv_bounds(), [[0.25, 0.25], [0.75, 0.75]]);

        let fx = r.flipped(true, false);
        assert!(fx.flip_x() && !fx.flip_y());
        assert_eq!(fx.uv_bounds(), [[0.75, 0.25], [0.25, 0.75]]);

        let fxy = r.with_flip_x(true).with_flip_y(true);
        assert!(fxy.flip_x() && fxy.flip_y());
        assert_eq!(fxy.uv_bounds(), [[0.75, 0.75], [0.25, 0.25]]);
    }

    #[test]
    fn sprite_sheet_grid_and_padded_slicing() {
        let tex = TextureHandle::test(1, 0, [64, 32]);
        assert!(SpriteSheet::grid(tex, 0, 2).is_none());
        assert!(SpriteSheet::grid(tex, 2, 0).is_none());

        let sheet = SpriteSheet::grid(tex, 4, 2).unwrap();
        assert_eq!(sheet.texture(), tex);
        assert_eq!(
            (sheet.columns(), sheet.rows(), sheet.frame_count()),
            (4, 2, 8)
        );
        assert_eq!(
            sheet.region(0, 0).unwrap().uv_bounds(),
            [[0.0, 0.0], [0.25, 0.5]]
        );
        assert_eq!(
            sheet.region(3, 1).unwrap().uv_bounds(),
            [[0.75, 0.5], [1.0, 1.0]]
        );
        assert_eq!(sheet.frame(5), sheet.region(1, 1));
        assert!(sheet.region(4, 0).is_none());
        assert!(sheet.region(0, 2).is_none());
        assert!(sheet.frame(8).is_none());

        // Padded grid: 2x1 cells of 14x14 with 2px margin and 4px spacing -> total width 2+28+4=34 <= 64.
        let padded = SpriteSheet::grid_with_padding(tex, [14, 14], 2, 1, [2, 2], [4, 0]).unwrap();
        assert_eq!(
            padded.region(1, 0),
            SpriteRegion::from_pixels(64, 32, 20, 2, 14, 14)
        );
        assert!(SpriteSheet::grid_with_padding(tex, [32, 32], 2, 1, [1, 0], [0, 0]).is_none());
    }

    #[test]
    fn flipbook_deterministic_looping_clamping_and_reset() {
        let tex = TextureHandle::test(1, 0, [32, 32]);
        let sheet = SpriteSheet::grid(tex, 4, 2).unwrap();

        assert!(Flipbook::new(Vec::new(), 10.0, true).is_none());
        assert!(Flipbook::from_range(0..0, 10.0, true).is_none());
        assert!(Flipbook::from_range(0..4, 0.0, true).is_none());
        assert!(Flipbook::from_range(0..4, -5.0, true).is_none());
        assert!(Flipbook::from_range(0..4, f64::NAN, true).is_none());

        // Looping: 4 frames at 10 fps (0.1s per frame), stepped at 60 Hz (1/60 s).
        let mut looping = Flipbook::new([2, 3, 4, 5], 10.0, true).unwrap();
        assert_eq!(looping.current_frame(), 2);
        assert_eq!(looping.current_region(&sheet), sheet.frame(2));
        for _ in 0..6 {
            looping.advance(1.0 / 60.0);
        }
        assert_eq!(looping.current_frame(), 3);
        for _ in 0..18 {
            looping.advance(1.0 / 60.0);
        }
        // 24 ticks at 60 Hz = 0.4s = 4 full frames -> wrapped back to index 0 (frame 2).
        assert_eq!(looping.current_frame(), 2);
        assert!(!looping.is_finished());

        // Non-looping: clamps to last frame and sets is_finished after full duration.
        let mut oneshot = Flipbook::from_range(1..4, 10.0, false).unwrap();
        assert_eq!(oneshot.current_frame(), 1);
        oneshot.advance(-1.0);
        oneshot.advance(f64::NAN);
        assert_eq!(oneshot.current_frame(), 1);
        oneshot.advance(0.1);
        assert_eq!(oneshot.current_frame(), 2);
        assert!(!oneshot.is_finished());
        oneshot.advance(0.1);
        assert_eq!(oneshot.current_frame(), 3);
        assert!(!oneshot.is_finished());
        oneshot.advance(0.1);
        assert_eq!(oneshot.current_frame(), 3);
        assert!(oneshot.is_finished());
        oneshot.advance(5.0);
        assert_eq!(oneshot.current_frame(), 3);
        assert!(oneshot.is_finished());

        oneshot.reset();
        assert_eq!(oneshot.current_frame(), 1);
        assert!(!oneshot.is_finished());
    }
}
