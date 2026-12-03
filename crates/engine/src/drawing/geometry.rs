use std::f64::consts::{PI, TAU};

use crate::Transform2d;

use super::{DrawCommand, Shape, Vertex};

pub(super) fn sprite_corners(
    [[left, top], [right, bottom]]: [[f32; 2]; 2],
    viewport: (f32, f32),
    transform: Transform2d,
) -> Option<[[f32; 2]; 4]> {
    if transform == Transform2d::IDENTITY {
        let [left, top] = project([left, top], viewport)?;
        let [right, bottom] = project([right, bottom], viewport)?;
        Some([[left, top], [left, bottom], [right, top], [right, bottom]])
    } else {
        let projection = TransformedProjection {
            viewport: [f64::from(viewport.0), f64::from(viewport.1)],
            transform,
            scale: 1.0,
        };
        Some([
            projection.point([left, top])?,
            projection.point([left, bottom])?,
            projection.point([right, top])?,
            projection.point([right, bottom])?,
        ])
    }
}

pub(super) fn layer_sprite_corners(
    [[left, top], [right, bottom]]: [[f32; 2]; 2],
    viewport: [f64; 2],
    transform: Transform2d,
) -> Option<[[f32; 2]; 4]> {
    if transform == Transform2d::IDENTITY {
        let [left, top] = project_viewport([f64::from(left), f64::from(top)], viewport)?;
        let [right, bottom] = project_viewport([f64::from(right), f64::from(bottom)], viewport)?;
        return Some([[left, top], [left, bottom], [right, top], [right, bottom]]);
    }
    let projection = TransformedProjection {
        viewport,
        transform,
        scale: 1.0,
    };
    Some([
        projection.point([left, top])?,
        projection.point([left, bottom])?,
        projection.point([right, top])?,
        projection.point([right, bottom])?,
    ])
}

const MAX_CIRCLE_SAGITTA: f64 = 0.25;
const MIN_CIRCLE_SEGMENTS: usize = 8;
const MAX_CIRCLE_SEGMENTS: usize = 256;
const CIRCLE_SEGMENT_COUNTS: usize = MAX_CIRCLE_SEGMENTS - MIN_CIRCLE_SEGMENTS + 1;

type DirectionTable = [Option<Box<[[f64; 2]]>>; CIRCLE_SEGMENT_COUNTS];

#[derive(Default)]
pub(super) struct CircleDirections(Option<Box<DirectionTable>>);

impl CircleDirections {
    fn intermediate(&mut self, segments: usize) -> &[[f64; 2]] {
        let table = self
            .0
            .get_or_insert_with(|| Box::new([const { None }; CIRCLE_SEGMENT_COUNTS]));
        table[segments - MIN_CIRCLE_SEGMENTS].get_or_insert_with(|| {
            let angle_step = TAU / segments as f64;
            (1..segments)
                .map(|step| {
                    let (sin, cos) = (step as f64 * angle_step).sin_cos();
                    [cos, sin]
                })
                .collect()
        })
    }
}

pub(super) fn append_command(
    command: &DrawCommand,
    viewport: (f32, f32),
    output: &mut Vec<Vertex>,
    circle_directions: &mut CircleDirections,
) {
    append(
        command,
        DirectProjection(viewport),
        output,
        circle_directions,
    );
}

pub(super) fn append_transformed(
    commands: &[DrawCommand],
    viewport: (f32, f32),
    transform: Transform2d,
    output: &mut Vec<Vertex>,
    circle_directions: &mut CircleDirections,
) {
    if transform == Transform2d::IDENTITY {
        for command in commands {
            append_command(command, viewport, output, circle_directions);
        }
        return;
    }
    append_layer(
        commands,
        [f64::from(viewport.0), f64::from(viewport.1)],
        transform,
        output,
        circle_directions,
    );
}

pub(super) fn append_layer(
    commands: &[DrawCommand],
    viewport: [f64; 2],
    transform: Transform2d,
    output: &mut Vec<Vertex>,
    circle_directions: &mut CircleDirections,
) {
    let projection = TransformedProjection {
        viewport,
        transform,
        scale: transform.scale(),
    };
    for command in commands {
        append(command, projection, output, circle_directions);
    }
}

fn append<P: Projection>(
    command: &DrawCommand,
    projection: P,
    output: &mut Vec<Vertex>,
    circle_directions: &mut CircleDirections,
) {
    let beginning = output.len();
    let result = Geometry {
        projection,
        color: command.color.components(),
        output,
    }
    .append(&command.shape, circle_directions);
    if result.is_none() {
        output.truncate(beginning);
    }
}

struct Geometry<'a, P> {
    projection: P,
    color: [f32; 4],
    output: &'a mut Vec<Vertex>,
}

