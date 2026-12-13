use super::sprites::append_batch;
use super::{BatchKind, Color, Draw2d, SpriteFrame, Vertex, geometry};
use crate::Transform2d;
use crate::text::TextLayout;

type Corners = [[f32; 2]; 2];

pub(crate) struct TextCommand {
    pub(super) at: usize,
    pub layout: TextLayout,
    pub anchor: [f32; 2],
    pub tint: Color,
    clip: Option<crate::ui::UiRect>,
}

impl Draw2d {
    pub(crate) fn record_layout(
        &mut self,
        layout: &TextLayout,
        anchor: [f32; 2],
        tint: Color,
        clip: Option<crate::ui::UiRect>,
    ) {
        self.text.push(TextCommand {
            at: self.command_count(),
            layout: layout.clone(),
            anchor,
            tint,
            clip,
        });
    }

    pub(crate) fn has_text(&self) -> bool {
        !self.text.is_empty()
    }
}

pub(crate) struct TextDraw<'a> {
    pub command: &'a TextCommand,
    pub extent: [f64; 2],
    pub transform: Transform2d,
    pub primitives: &'a mut Vec<Vertex>,
    pub frame: &'a mut SpriteFrame,
    pub first_batch: usize,
}

impl TextDraw<'_> {
    fn positions(&self, corners: [[f32; 2]; 2]) -> Option<[[f32; 2]; 4]> {
        let [x, y] = self.command.anchor;
        geometry::layer_sprite_corners(
            corners.map(|[left, top]| [left + x, top + y]),
            self.extent,
            self.transform,
        )
    }

    pub fn coverage(&mut self, page: u8, corners: [[f32; 2]; 2], uv: [[f32; 2]; 2]) -> usize {
        let Some((corners, uv)) = self.clip_quad(corners, uv) else {
            return 0;
        };
        let Some(positions) = self.positions(corners) else {
            return 0;
        };
        self.frame.append_quad(
            positions,
            uv,
            self.command.tint,
            BatchKind::Text(page),
            self.first_batch,
        );
        6
    }

    fn clip_quad(&self, corners: [[f32; 2]; 2], uv: [[f32; 2]; 2]) -> Option<(Corners, Corners)> {
        let Some(clip) = self.command.clip else {
            return Some((corners, uv));
        };
        let [x, y, w, h] = clip.bounds();
        let [ax, ay] = self.command.anchor;
        let bounds = [[x - ax, y - ay], [x + w - ax, y + h - ay]];
        let mut clipped = corners;
        let mut tex = uv;
        for axis in 0..2 {
            let low = corners[0][axis];
            let span = corners[1][axis] - low;
            clipped[0][axis] = low.max(bounds[0][axis]);
            clipped[1][axis] = corners[1][axis].min(bounds[1][axis]);
            if clipped[0][axis] >= clipped[1][axis] {
                return None;
            }
            for edge in 0..2 {
                tex[edge][axis] =
                    uv[0][axis] + (uv[1][axis] - uv[0][axis]) * (clipped[edge][axis] - low) / span;
            }
        }
        Some((clipped, tex))
    }

    pub fn fallback(&mut self, edges: [[f32; 4]; 4]) -> usize {
        let start = self.primitives.len();
        let color = self.command.tint.components();
        for [l, t, r, b] in edges {
            if l < r
                && t < b
                && let Some((corners, _)) = self.clip_quad([[l, t], [r, b]], [[0.; 2]; 2])
                && let Some(positions) = self.positions(corners)
            {
                self.primitives.extend([0, 1, 2, 2, 1, 3].map(|i| Vertex {
                    position: positions[i],
                    color,
                }));
            }
        }
        let end = self.primitives.len();
        append_batch(
            &mut self.frame.batches,
            self.first_batch,
            BatchKind::TextFallback,
            start..end,
        );
        end - start
    }
}

pub(crate) type PrepareText<'a> = dyn FnMut(TextDraw<'_>) -> Result<(), String> + 'a;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::LayerProjection;
    use crate::presentation::PresentationFrame;

    #[test]
    fn interleaved_text_pages_fallback_sprites_and_layers_keep_order() {
        let (mut fonts, face) = crate::text::tests::catalog();
        let label = fonts.layout(face, "A", crate::text::tests::STYLE).unwrap();
        let mut frame = PresentationFrame::new(Default::default());
        let sprite = crate::TextureHandle::test(9, 0, [1, 1]);
        frame.begin_frame(Some(9));
        let mut world = frame.world();
        world.fill_rectangle(0.0, 0.0, 10.0, 10.0, Color::WHITE);
        world
            .draw_layout(&label, [10.0, 20.0], Color::WHITE)
            .unwrap();
        assert!(world.draw_sprite(sprite, [10.0, 20.0, 12.0, 14.0], Color::WHITE));
        let mut overlay = frame.overlay();
        overlay
            .draw_layout(&label, [20.0, 30.0], Color::WHITE)
            .unwrap();
        drop(label);
        let mut emit = |mut draw: TextDraw<'_>| {
            assert_eq!(draw.command.layout.text(), "A");
            let rect = [[0.0, 0.0], [10.0, 10.0]];
            let uv = [[0.0, 0.0], [0.5, 0.5]];
            draw.coverage(0, rect, uv);
            draw.coverage(0, rect, uv);
            draw.coverage(1, rect, uv);
            draw.fallback([[0.0, 0.0, 2.0, 2.0]; 4]);
            draw.coverage(1, rect, uv);
            Ok(())
        };
        let projection = LayerProjection::Configured {
            extent: [100.0, 100.0],
            camera: None,
        };
        let mut output = SpriteFrame::default();
        let mut vertices = Vec::new();
        frame
            .world
            .append_layer(projection, &mut vertices, &mut output, Some(&mut emit))
            .unwrap();
        frame
            .overlay
            .append_layer(projection, &mut vertices, &mut output, Some(&mut emit))
            .unwrap();
        let kinds: Vec<_> = output.batches.iter().map(|batch| batch.kind).collect();
        let a = BatchKind::Text(0);
        let b = BatchKind::Text(1);
        let fallback = BatchKind::TextFallback;
        assert_eq!(
            kinds,
            [
                BatchKind::Primitive,
                a,
                b,
                fallback,
                b,
                BatchKind::Sprite(0),
                a,
                b,
                fallback,
                b
            ]
        );
        assert_eq!(output.batches[1].vertices, 0..12);
        assert_eq!(output.vertices[0].position, [-0.8, 0.6]);
        assert_eq!(output.vertices[0].uv, [0.0, 0.0]);
        assert_eq!(output.vertices[5].uv, [0.5, 0.5]);
        assert_eq!(output.vertices[36].position, [-0.6, 0.4]);
    }
}
