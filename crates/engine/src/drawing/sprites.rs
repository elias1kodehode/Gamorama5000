use std::ops::Range;

use super::{Color, Draw2d, Vertex, geometry};
use crate::{TextureHandle, Transform2d};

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
        let [width, height] = texture.size();
        self.draw_sprite_region(texture, [0, 0, width, height], destination, tint)
    }

    /// Draws a source rectangle [x, y, width, height] in top-left image pixels.
    /// Rejects empty or out-of-bounds source regions, invalid destinations
    /// and foreign handles. Negative destination dimensions are invalid.
    pub fn draw_sprite_region(
        &mut self,
        texture: TextureHandle,
        source: [u32; 4],
        [x, y, width, height]: [f32; 4],
        tint: Color,
    ) -> bool {
        let right = x + width;
        let bottom = y + height;
        if self.texture_owner != Some(texture.owner)
            || !(x < right && y < bottom)
            || ![x, y, right, bottom].into_iter().all(f32::is_finite)
        {
            return false;
        }
        let Some(uv) = texture.uv_bounds(source) else {
            return false;
        };
        self.sprites.push(SpriteCommand {
            at: self.command_count(),
            texture: texture.index,
            corners: [[x, y], [right, bottom]],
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
        let total = self.command_count();
        let mut sprites = self.sprites.iter().peekable();
        let mut spaces = self.spaces.iter().peekable();
        let mut transform = Some(Transform2d::IDENTITY);
        let mut command = 0;
        let mut primitive = 0;
        while command < total {
            if let Some(span) = spaces.next_if(|span| span.start == command) {
                transform = match span.space.camera {
                    Some(camera) => camera.local_to_screen(span.space.transform, viewport),
                    None => Some(span.space.transform),
                };
            }
            if let Some(sprite) = sprites.next_if(|sprite| sprite.at == command) {
                if let Some(transform) = transform {
                    frame.append_sprite(sprite, viewport, transform);
                }
                command += 1;
            } else {
                let end = sprites
                    .peek()
                    .map_or(total, |sprite| sprite.at)
                    .min(spaces.peek().map_or(total, |span| span.start));
                let next = primitive + (end - command);
                if let Some(transform) = transform {
                    let start = primitives.len();
                    geometry::append_transformed(
                        &self.commands[primitive..next],
                        viewport,
                        transform,
                        primitives,
                        &mut self.circle_directions,
                    );
                    append_batch(
                        &mut frame.batches,
                        BatchKind::Primitive,
                        start..primitives.len(),
                    );
                }
                primitive = next;
                command = end;
            }
        }
    }
}

pub(super) struct SpriteCommand {
    at: usize,
    texture: u32,
    corners: [[f32; 2]; 2],
    uv: [[f32; 2]; 2],
    tint: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BatchKind {
    Primitive,
    Sprite(u32),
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
        viewport: (f32, f32),
        transform: Transform2d,
    ) {
        let Some(positions) = geometry::sprite_corners(sprite.corners, viewport, transform) else {
            return;
        };
        let [[left, top], [right, bottom]] = sprite.uv;
        let uvs = [[left, top], [left, bottom], [right, top], [right, bottom]];
        let start = self.vertices.len();
        self.vertices
            .extend([0, 1, 2, 2, 1, 3].map(|i| SpriteVertex {
                position: positions[i],
                uv: uvs[i],
                color: sprite.tint.components(),
            }));
        append_batch(
            &mut self.batches,
            BatchKind::Sprite(sprite.texture),
            start..self.vertices.len(),
        );
    }
}

fn append_batch(batches: &mut Vec<Batch>, kind: BatchKind, vertices: Range<usize>) {
    if vertices.is_empty() {
        return;
    }
    if let Some(previous) = batches.last_mut()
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
}