impl<P: Projection> Geometry<'_, P> {
    fn append(&mut self, shape: &Shape, circle_directions: &mut CircleDirections) -> Option<()> {
        match *shape {
            Shape::Rectangle {
                top_left,
                bottom_right,
                stroke: Some(thickness),
            } => self.stroke_rectangle(top_left, bottom_right, thickness),
            Shape::Rectangle {
                top_left,
                bottom_right,
                stroke: None,
            } => self.rectangle(top_left, bottom_right),
            Shape::Triangle([a, b, c]) => {
                self.triangle([
                    self.projection.point(a)?,
                    self.projection.point(b)?,
                    self.projection.point(c)?,
                ]);
                Some(())
            }
            Shape::Circle {
                center,
                radius,
                stroke,
            } => self.circle(center, radius, stroke, circle_directions),
            Shape::Line {
                start,
                end,
                thickness,
            } => self.line(start, end, thickness),
        }
    }

    fn triangle(&mut self, points: [[f32; 2]; 3]) {
        self.output.extend(points.map(|position| Vertex {
            position,
            color: self.color,
        }));
    }

    fn quadrilateral(&mut self, [a, b, c, d]: [[f32; 2]; 4]) {
        self.triangle([a, b, c]);
        self.triangle([c, b, d]);
    }

    fn rectangle(&mut self, top_left: [f32; 2], bottom_right: [f32; 2]) -> Option<()> {
        if P::TRANSFORMED {
            let [left, top] = top_left;
            let [right, bottom] = bottom_right;
            self.quadrilateral([
                self.projection.point([left, top])?,
                self.projection.point([left, bottom])?,
                self.projection.point([right, top])?,
                self.projection.point([right, bottom])?,
            ]);
        } else {
            let [left, top] = self.projection.point(top_left)?;
            let [right, bottom] = self.projection.point(bottom_right)?;
            self.quadrilateral([[left, top], [left, bottom], [right, top], [right, bottom]]);
        }
        Some(())
    }

    fn stroke_rectangle(
        &mut self,
        [left, top]: [f32; 2],
        [right, bottom]: [f32; 2],
        thickness: f32,
    ) -> Option<()> {
        let inner_left = left + thickness;
        let inner_right = right - thickness;
        let inner_top = top + thickness;
        let inner_bottom = bottom - thickness;
        if inner_left >= inner_right || inner_top >= inner_bottom {
            return self.rectangle([left, top], [right, bottom]);
        }

        // The horizontal strips own the corners. The side strips share the edges.
        self.rectangle([left, top], [right, inner_top])?;
        self.rectangle([left, inner_bottom], [right, bottom])?;
        self.rectangle([left, inner_top], [inner_left, inner_bottom])?;
        self.rectangle([inner_right, inner_top], [right, inner_bottom])?;
        Some(())
    }

    fn circle(
        &mut self,
        center: [f32; 2],
        radius: f32,
        stroke: Option<f32>,
        circle_directions: &mut CircleDirections,
    ) -> Option<()> {
        let center_point = self.projection.point(center)?;
        let center = center.map(f64::from);
        let radius = f64::from(radius);
        let inner_radius = stroke.map_or(0.0, |thickness| (radius - f64::from(thickness)).max(0.0));
        let projection = self.projection;
        let point_on_circle = |distance, direction: [f64; 2]| {
            projection.precise_point([
                center[0] + distance * direction[0],
                center[1] + distance * direction[1],
            ])
        };
        let rim_points = |direction| {
            let outer = point_on_circle(radius, direction)?;
            let inner = if inner_radius > 0.0 {
                point_on_circle(inner_radius, direction)?
            } else {
                center_point
            };
            Some([outer, inner])
        };

        let segments = circle_segment_count(projection.screen_radius(radius));
        let first = rim_points([1.0, 0.0])?;
        let mut previous = first;
        let intermediate = circle_directions.intermediate(segments);
        for next in intermediate
            .iter()
            .copied()
            .map(rim_points)
            .chain([Some(first)])
        {
            let next = next?;
            let [outer, inner] = previous;
            let [next_outer, next_inner] = next;
            if inner_radius > 0.0 {
                self.quadrilateral([outer, inner, next_outer, next_inner]);
            } else {
                self.triangle([center_point, outer, next_outer]);
            }
            previous = next;
        }
        Some(())
    }

    fn line(&mut self, start: [f32; 2], end: [f32; 2], thickness: f32) -> Option<()> {
        let [start_x, start_y] = start.map(f64::from);
        let [end_x, end_y] = end.map(f64::from);
        let dx = end_x - start_x;
        let dy = end_y - start_y;
        let length = dx.hypot(dy);
        let half_thickness = f64::from(thickness) * 0.5;
        let offset_x = -dy / length * half_thickness;
        let offset_y = dx / length * half_thickness;
        self.quadrilateral([
            self.projection
                .precise_point([start_x + offset_x, start_y + offset_y])?,
            self.projection
                .precise_point([start_x - offset_x, start_y - offset_y])?,
            self.projection
                .precise_point([end_x + offset_x, end_y + offset_y])?,
            self.projection
                .precise_point([end_x - offset_x, end_y - offset_y])?,
        ]);
        Some(())
    }
}

