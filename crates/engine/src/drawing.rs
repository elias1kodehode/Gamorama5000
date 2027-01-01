mod geometry;
mod sprites;
#[cfg(feature = "text")]
mod text;
#[cfg(feature = "text")]
pub(crate) use text::{PrepareText, TextCommand, TextDraw};

use sprites::SpriteCommand;
pub(crate) use sprites::{Batch, BatchKind, LayerProjection, SpriteFrame};
pub use sprites::{Flipbook, SpriteRegion, SpriteSheet, SpriteSource};

use crate::{Camera2d, Transform2d};

/// An RGBA color with linear-light RGB components and straight alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color([f32; 4]);

fn clamp_channel(component: f32) -> f32 {
    if component.is_nan() {
        0.0
    } else {
        component.clamp(0.0, 1.0)
    }
}

fn srgb_to_linear(channel: f32) -> f32 {
    let c = clamp_channel(channel);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

impl Color {
    const BLACK: Self = Self([0.0, 0.0, 0.0, 1.0]);
    /// Opaque white, also the neutral sprite tint.
    pub const WHITE: Self = Self([1.0; 4]);

    /// Creates a color from linear-light red, green, blue, and straight alpha.
    ///
    /// Each component is clamped to `0.0..=1.0`. NaN components become `0.0`.
    /// For standard sRGB UI/palette colors, prefer [`Color::srgb`] or [`Color::srgb_u8`].
    pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self([r, g, b, a].map(clamp_channel))
    }

    /// Creates a color from sRGB `0.0..=1.0` red, green, blue, and straight
    /// linear alpha, converting RGB to linear light via IEC 61966-2-1.
    pub fn srgb(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self([
            srgb_to_linear(r),
            srgb_to_linear(g),
            srgb_to_linear(b),
            clamp_channel(a),
        ])
    }

    /// Creates a color from 8-bit sRGB `0..=255` red, green, blue, and straight
    /// alpha, converting RGB to linear light via IEC 61966-2-1.
    pub fn srgb_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::srgb(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            f32::from(a) / 255.0,
        )
    }

    /// Returns the linear RGBA components `[r, g, b, a]`.
    pub const fn components(self) -> [f32; 4] {
        self.0
    }

    /// Returns the linear red channel in `0.0..=1.0`.
    pub const fn r(self) -> f32 {
        self.0[0]
    }

    /// Returns the linear green channel in `0.0..=1.0`.
    pub const fn g(self) -> f32 {
        self.0[1]
    }

    /// Returns the linear blue channel in `0.0..=1.0`.
    pub const fn b(self) -> f32 {
        self.0[2]
    }

    /// Returns the straight alpha channel in `0.0..=1.0`.
    pub const fn a(self) -> f32 {
        self.0[3]
    }

    /// Returns a copy of this color with `alpha` clamped to `0.0..=1.0`
    /// (NaN becomes `0.0`), matching [`Color::rgba`].
    pub fn with_alpha(self, alpha: f32) -> Self {
        Self([self.0[0], self.0[1], self.0[2], clamp_channel(alpha)])
    }
}

/// Drawing commands for the current application update.
///
/// Positions and dimensions are local to the active transform. By default
/// they are logical pixels measured from the top-left of the client area.
/// X increases to the right and Y increases down.
/// The engine draws shapes in submission order using source-over blending.
/// Submit all desired shapes and the background color on each update.
pub struct Draw2d {
    commands: Vec<DrawCommand>,
    sprites: Vec<SpriteCommand>,
    #[cfg(feature = "text")]
    text: Vec<TextCommand>,
    pub(crate) texture_owner: Option<u64>,
    spaces: Vec<DrawSpan>,
    viewport: (f32, f32),
    clear_color: Color,
    circle_directions: geometry::CircleDirections,
}

impl Default for Draw2d {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            sprites: Vec::new(),
            #[cfg(feature = "text")]
            text: Vec::new(),
            texture_owner: None,
            spaces: Vec::new(),
            viewport: (0.0, 0.0),
            clear_color: Color::BLACK,
            circle_directions: geometry::CircleDirections::default(),
        }
    }
}

impl Draw2d {
    /// Sets the background color for this update's frame.
    ///
    /// The default is opaque black at the start of every update. Calling this
    /// multiple times uses the last color for the whole frame.
    pub fn set_clear_color(&mut self, color: Color) {
        self.clear_color = color;
    }

