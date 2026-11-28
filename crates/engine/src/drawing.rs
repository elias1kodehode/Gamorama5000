/// An RGBA color with linear-light RGB components and straight alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color([f32; 4]);

impl Color {
    const BLACK: Self = Self([0.0, 0.0, 0.0, 1.0]);

    /// Creates a color from red, green, blue, and opacity, in that order.
    ///
    /// Each component is clamped to `0.0..=1.0`. NaN components become `0.0`.
    /// RGB values are linear, and alpha ranges from transparent to opaque.
    pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self([r, g, b, a].map(|component| {
            if component.is_nan() {
                0.0
            } else {
                component.clamp(0.0, 1.0)
            }
        }))
    }

    pub(crate) fn components(self) -> [f32; 4] {
        self.0
    }
}

/// Drawing commands for the current application update.
///
/// Positions and dimensions are logical pixels, with the origin at the top-left
/// of the window's client area. X increases to the right and Y increases down.
/// The engine draws shapes in submission order using source-over blending.
/// Submit all desired shapes and the background color on each update.
pub struct Draw2d {
    commands: Vec<DrawCommand>,
    viewport: (f32, f32),
    clear_color: Color,
}

impl Default for Draw2d {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            viewport: (0.0, 0.0),
            clear_color: Color::BLACK,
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

    /// Fills a rectangle whose top-left corner is `(x, y)`.
    ///
    /// `width` extends to the right and `height` extends downward. Rectangles
    /// with empty or non-finite bounds are ignored.
    pub fn fill_rectangle(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        let right = x + width;
        let bottom = y + height;
        if x < right && y < bottom && [x, y, right, bottom].into_iter().all(f32::is_finite) {
            self.commands.push(DrawCommand::Rectangle {
                top_left: [x, y],
                bottom_right: [right, bottom],
                color,
            });
        }
    }

    /// Fills the triangle defined by the three `[x, y]` points `a`, `b`, and `c`.
    ///
    /// Points may be given in either winding order. Triangles with non-finite
    /// coordinates are ignored, and collinear points cover no area.
    pub fn fill_triangle(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: Color) {
        let points = [a, b, c];
        if points.iter().flatten().all(|axis| axis.is_finite()) {
            self.commands.push(DrawCommand::Triangle { points, color });
        }
    }

    pub(crate) fn begin_frame(&mut self, viewport: (f32, f32)) {
        self.commands.clear();
        self.viewport = viewport;
        self.clear_color = Color::BLACK;
    }

    pub(crate) fn clear_color(&self) -> Color {
        self.clear_color
    }

    pub(crate) fn generate_vertices(&self, viewport: (f32, f32), vertices: &mut Vec<Vertex>) {
        vertices.clear();
        let (width, height) = viewport;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }

        for command in &self.commands {
            match *command {
                DrawCommand::Rectangle {
                    top_left: [left, top],
                    bottom_right: [right, bottom],
                    color,
                } => {
                    let positions = [
                        [left, top],
                        [left, bottom],
                        [right, top],
                        [right, top],
                        [left, bottom],
                        [right, bottom],
                    ];
                    append_vertices(positions, color, viewport, vertices);
                }
                DrawCommand::Triangle { points, color } => {
                    append_vertices(points, color, viewport, vertices);
                }
            }
        }
    }
}

enum DrawCommand {
    Rectangle {
        top_left: [f32; 2],
        bottom_right: [f32; 2],
        color: Color,
    },
    Triangle {
        points: [[f32; 2]; 3],
        color: Color,
    },
}

#[derive(Debug, PartialEq)]
pub(crate) struct Vertex {
    pub(crate) position: [f32; 2],
    pub(crate) color: [f32; 4],
}

fn append_vertices<const N: usize>(
    points: [[f32; 2]; N],
    color: Color,
    viewport: (f32, f32),
    vertices: &mut Vec<Vertex>,
) {
    let positions = points.map(|point| logical_to_ndc(point, viewport));
    if positions.iter().flatten().all(|axis| axis.is_finite()) {
        let color = color.components();
        vertices.extend(positions.map(|position| Vertex { position, color }));
    }
}

fn logical_to_ndc([x, y]: [f32; 2], (width, height): (f32, f32)) -> [f32; 2] {
    // Keep intermediate calculations finite even for large offscreen positions.
    let x = 2.0 * f64::from(x) / f64::from(width) - 1.0;
    let y = 1.0 - 2.0 * f64::from(y) / f64::from(height);
    [x as f32, y as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let draw = Draw2d::default();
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