// The two static projections share tessellation without a per-vertex mode check.
trait Projection: Copy {
    const TRANSFORMED: bool;
    fn point(self, point: [f32; 2]) -> Option<[f32; 2]>;
    fn precise_point(self, point: [f64; 2]) -> Option<[f32; 2]>;
    fn screen_radius(self, radius: f64) -> f64;
}

#[derive(Clone, Copy)]
struct DirectProjection((f32, f32));

impl Projection for DirectProjection {
    const TRANSFORMED: bool = false;

    fn point(self, point: [f32; 2]) -> Option<[f32; 2]> {
        project(point, self.0)
    }

    fn precise_point(self, point: [f64; 2]) -> Option<[f32; 2]> {
        project_precise(point, self.0)
    }

    fn screen_radius(self, radius: f64) -> f64 {
        radius
    }
}

#[derive(Clone, Copy)]
struct TransformedProjection {
    viewport: [f64; 2],
    transform: Transform2d,
    scale: f64,
}

impl Projection for TransformedProjection {
    const TRANSFORMED: bool = true;

    fn point(self, point: [f32; 2]) -> Option<[f32; 2]> {
        self.precise_point(point.map(f64::from))
    }

    fn precise_point(self, point: [f64; 2]) -> Option<[f32; 2]> {
        project_viewport(self.transform.transform_point(point)?, self.viewport)
    }

    fn screen_radius(self, radius: f64) -> f64 {
        radius * self.scale
    }
}

fn project_viewport([x, y]: [f64; 2], [width, height]: [f64; 2]) -> Option<[f32; 2]> {
    let projected = [
        (x / width * 2.0 - 1.0) as f32,
        (1.0 - y / height * 2.0) as f32,
    ];
    projected
        .into_iter()
        .all(f32::is_finite)
        .then_some(projected)
}

fn circle_segment_count(radius: f64) -> usize {
    // Sagitta s = r * (1 - cos(PI / n)). The half-angle identity avoids
    // rounding 1 - s / r to 1 for large radii when solving for n.
    let half_segment_angle = 2.0 * (MAX_CIRCLE_SAGITTA / (2.0 * radius)).min(1.0).sqrt().asin();
    (PI / half_segment_angle)
        .ceil()
        .clamp(MIN_CIRCLE_SEGMENTS as f64, MAX_CIRCLE_SEGMENTS as f64) as usize
}

fn project_precise(point: [f64; 2], viewport: (f32, f32)) -> Option<[f32; 2]> {
    let point = point.map(|axis| axis as f32);
    if !point.into_iter().all(f32::is_finite) {
        return None;
    }
    project(point, viewport)
}

fn project(point: [f32; 2], viewport: (f32, f32)) -> Option<[f32; 2]> {
    let projected = logical_to_ndc(point, viewport);
    projected
        .into_iter()
        .all(f32::is_finite)
        .then_some(projected)
}