    /// Returns this update's logical viewport size as `(width, height)`.
    pub fn viewport_size(&self) -> (f32, f32) {
        self.viewport
    }

    /// Uses this local-to-world or local-to-screen transform for later commands.
    pub fn set_transform(&mut self, transform: Transform2d) {
        self.set_space(DrawSpace {
            transform,
            ..self.active_space()
        });
    }

    /// Restores the identity object transform for later commands.
    pub fn reset_transform(&mut self) {
        self.set_transform(Transform2d::IDENTITY);
    }

    /// Views later commands through this camera. A command retains a copy of it.
    pub fn set_camera(&mut self, camera: Camera2d) {
        self.set_space(DrawSpace {
            camera: Some(camera),
            ..self.active_space()
        });
    }

    /// Draws later commands in logical screen space using the active transform.
    pub fn clear_camera(&mut self) {
        self.set_space(DrawSpace {
            camera: None,
            ..self.active_space()
        });
    }

    /// Fills a rectangle whose top-left corner is `(x, y)`.
    ///
    /// `width` extends to the right and `height` extends downward. Rectangles
    /// with empty or non-finite bounds are ignored.
    pub fn fill_rectangle(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        self.submit_rectangle([x, y], [width, height], None, color);
    }

    /// Fills the triangle defined by the three `[x, y]` points `a`, `b`, and `c`.
    ///
    /// Points may be given in either winding order. Triangles with non-finite
    /// coordinates are ignored, and collinear points cover no area.
    pub fn fill_triangle(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: Color) {
        let points = [a, b, c];
        if points.iter().flatten().all(|axis| axis.is_finite()) {
            self.commands.push(DrawCommand {
                shape: Shape::Triangle(points),
                color,
            });
        }
    }

    /// Fills a circle centered at `(x, y)` with the given `radius`.
    ///
    /// The center and radius are in local units. A nonpositive radius or
    /// non-finite or unrepresentable geometry is ignored.
    pub fn fill_circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.submit_circle([x, y], radius, None, color);
    }

    /// Draws an outline inside the circle centered at `(x, y)`.
    ///
    /// `radius` gives the outer radius, and `thickness` extends inward. Both
    /// are in local units. A thickness at least as large as the radius
    /// fills the circle. Nonpositive lengths or non-finite or unrepresentable
    /// geometry are ignored.
    pub fn stroke_circle(&mut self, x: f32, y: f32, radius: f32, thickness: f32, color: Color) {
        if valid_length(thickness) {
            self.submit_circle([x, y], radius, Some(thickness), color);
        }
    }

    /// Draws an outline inside the rectangle with top-left corner `(x, y)`.
    ///
    /// `width` extends right, `height` extends down, and `thickness` extends
    /// inward from each edge. All values are in logical pixels. If the inset
    /// consumes the interior, the rectangle is filled. Nonpositive thickness
    /// or empty, non-finite, or unrepresentable geometry is ignored.
    pub fn stroke_rectangle(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        thickness: f32,
        color: Color,
    ) {
        if valid_length(thickness) {
            self.submit_rectangle([x, y], [width, height], Some(thickness), color);
        }
    }

    /// Draws a line from `start` to `end`, both given as `[x, y]`.
    ///
    /// The line has flat ends at the endpoints, and its `thickness` in
    /// logical pixels is centered on the segment. Zero-length segments,
    /// nonpositive thickness, and non-finite or unrepresentable geometry are
    /// ignored.
    pub fn draw_line(&mut self, start: [f32; 2], end: [f32; 2], thickness: f32, color: Color) {
        if start != end
            && valid_length(thickness)
            && start.into_iter().chain(end).all(f32::is_finite)
        {
            self.commands.push(DrawCommand {
                shape: Shape::Line {
                    start,
                    end,
                    thickness,
                },
                color,
            });
        }
    }

    fn submit_rectangle(
        &mut self,
        top_left: [f32; 2],
        [width, height]: [f32; 2],
        stroke: Option<f32>,
        color: Color,
    ) {
        let [left, top] = top_left;
        let right = left + width;
        let bottom = top + height;
        if left < right
            && top < bottom
            && [left, top, right, bottom].into_iter().all(f32::is_finite)
        {
            self.commands.push(DrawCommand {
                shape: Shape::Rectangle {
                    top_left,
                    bottom_right: [right, bottom],
                    stroke,
                },
                color,
            });
        }
    }

    fn submit_circle(&mut self, center: [f32; 2], radius: f32, stroke: Option<f32>, color: Color) {
        if valid_length(radius)
            && center.into_iter().all(|axis| {
                let low = axis - radius;
                let high = axis + radius;
                low.is_finite() && high.is_finite() && low < high
            })
        {
            self.commands.push(DrawCommand {
                shape: Shape::Circle {
                    center,
                    radius,
                    stroke,
                },
                color,
            });
        }
    }

    pub(crate) fn begin_frame(&mut self, viewport: (f32, f32)) {
        self.commands.clear();
        self.sprites.clear();
        #[cfg(feature = "text")]
        self.text.clear();
        self.spaces.clear();
        self.viewport = viewport;
        self.clear_color = Color::BLACK;
    }

    /// Returns the background clear color configured for this frame.
    pub fn clear_color(&self) -> Color {
        self.clear_color
    }

    /// Returns the total number of retained shape, sprite, and text commands in this frame.
    pub fn command_count(&self) -> usize {
        let count = self.commands.len() + self.sprites.len();
        #[cfg(feature = "text")]
        let count = count + self.text.len();
        count
    }

    pub(crate) fn has_sprites(&self) -> bool {
        !self.sprites.is_empty()
    }

    #[cfg(feature = "profiling")]
    pub(crate) fn sprite_count(&self) -> usize {
        self.sprites.len()
    }

    pub(crate) fn generate_vertices(&mut self, viewport: (f32, f32), vertices: &mut Vec<Vertex>) {
        debug_assert!(self.sprites.is_empty());
        vertices.clear();
        let (width, height) = viewport;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }

        let first = self
            .spaces
            .first()
            .map_or(self.commands.len(), |span| span.start);
        for command in &self.commands[..first] {
            geometry::append_command(command, viewport, vertices, &mut self.circle_directions);
        }

        for (index, span) in self.spaces.iter().enumerate() {
            let end = self
                .spaces
                .get(index + 1)
                .map_or(self.commands.len(), |next| next.start);
            let commands = &self.commands[span.start..end];
            if commands.is_empty() {
                continue;
            }
            let transform = match span.space.camera {
                Some(camera) => camera.local_to_screen(span.space.transform, viewport),
                None => Some(span.space.transform),
            };
            if let Some(transform) = transform {
                geometry::append_transformed(
                    commands,
                    viewport,
                    transform,
                    vertices,
                    &mut self.circle_directions,
                );
            }
        }
    }

    fn active_space(&self) -> DrawSpace {
        self.spaces
            .last()
            .map_or_else(DrawSpace::default, |span| span.space)
    }

    fn set_space(&mut self, space: DrawSpace) {
        let start = self.command_count();
        if self.spaces.last().is_some_and(|span| span.start == start) {
            self.spaces.pop();
        }
        if self.active_space() != space {
            self.spaces.push(DrawSpan { start, space });
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct DrawSpace {
    transform: Transform2d,
    camera: Option<Camera2d>,
}

// All commands from start up to the next span capture the same drawing state.
struct DrawSpan {
    start: usize,
    space: DrawSpace,
}

struct DrawCommand {
    shape: Shape,
    color: Color,
}

enum Shape {
    Rectangle {
        top_left: [f32; 2],
        bottom_right: [f32; 2],
        stroke: Option<f32>,
    },
    Triangle([[f32; 2]; 3]),
    Circle {
        center: [f32; 2],
        radius: f32,
        stroke: Option<f32>,
    },
    Line {
        start: [f32; 2],
        end: [f32; 2],
        thickness: f32,
    },
}

#[derive(Debug, PartialEq)]
pub(crate) struct Vertex {
    pub(crate) position: [f32; 2],
    pub(crate) color: [f32; 4],
}

fn valid_length(length: f32) -> bool {
    length.is_finite() && length > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::logical_to_ndc;

    #[test]
    fn rectangle_expands_to_two_triangles_with_a_shared_edge() {
        let mut draw = Draw2d::default();
        draw.fill_rectangle(100.0, 50.0, 200.0, 100.0, Color::BLACK);
        let mut vertices = Vec::new();

        draw.generate_vertices((800.0, 400.0), &mut vertices);

        let positions: Vec<_> = vertices.iter().map(|vertex| vertex.position).collect();
        assert_eq!(
            positions,
            [
                [-0.75, 0.75],
                [-0.75, 0.25],
                [-0.25, 0.75],
                [-0.25, 0.75],
                [-0.75, 0.25],
                [-0.25, 0.25],
            ]
        );
    }

    #[test]
    fn triangle_expands_in_the_submitted_point_order() {
        let mut draw = Draw2d::default();
        draw.fill_triangle([0.0, 0.0], [50.0, 50.0], [100.0, 0.0], Color::BLACK);
        let mut vertices = Vec::new();

        draw.generate_vertices((100.0, 100.0), &mut vertices);

        let positions: Vec<_> = vertices.iter().map(|vertex| vertex.position).collect();
        assert_eq!(positions, [[-1.0, 1.0], [0.0, 0.0], [1.0, 1.0]]);
    }

    #[test]
    fn logical_viewport_corners_map_to_clip_space_with_y_inverted() {
        let viewport = (640.0, 480.0);
        assert_eq!(logical_to_ndc([0.0, 0.0], viewport), [-1.0, 1.0]);
        assert_eq!(logical_to_ndc([320.0, 240.0], viewport), [0.0, 0.0]);
        assert_eq!(logical_to_ndc([640.0, 480.0], viewport), [1.0, -1.0]);
    }

    #[test]
    fn redrawing_retained_commands_uses_the_latest_logical_viewport() {
        let mut draw = Draw2d::default();
        draw.begin_frame((400.0, 400.0));
        draw.fill_rectangle(100.0, 50.0, 200.0, 100.0, Color::BLACK);
        let mut vertices = Vec::new();

        draw.generate_vertices((400.0, 400.0), &mut vertices);
        assert_eq!(vertices[0].position, [-0.5, 0.75]);
        assert_eq!(vertices[5].position, [0.5, 0.25]);

        draw.generate_vertices((800.0, 200.0), &mut vertices);
        assert_eq!(vertices.len(), 6);
        assert_eq!(vertices[0].position, [-0.75, 0.5]);
        assert_eq!(vertices[5].position, [-0.25, -0.5]);
        assert_eq!(draw.viewport_size(), (400.0, 400.0));
    }

    #[test]
    fn zero_sized_viewports_clear_vertices_and_retain_commands() {
        let mut draw = Draw2d::default();
        draw.fill_rectangle(0.0, 0.0, 50.0, 50.0, Color::BLACK);
        let mut vertices = Vec::new();

        for zero_sized in [(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)] {
            draw.generate_vertices((100.0, 100.0), &mut vertices);
            assert_eq!(vertices.len(), 6);
            draw.generate_vertices(zero_sized, &mut vertices);
            assert!(vertices.is_empty());
        }
    }

    #[test]
    fn the_default_drawing_is_empty_with_an_opaque_black_background() {
        let mut draw = Draw2d::default();
        let mut vertices = Vec::new();

        draw.generate_vertices((100.0, 100.0), &mut vertices);

        assert!(vertices.is_empty());
        assert_eq!(draw.viewport_size(), (0.0, 0.0));
        assert_eq!(draw.clear_color().components(), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn each_update_replaces_commands_and_resets_the_background() {
        let mut draw = Draw2d::default();
        draw.begin_frame((100.0, 100.0));
        draw.set_clear_color(Color::rgba(1.0, 0.0, 0.0, 1.0));
        let background = Color::rgba(0.125, 0.25, 0.5, 1.0);
        draw.set_clear_color(background);
        draw.fill_rectangle(0.0, 0.0, 20.0, 20.0, Color::BLACK);
        let mut vertices = Vec::new();

        for _ in 0..2 {
            draw.generate_vertices((100.0, 100.0), &mut vertices);
            assert_eq!(vertices.len(), 6);
            assert_eq!(draw.clear_color(), background);
        }

        draw.begin_frame((200.0, 100.0));
        draw.generate_vertices((200.0, 100.0), &mut vertices);
        assert!(vertices.is_empty());
        assert_eq!(draw.clear_color(), Color::BLACK);
        assert_eq!(draw.viewport_size(), (200.0, 100.0));
    }

    #[test]
    fn mixed_shapes_preserve_submission_order_and_straight_alpha() {
        let mut draw = Draw2d::default();
        let red = Color::rgba(1.0, 0.0, 0.0, 0.25);
        let green = Color::rgba(0.0, 1.0, 0.0, 0.5);
        let blue = Color::rgba(0.0, 0.0, 1.0, 0.75);
        draw.fill_triangle([0.0, 0.0], [0.0, 40.0], [40.0, 0.0], red);
        draw.fill_rectangle(0.0, 0.0, 20.0, 20.0, green);
        draw.fill_triangle([0.0, 0.0], [0.0, 20.0], [20.0, 0.0], blue);
        let mut vertices = Vec::new();

        draw.generate_vertices((100.0, 100.0), &mut vertices);

        let colors: Vec<_> = vertices.iter().map(|vertex| vertex.color).collect();
        assert_eq!(
            colors,
            [
                [[1.0, 0.0, 0.0, 0.25]; 3].as_slice(),
                [[0.0, 1.0, 0.0, 0.5]; 6].as_slice(),
                [[0.0, 0.0, 1.0, 0.75]; 3].as_slice(),
            ]
            .concat()
        );
    }

    #[test]
    fn rgba_clamps_components_and_replaces_nan() {
        assert_eq!(
            Color::rgba(-0.2, 1.5, f32::NAN, 0.5).components(),
            [0.0, 1.0, 0.0, 0.5]
        );
        assert_eq!(
            Color::rgba(f32::NEG_INFINITY, f32::INFINITY, 0.25, f32::NAN).components(),
            [0.0, 1.0, 0.25, 0.0]
        );
    }

    #[test]
    fn color_accessors_and_with_alpha_preserve_rgb_and_clamp() {
        let base = Color::rgba(0.2, 0.4, 0.6, 0.8);
        assert_eq!(base.components(), [0.2, 0.4, 0.6, 0.8]);
        assert_eq!(
            (base.r(), base.g(), base.b(), base.a()),
            (0.2, 0.4, 0.6, 0.8)
        );

        let faded = base.with_alpha(0.25);
        assert_eq!(faded.components(), [0.2, 0.4, 0.6, 0.25]);
        assert_eq!(base.with_alpha(-1.0).a(), 0.0);
        assert_eq!(base.with_alpha(2.0).a(), 1.0);
        assert_eq!(base.with_alpha(f32::NAN).a(), 0.0);
        assert_eq!(base.with_alpha(f32::INFINITY).a(), 1.0);
    }

    #[test]
    fn srgb_helpers_convert_gamma_and_preserve_endpoints_and_alpha() {
        let black = Color::srgb(0.0, 0.0, 0.0, 1.0);
        assert_eq!(black.components(), [0.0, 0.0, 0.0, 1.0]);
        let white = Color::srgb(1.0, 1.0, 1.0, 1.0);
        assert!((white.r() - 1.0).abs() < 1e-6);
        assert!((white.g() - 1.0).abs() < 1e-6);
        assert!((white.b() - 1.0).abs() < 1e-6);
        assert_eq!(white.a(), 1.0);

        let mid = Color::srgb(0.5, 0.5, 0.5, 0.5);
        assert!((mid.r() - 0.21404114).abs() < 1e-4, "mid r={}", mid.r());
        assert_eq!(mid.a(), 0.5);

        let clamped = Color::srgb(-0.5, 2.0, f32::NAN, 1.5);
        assert_eq!(clamped.r(), 0.0);
        assert!((clamped.g() - 1.0).abs() < 1e-6);
        assert_eq!(clamped.b(), 0.0);
        assert_eq!(clamped.a(), 1.0);

        let u8_black = Color::srgb_u8(0, 0, 0, 255);
        assert_eq!(u8_black.components(), [0.0, 0.0, 0.0, 1.0]);
        let u8_white = Color::srgb_u8(255, 255, 255, 128);
        assert!((u8_white.r() - 1.0).abs() < 1e-6);
        assert!((u8_white.a() - (128.0 / 255.0)).abs() < 1e-6);
        let u8_mid = Color::srgb_u8(128, 128, 128, 255);
        assert!(
            (u8_mid.r() - 0.21586).abs() < 1e-3,
            "u8 mid r={}",
            u8_mid.r()
        );
    }

    #[test]
    fn invalid_shape_coordinates_produce_no_vertices() {
        let mut draw = Draw2d::default();
        draw.fill_rectangle(0.0, 0.0, -10.0, 10.0, Color::BLACK);
        draw.fill_rectangle(0.0, 0.0, 10.0, 0.0, Color::BLACK);
        draw.fill_rectangle(f32::MAX, 0.0, f32::MAX, 10.0, Color::BLACK);
        draw.fill_triangle([0.0, 0.0], [1.0, 0.0], [f32::NAN, 1.0], Color::BLACK);
        let mut vertices = Vec::new();

        draw.generate_vertices((100.0, 100.0), &mut vertices);

        assert!(vertices.is_empty());
    }
}