pub(super) fn logical_to_ndc([x, y]: [f32; 2], (width, height): (f32, f32)) -> [f32; 2] {
    let x = 2.0 * f64::from(x) / f64::from(width) - 1.0;
    let y = 1.0 - 2.0 * f64::from(y) / f64::from(height);
    [x as f32, y as f32]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera2d;
    use crate::drawing::{Color, Draw2d};

    #[test]
    fn transformed_rectangle_outline_triangle_and_line_use_every_local_vertex() {
        fn submit(draw: &mut Draw2d) {
            let black = Color::BLACK;
            draw.fill_rectangle(1.0, 2.0, 8.0, 3.0, black);
            draw.stroke_rectangle(6.0, 8.0, 12.0, 17.0, 2.0, black);
            draw.fill_triangle([1.0, 2.0], [5.0, 3.0], [3.0, 11.0], black);
            draw.draw_line([2.0, 6.0], [12.0, 7.0], 4.0, black);
        }

        let transform = Transform2d::new([40.0, 28.0], PI / 3.0, 1.6).unwrap();
        let mut draw = Draw2d::default();
        submit(&mut draw);
        let mut direct = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut direct);

        draw.begin_frame(VIEWPORT);
        draw.set_transform(transform);
        submit(&mut draw);
        let mut transformed = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut transformed);

        assert_eq!(transformed.len(), 6 + 24 + 3 + 6);
        for (local, actual) in direct.iter().zip(&transformed) {
            let expected = transform
                .transform_point(logical_point(local, VIEWPORT).map(f64::from))
                .unwrap();
            assert_point(logical_point(actual, VIEWPORT), expected.map(|v| v as f32));
        }
    }

    #[test]
    fn transformed_circles_select_segments_for_screen_radius_and_close_both_rims() {
        let camera = Camera2d::new([0.0; 2], -0.4, 2.0).unwrap();
        let object = Transform2d::new([5.0, 6.0], PI / 3.0, 1.5).unwrap();
        let center = camera.world_to_screen([5.0, 6.0], VIEWPORT).unwrap();
        let segments = circle_segment_count(60.0);
        assert!(segments > circle_segment_count(20.0));
        let mut draw = Draw2d::default();
        draw.set_camera(camera);
        draw.set_transform(object);
        draw.fill_circle(0.0, 0.0, 20.0, Color::BLACK);
        draw.stroke_circle(0.0, 0.0, 20.0, 4.0, Color::BLACK);
        let mut vertices = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut vertices);

        assert_eq!(vertices.len(), 9 * segments);
        let (fill, ring) = vertices.split_at(3 * segments);
        assert_eq!(fill[1].position, fill.last().unwrap().position);
        assert_eq!(ring[0].position, ring[ring.len() - 3].position);
        assert_eq!(ring[1].position, ring.last().unwrap().position);
        let radius = |vertex: &Vertex| {
            let [x, y] = logical_point(vertex, VIEWPORT).map(f64::from);
            (x - center[0]).hypot(y - center[1]) as f32
        };
        for (fan, rim) in fill.as_chunks::<3>().0.iter().zip(ring.as_chunks::<6>().0) {
            assert_eq!(fan[1].position, rim[0].position);
            assert_close(radius(&rim[0]), 60.0);
            assert_close(radius(&rim[1]), 48.0);
        }
    }

    #[test]
    fn retained_commands_capture_world_and_screen_spaces_and_reproject_on_resize() {
        let mut draw = Draw2d::default();
        let camera = Camera2d::new([10.0, 20.0], 0.0, 1.0).unwrap();
        let red = Color::rgba(1.0, 0.0, 0.0, 0.4);
        let blue = Color::rgba(0.0, 0.0, 1.0, 0.6);
        let green = Color::rgba(0.0, 1.0, 0.0, 0.7);
        draw.fill_rectangle(3.0, 4.0, 5.0, 6.0, red);
        draw.set_camera(camera);
        draw.set_transform(Transform2d::new([10.0, 20.0], 0.0, 2.0).unwrap());
        draw.fill_rectangle(0.0, 0.0, 5.0, 6.0, blue);
        draw.set_camera(Camera2d::new([0.0; 2], 0.0, 2.0).unwrap());
        draw.fill_rectangle(0.0, 0.0, 5.0, 6.0, green);
        draw.clear_camera();
        draw.reset_transform();
        draw.fill_rectangle(13.0, 14.0, 1.0, 2.0, Color::BLACK);
        // A state change after the final command is harmless.
        draw.set_camera(camera);
        draw.set_transform(Transform2d::new([25.0, 30.0], 0.0, 1.0).unwrap());

        let mut vertices = Vec::new();
        for viewport in [VIEWPORT, (179.0, 69.0)] {
            draw.generate_vertices(viewport, &mut vertices);
            assert_eq!(vertices.len(), 24);
            let center = [viewport.0 / 2.0, viewport.1 / 2.0];
            for (shape, (position, color)) in vertices.as_chunks::<6>().0.iter().zip([
                ([3.0, 4.0], red),
                (center, blue),
                ([center[0] + 20.0, center[1] + 40.0], green),
                ([13.0, 14.0], Color::BLACK),
            ]) {
                assert_point(logical_point(&shape[0], viewport), position);
                assert!(
                    shape
                        .iter()
                        .all(|vertex| vertex.color == color.components())
                );
            }
        }

        draw.begin_frame(VIEWPORT);
        draw.fill_rectangle(3.0, 4.0, 5.0, 6.0, red);
        draw.generate_vertices(VIEWPORT, &mut vertices);
        let mut fresh = Draw2d::default();
        fresh.fill_rectangle(3.0, 4.0, 5.0, 6.0, red);
        let mut expected = Vec::new();
        fresh.generate_vertices(VIEWPORT, &mut expected);
        assert_eq!(vertices, expected);
    }

    #[test]
    fn transformed_projection_failure_rolls_back_the_whole_shape() {
        let mut draw = Draw2d::default();
        let viewport = (4.0, 0.5);
        draw.fill_rectangle(0.0, 0.0, 1.0, 0.25, Color::BLACK);
        draw.set_transform(Transform2d::new([0.0; 2], 0.0, 1e38).unwrap());
        draw.fill_circle(0.0, 0.0, 2.0, Color::rgba(1.0, 0.0, 0.0, 0.5));
        draw.reset_transform();
        draw.draw_line([0.0, 0.25], [3.0, 0.25], 0.125, Color::BLACK);
        let mut vertices = Vec::new();
        draw.generate_vertices(viewport, &mut vertices);
        assert_eq!(vertices.len(), 12);
        assert!(
            vertices
                .iter()
                .all(|v| v.color == Color::BLACK.components())
        );
    }

    #[test]
    fn cached_directions_match_the_original_angles_for_every_segment_count() {
        let mut cache = CircleDirections::default();
        assert!(cache.0.is_none());
        for segments in MIN_CIRCLE_SEGMENTS..=MAX_CIRCLE_SEGMENTS {
            let directions = cache.intermediate(segments);
            assert_eq!(directions.len(), segments - 1);
            let angle_step = TAU / segments as f64;
            for (step, direction) in (1..segments).zip(directions) {
                let (sin, cos) = (step as f64 * angle_step).sin_cos();
                assert_eq!(direction.map(f64::to_bits), [cos.to_bits(), sin.to_bits()]);
            }
        }
    }

    #[test]
    fn direction_cache_initializes_lazily_and_is_shared_by_fills_and_rings() {
        let mut draw = Draw2d::default();
        let mut vertices = Vec::new();
        draw.fill_rectangle(1.0, 1.0, 2.0, 2.0, Color::BLACK);
        draw.generate_vertices(VIEWPORT, &mut vertices);
        assert!(draw.circle_directions.0.is_none());

        let radius = 24.0;
        let index = circle_segment_count(f64::from(radius)) - MIN_CIRCLE_SEGMENTS;
        draw.fill_circle(30.0, 30.0, radius, Color::BLACK);
        draw.generate_vertices(VIEWPORT, &mut vertices);
        let initial = draw.circle_directions.0.as_ref().unwrap();
        let entry = initial[index].as_ref().unwrap().as_ptr();

        draw.begin_frame(VIEWPORT);
        draw.stroke_circle(32.0, 31.0, radius, 2.0, Color::BLACK);
        draw.generate_vertices(VIEWPORT, &mut vertices);
        let retained = draw.circle_directions.0.as_ref().unwrap();
        assert_eq!(retained.iter().flatten().count(), 1);
        assert_eq!(retained[index].as_ref().unwrap().as_ptr(), entry);
    }

    #[test]
    fn cached_circles_keep_the_original_projected_vertex_bits_and_order() {
        let mut draw = Draw2d::default();
        let mut vertices = Vec::new();
        let color = Color::rgba(0.15, 0.95, 0.3, 0.4);
        for (center, radius, stroke) in [
            ([9.0, 11.0], 0.5, None),
            ([26.0, 19.0], 24.5, Some(3.25)),
            ([-4.0, 21.0], 24.5, Some(80.0)),
            ([f32::MAX / 4.0, 12.0], f32::MAX / 3.0, Some(f32::MAX / 8.0)),
        ] {
            draw.begin_frame(VIEWPORT);
            if let Some(thickness) = stroke {
                draw.stroke_circle(center[0], center[1], radius, thickness, color);
            } else {
                draw.fill_circle(center[0], center[1], radius, color);
            }
            for viewport in [VIEWPORT, (240.0, 100.0)] {
                draw.generate_vertices(viewport, &mut vertices);
                let expected = uncached_circle_positions(center, radius, stroke, viewport);
                assert_eq!(vertices.len(), expected.len());
                for (vertex, position) in vertices.iter().zip(expected) {
                    assert_eq!(
                        vertex.position.map(f32::to_bits),
                        position.map(f32::to_bits)
                    );
                    assert_eq!(vertex.color, color.components());
                }
            }
        }
    }

    fn uncached_circle_positions(
        center: [f32; 2],
        radius: f32,
        stroke: Option<f32>,
        viewport: (f32, f32),
    ) -> Vec<[f32; 2]> {
        let center_point = project(center, viewport).unwrap();
        let center = center.map(f64::from);
        let radius = f64::from(radius);
        let inner = stroke.map_or(0.0, |thickness| (radius - f64::from(thickness)).max(0.0));
        let segments = circle_segment_count(radius);
        let angle_step = TAU / segments as f64;
        let rim = |distance, cos, sin| {
            project_precise(
                [center[0] + distance * cos, center[1] + distance * sin],
                viewport,
            )
            .unwrap()
        };
        let mut positions = Vec::new();
        let mut last_outer = rim(radius, 1.0, 0.0);
        let mut last_inner = rim(inner, 1.0, 0.0);
        for step in 1..=segments {
            let (sin, cos) = if step == segments {
                (0.0, 1.0)
            } else {
                (step as f64 * angle_step).sin_cos()
            };
            let outer = rim(radius, cos, sin);
            if inner > 0.0 {
                let next_inner = rim(inner, cos, sin);
                positions.extend([last_outer, last_inner, outer, outer, last_inner, next_inner]);
                last_inner = next_inner;
            } else {
                positions.extend([center_point, last_outer, outer]);
            }
            last_outer = outer;
        }
        positions
    }

    const VIEWPORT: (f32, f32) = (100.0, 80.0);

    fn logical_point(vertex: &Vertex, (width, height): (f32, f32)) -> [f32; 2] {
        let [x, y] = vertex.position;
        [(x + 1.0) * 0.5 * width, (1.0 - y) * 0.5 * height]
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
    }

    fn assert_point(actual: [f32; 2], expected: [f32; 2]) {
        assert_close(actual[0], expected[0]);
        assert_close(actual[1], expected[1]);
    }

    fn signed_area_twice([a, b, c]: [[f32; 2]; 3]) -> f32 {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    }

    #[test]
    fn circle_segments_grow_with_radius_and_respect_quality_bounds() {
        assert_eq!(circle_segment_count(0.01), MIN_CIRCLE_SEGMENTS);
        assert_eq!(
            circle_segment_count(f64::from(f32::MAX)),
            MAX_CIRCLE_SEGMENTS
        );
        let mut previous = MIN_CIRCLE_SEGMENTS;
        for radius in [8.0, 32.0, 128.0, 512.0, 2048.0] {
            let segments = circle_segment_count(radius);
            assert!(segments > previous && segments < MAX_CIRCLE_SEGMENTS);
            assert!(radius * (1.0 - (PI / segments as f64).cos()) <= MAX_CIRCLE_SAGITTA);
            assert!(radius * (1.0 - (PI / (segments - 1) as f64).cos()) > MAX_CIRCLE_SAGITTA);
            previous = segments;
        }
    }

    #[test]
    fn circle_fan_covers_the_radius_and_closes_exactly() {
        let mut draw = Draw2d::default();
        let center = [40.0, 30.0];
        let radius = 13.0;
        draw.fill_circle(center[0], center[1], radius, Color::BLACK);
        let mut vertices = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut vertices);

        let segments = circle_segment_count(f64::from(radius));
        assert_eq!(vertices.len(), segments * 3);
        assert_point(logical_point(&vertices[1], VIEWPORT), [53.0, 30.0]);
        for segment in 0..segments {
            let triangle = &vertices[segment * 3..segment * 3 + 3];
            let next_segment = (segment + 1) % segments;
            assert_point(logical_point(&triangle[0], VIEWPORT), center);
            assert_eq!(
                triangle[2].position,
                vertices[next_segment * 3 + 1].position
            );
            for vertex in &triangle[1..] {
                let [x, y] = logical_point(vertex, VIEWPORT);
                assert_close((x - center[0]).hypot(y - center[1]), radius);
            }
        }
    }

    #[test]
    fn circle_stroke_uses_two_closed_rims_and_one_layer_of_triangles() {
        let mut draw = Draw2d::default();
        let color = Color::rgba(0.5, 0.25, 0.75, 0.5);
        draw.stroke_circle(40.0, 30.0, 16.0, 4.0, color);
        let mut vertices = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut vertices);

        let segments = circle_segment_count(16.0);
        assert_eq!(vertices.len(), segments * 6);
        let mut area = 0.0;
        for segment in 0..segments {
            let start = segment * 6;
            let end = ((segment + 1) % segments) * 6;
            let wedge = &vertices[start..start + 6];
            assert_eq!(wedge[2].position, vertices[end].position);
            assert_eq!(wedge[5].position, vertices[end + 1].position);
            for (vertex, radius) in wedge.iter().zip([16.0, 12.0, 16.0, 16.0, 12.0, 12.0]) {
                let [x, y] = logical_point(vertex, VIEWPORT);
                assert_close((x - 40.0).hypot(y - 30.0), radius);
                assert_eq!(vertex.color, color.components());
            }
            for triangle in wedge.as_chunks::<3>().0 {
                let corners = [0, 1, 2].map(|index| logical_point(&triangle[index], VIEWPORT));
                let twice_area = signed_area_twice(corners);
                assert!(twice_area < 0.0);
                area -= 0.5 * twice_area;
            }
        }
        let expected = 0.5 * segments as f64 * (TAU / segments as f64).sin() * (256.0 - 144.0);
        assert!((f64::from(area) - expected).abs() < 0.001);
    }

    #[test]
    fn outlines_that_consume_the_interior_match_the_filled_shape() {
        let mut filled = Draw2d::default();
        filled.fill_circle(24.0, 24.0, 12.0, Color::BLACK);
        filled.fill_rectangle(44.0, 30.0, 24.0, 14.0, Color::BLACK);
        let mut expected = Vec::new();
        filled.generate_vertices(VIEWPORT, &mut expected);

        for (circle_thickness, rect_thickness) in [(12.0, 7.0), (24.0, 12.0)] {
            let mut outlined = Draw2d::default();
            outlined.stroke_circle(24.0, 24.0, 12.0, circle_thickness, Color::BLACK);
            outlined.stroke_rectangle(44.0, 30.0, 24.0, 14.0, rect_thickness, Color::BLACK);
            let mut actual = Vec::new();
            outlined.generate_vertices(VIEWPORT, &mut actual);
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn horizontal_and_vertical_lines_use_flat_endpoints_and_centered_width() {
        for (start, end, corners) in [
            (
                [12.0, 20.0],
                [52.0, 20.0],
                [[12.0, 24.0], [12.0, 16.0], [52.0, 24.0], [52.0, 16.0]],
            ),
            (
                [28.0, 10.0],
                [28.0, 50.0],
                [[24.0, 10.0], [32.0, 10.0], [24.0, 50.0], [32.0, 50.0]],
            ),
        ] {
            let mut draw = Draw2d::default();
            draw.draw_line(start, end, 8.0, Color::BLACK);
            let mut vertices = Vec::new();
            draw.generate_vertices(VIEWPORT, &mut vertices);

            assert_eq!(vertices.len(), 6);
            for (vertex, corner) in vertices.iter().zip([0, 1, 2, 2, 1, 3]) {
                assert_point(logical_point(vertex, VIEWPORT), corners[corner]);
            }
        }
    }

    #[test]
    fn diagonal_lines_have_perpendicular_end_edges_in_either_direction() {
        let start = [16.0, 20.0];
        let end = [40.0, 52.0];
        for (start, end) in [(start, end), (end, start)] {
            let mut draw = Draw2d::default();
            draw.draw_line(start, end, 10.0, Color::BLACK);
            let mut vertices = Vec::new();
            draw.generate_vertices(VIEWPORT, &mut vertices);

            assert_eq!(vertices.len(), 6);
            let unit_direction = [(end[0] - start[0]) / 40.0, (end[1] - start[1]) / 40.0];
            for (pair, center) in [([0, 1], start), ([2, 5], end)] {
                let [[ax, ay], [bx, by]] =
                    pair.map(|index| logical_point(&vertices[index], VIEWPORT));
                assert_point([(ax + bx) * 0.5, (ay + by) * 0.5], center);
                let across = [ax - bx, ay - by];
                assert_close(across[0].hypot(across[1]), 10.0);
                assert_close(
                    across[0] * unit_direction[0] + across[1] * unit_direction[1],
                    0.0,
                );
            }
        }
    }

    #[test]
    fn rectangle_stroke_covers_even_edges_and_corners_exactly_once() {
        let mut draw = Draw2d::default();
        draw.stroke_rectangle(10.0, 12.0, 32.0, 20.0, 3.0, Color::BLACK);
        let mut vertices = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut vertices);

        assert_eq!(vertices.len(), 24);
        let triangles: Vec<_> = vertices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| [0, 1, 2].map(|i| logical_point(&triangle[i], VIEWPORT)))
            .collect();
        for x in 9..=42 {
            for y in 11..=32 {
                // Offset the samples so they avoid the triangle edges.
                let point = [x as f32 + 0.317, y as f32 + 0.437];
                let coverage = triangles
                    .iter()
                    .filter(|&&[a, b, c]| {
                        let edges = [[a, b, point], [b, c, point], [c, a, point]];
                        let areas = edges.map(signed_area_twice);
                        areas.into_iter().all(|area| area > 0.0)
                            || areas.into_iter().all(|area| area < 0.0)
                    })
                    .count();
                let in_outer = (10..42).contains(&x) && (12..32).contains(&y);
                let in_hole = (13..39).contains(&x) && (15..29).contains(&y);
                assert_eq!(coverage, usize::from(in_outer && !in_hole), "at {point:?}");
            }
        }
    }

    #[test]
    fn mixed_old_and_new_shapes_preserve_order_and_alpha() {
        let mut draw = Draw2d::default();
        let colors = [0.125, 0.25, 0.375, 0.5, 0.625, 0.75]
            .map(|alpha| Color::rgba(0.125, 0.5, 0.75, alpha));
        draw.fill_rectangle(10.0, 10.0, 30.0, 30.0, colors[0]);
        draw.fill_circle(20.0, 20.0, 15.0, colors[1]);
        draw.draw_line([14.0, 18.0], [36.0, 27.0], 4.0, colors[2]);
        draw.stroke_rectangle(12.0, 12.0, 26.0, 26.0, 3.0, colors[3]);
        draw.stroke_circle(20.0, 20.0, 13.0, 3.0, colors[4]);
        draw.fill_triangle([16.0, 16.0], [24.0, 36.0], [32.0, 16.0], colors[5]);
        let mut vertices = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut vertices);

        let counts = [
            6,
            circle_segment_count(15.0) * 3,
            6,
            24,
            circle_segment_count(13.0) * 6,
            3,
        ];
        let mut remaining = vertices.as_slice();
        for (count, color) in counts.into_iter().zip(colors) {
            let (shape, rest) = remaining.split_at(count);
            assert!(
                shape
                    .iter()
                    .all(|vertex| vertex.color == color.components())
            );
            remaining = rest;
        }
        assert!(remaining.is_empty());
    }

    #[test]
    fn invalid_and_unrepresentable_shapes_are_ignored() {
        let mut draw = Draw2d::default();
        draw.fill_circle(f32::NAN, 12.0, 10.0, Color::BLACK);
        draw.fill_circle(12.0, 12.0, 0.0, Color::BLACK);
        draw.fill_circle(12.0, 12.0, f32::INFINITY, Color::BLACK);
        draw.fill_circle(f32::MAX, 12.0, f32::MAX, Color::BLACK);
        draw.stroke_circle(12.0, 12.0, -10.0, 2.0, Color::BLACK);
        draw.stroke_circle(12.0, 12.0, 10.0, f32::NAN, Color::BLACK);
        draw.stroke_circle(12.0, 12.0, 10.0, -2.0, Color::BLACK);
        draw.stroke_rectangle(12.0, 12.0, 0.0, 20.0, 2.0, Color::BLACK);
        draw.stroke_rectangle(12.0, 12.0, 20.0, f32::NAN, 2.0, Color::BLACK);
        draw.stroke_rectangle(12.0, 12.0, 20.0, 20.0, 0.0, Color::BLACK);
        draw.draw_line([3.0, 4.0], [3.0, 4.0], 5.0, Color::BLACK);
        draw.draw_line([3.0, f32::INFINITY], [5.0, 4.0], 5.0, Color::BLACK);
        draw.draw_line([3.0, 4.0], [5.0, 4.0], -5.0, Color::BLACK);
        draw.draw_line([f32::MAX, 0.0], [f32::MAX, 10.0], f32::MAX, Color::BLACK);
        let mut vertices = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut vertices);
        assert!(vertices.is_empty());

        draw.draw_line([-f32::MAX, 10.0], [f32::MAX, 10.0], 5.0, Color::BLACK);
        draw.generate_vertices(VIEWPORT, &mut vertices);
        assert_eq!(vertices.len(), 6);
        assert!(
            vertices
                .iter()
                .all(|vertex| vertex.position.into_iter().all(f32::is_finite))
        );
    }

    #[test]
    fn failed_projection_rolls_back_the_entire_shape_without_consuming_commands() {
        let mut draw = Draw2d::default();
        let color = Color::rgba(1.0, 0.0, 0.0, 1.0);
        draw.fill_rectangle(0.1, 0.1, 0.4, 0.4, Color::BLACK);
        draw.fill_circle(-f32::MAX / 4.0, 0.0, f32::MAX / 3.0, color);
        draw.draw_line([0.1, 0.1], [0.9, 0.9], 0.2, Color::BLACK);
        let mut vertices = Vec::new();

        draw.generate_vertices((1.0, 1.0), &mut vertices);
        assert_eq!(vertices.len(), 12);
        assert!(
            vertices
                .iter()
                .all(|vertex| vertex.color == Color::BLACK.components())
        );

        draw.generate_vertices((4.0, 4.0), &mut vertices);
        assert_eq!(vertices.len(), 12 + MAX_CIRCLE_SEGMENTS * 3);
        assert_eq!(vertices[6].color, color.components());
    }

    #[test]
    fn resizing_reprojects_retained_primitives_without_distorting_logical_geometry() {
        let mut draw = Draw2d::default();
        draw.begin_frame(VIEWPORT);
        draw.fill_circle(50.0, 40.0, 16.0, Color::BLACK);
        draw.stroke_circle(40.0, 30.0, 12.0, 2.0, Color::BLACK);
        draw.stroke_rectangle(15.0, 45.0, 34.0, 25.0, 4.0, Color::BLACK);
        draw.draw_line([40.0, 44.0], [50.0, 58.0], 6.0, Color::BLACK);
        let mut original = Vec::new();
        draw.generate_vertices(VIEWPORT, &mut original);

        let resized_viewport = (180.0, 65.0);
        let mut resized = Vec::new();
        draw.generate_vertices(resized_viewport, &mut resized);
        assert_eq!(resized.len(), original.len());
        assert_ne!(resized[0].position, original[0].position);
        for (before, after) in original.iter().zip(&resized) {
            assert_point(
                logical_point(after, resized_viewport),
                logical_point(before, VIEWPORT),
            );
        }
        assert_eq!(draw.viewport_size(), VIEWPORT);
    }
}
