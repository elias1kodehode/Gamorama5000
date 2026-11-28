use gamorama5000_engine::{Camera2d, Color, Draw2d, Transform2d};

use crate::config::{Config, Motion, Radius, Workload};

pub(crate) const WIDTH: u32 = 1280;
pub(crate) const HEIGHT: u32 = 720;

const COLORS: [[f32; 3]; 5] = [
    [0.08, 0.37, 0.75],
    [0.90, 0.55, 0.06],
    [0.40, 0.15, 0.60],
    [0.06, 0.65, 0.45],
    [0.85, 0.20, 0.35],
];

#[derive(Debug, PartialEq)]
pub(crate) struct Scene {
    shapes: Vec<Shape>,
    motion: Motion,
    workload: Workload,
    radius: Radius,
    transformed: bool,
}

impl Scene {
    pub(crate) fn new(config: &Config) -> Self {
        let mut rng = Random(config.seed);
        let count = if config.workload == Workload::Empty {
            0
        } else {
            config.count
        };
        let shapes = (0..count)
            .map(|index| Shape::new(config, index, &mut rng))
            .collect();

        Self {
            shapes,
            motion: config.motion,
            workload: config.workload,
            radius: config.radius,
            transformed: config.transformed,
        }
    }

    pub(crate) fn submit(&self, draw: &mut Draw2d, step: u64) {
        if self.transformed {
            draw.set_camera(Camera2d::new([640.0, 360.0], 0.06, 1.2).unwrap());
            let transforms = [
                Transform2d::new([12.0, 8.0], 0.12, 1.1).unwrap(),
                Transform2d::new([-8.0, 4.0], -0.09, 0.95).unwrap(),
            ];
            for (shape, transform) in self.shapes.iter().zip(transforms.into_iter().cycle()) {
                draw.set_transform(transform);
                shape.submit(draw, self.motion, step);
            }
            // Draw a fixed screen-space mark in the same batch for native measurements.
            draw.clear_camera();
            draw.reset_transform();
            draw.stroke_rectangle(20.0, 20.0, 22.0, 22.0, 2.0, Color::rgba(1.0, 1.0, 1.0, 1.0));
            return;
        }
        for shape in &self.shapes {
            shape.submit(draw, self.motion, step);
        }
    }

    pub(crate) fn description(&self) -> String {
        let ((radius_min, radius_max), (thickness_min, thickness_max)) = circle_ranges(self.radius);
        let circles = format!("circle radii {radius_min} to {radius_max} px");
        let rings = format!("ring strokes {thickness_min} to {thickness_max} px");
        let shapes = match self.workload {
            Workload::Empty => return format!("No shapes in a {WIDTH} x {HEIGHT} logical viewport."),
            Workload::Rectangles => "Opaque filled rectangles, 12 to 42 x 8 to 30 px".to_owned(),
            Workload::Circles => format!("Opaque filled circles, {circles}"),
            Workload::Rings => format!("Opaque ring outlines, {circles}, {rings}"),
            Workload::Lines => {
                "Opaque lines with endpoint deltas of 22 to 64 px right and -40 to 40 px down, 4 to 10 px thick".to_owned()
            }
            Workload::Mixed => format!(
                "Cycle of opaque filled rectangles (12 to 42 x 8 to 30 px), circles ({circles}), rings ({rings}), lines (22 to 64 px right, -40 to 40 px down, 4 to 10 px thick), filled triangles (18 to 40 x 14 to 34 px), and rectangle outlines (18 to 48 x 15 to 34 px, 2 to 4 px thick)"
            ),
            Workload::Overdraw => {
                "Translucent rectangles, 384 to 448 x 256 to 320 px, opacity 0.12 to 0.32, overlapping near the viewport center".to_owned()
            }
        };
        let placement = match self.workload {
            Workload::Overdraw => "Seeded base origins span x 416 to 448 and y 200 to 232",
            _ => "Seeded base origins span x 64 to 1184 and y 64 to 646",
        };
        let motion = match self.motion {
            Motion::Static => "Static positions",
            Motion::Moving => {
                "Seeded translation phases with up to 16 px offset per axis on a 128-step cycle"
            }
        };

        format!("{shapes}. {placement}. {motion}. Nominal viewport {WIDTH} x {HEIGHT} logical px.")
    }
}

#[derive(Debug, PartialEq)]
struct Shape {
    anchor: [f32; 2],
    geometry: Geometry,
    color: Color,
    phase: u8,
}

impl Shape {
    fn new(config: &Config, index: usize, rng: &mut Random) -> Self {
        let (anchor, alpha) = if config.workload == Workload::Overdraw {
            (
                [rng.between(416.0, 448.0), rng.between(200.0, 232.0)],
                rng.between(0.12, 0.32),
            )
        } else {
            ([rng.between(64.0, 1184.0), rng.between(64.0, 646.0)], 1.0)
        };
        let [r, g, b] = COLORS[(rng.next() >> 32) as usize % COLORS.len()];
        let geometry = Geometry::new(config, index, rng);
        Self {
            anchor,
            geometry,
            color: Color::rgba(r, g, b, alpha),
            phase: (rng.next() >> 57) as u8,
        }
    }

    fn anchor_at(&self, motion: Motion, step: u64) -> [f32; 2] {
        let [x, y] = self.anchor;
        match motion {
            Motion::Static => self.anchor,
            Motion::Moving => [
                x + motion_offset(step, self.phase),
                y + motion_offset(step.wrapping_add(32), self.phase),
            ],
        }
    }

    fn submit(&self, draw: &mut Draw2d, motion: Motion, step: u64) {
        let [x, y] = self.anchor_at(motion, step);
        let color = self.color;
        match self.geometry {
            Geometry::Rectangle { width, height } => {
                draw.fill_rectangle(x, y, width, height, color)
            }
            Geometry::Circle { radius } => draw.fill_circle(x, y, radius, color),
            Geometry::Ring { radius, thickness } => {
                draw.stroke_circle(x, y, radius, thickness, color);
            }
            Geometry::Line { dx, dy, thickness } => {
                draw.draw_line([x, y], [x + dx, y + dy], thickness, color);
            }
            Geometry::Triangle { width, height } => {
                draw.fill_triangle(
                    [x, y],
                    [x + width, y],
                    [x + width * 0.25, y + height],
                    color,
                );
            }
            Geometry::RectangleOutline {
                width,
                height,
                thickness,
            } => {
                draw.stroke_rectangle(x, y, width, height, thickness, color);
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Geometry {
    Rectangle {
        width: f32,
        height: f32,
    },
    Circle {
        radius: f32,
    },
    Ring {
        radius: f32,
        thickness: f32,
    },
    Line {
        dx: f32,
        dy: f32,
        thickness: f32,
    },
    Triangle {
        width: f32,
        height: f32,
    },
    RectangleOutline {
        width: f32,
        height: f32,
        thickness: f32,
    },
}

impl Geometry {
    fn new(config: &Config, index: usize, rng: &mut Random) -> Self {
        let ((radius_min, radius_max), (thickness_min, thickness_max)) =
            circle_ranges(config.radius);
        match (config.workload, index % 6) {
            (Workload::Rectangles, _) | (Workload::Mixed, 0) => Self::Rectangle {
                width: rng.between(12.0, 42.0),
                height: rng.between(8.0, 30.0),
            },
            (Workload::Circles, _) | (Workload::Mixed, 1) => Self::Circle {
                radius: rng.between(radius_min, radius_max),
            },
            (Workload::Rings, _) | (Workload::Mixed, 2) => Self::Ring {
                radius: rng.between(radius_min, radius_max),
                thickness: rng.between(thickness_min, thickness_max),
            },
            (Workload::Lines, _) | (Workload::Mixed, 3) => Self::Line {
                dx: rng.between(22.0, 64.0),
                dy: rng.between(-40.0, 40.0),
                thickness: rng.between(4.0, 10.0),
            },
            (Workload::Mixed, 4) => Self::Triangle {
                width: rng.between(18.0, 40.0),
                height: rng.between(14.0, 34.0),
            },
            (Workload::Mixed, _) => Self::RectangleOutline {
                width: rng.between(18.0, 48.0),
                height: rng.between(15.0, 34.0),
                thickness: rng.between(2.0, 4.0),
            },
            (Workload::Overdraw, _) => Self::Rectangle {
                width: rng.between(384.0, 448.0),
                height: rng.between(256.0, 320.0),
            },
            (Workload::Empty, _) => unreachable!("the empty workload has no shapes"),
        }
    }
}

fn circle_ranges(radius: Radius) -> ((f32, f32), (f32, f32)) {
    match radius {
        Radius::Small => ((4.0, 8.0), (1.5, 3.0)),
        Radius::Medium => ((18.0, 30.0), (3.0, 6.0)),
    }
}

fn motion_offset(step: u64, phase: u8) -> f32 {
    let cycle = f32::from((step.wrapping_add(u64::from(phase)) % 128) as u8);
    16.0 - (cycle - 64.0).abs() * 0.5
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        // Advance a seeded 64-bit linear congruential generator with wrapping arithmetic.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        let unit = (self.next() >> 40) as f32 / 16_777_216.0;
        low + (high - low) * unit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_geometry_is_repeatable_by_seed() {
        let config = Config {
            count: 12,
            ..Config::default()
        };
        let scene = Scene::new(&config);
        assert_eq!(scene, Scene::new(&config));

        let alternate_seed = Config { seed: 0, ..config };
        assert_ne!(scene, Scene::new(&alternate_seed));
    }

    #[test]
    fn generates_one_primitive_per_shape_and_cycles_mixed_geometry() {
        for workload in Workload::ALL {
            let config = Config {
                workload,
                count: 12,
                ..Config::default()
            };
            let scene = Scene::new(&config);
            assert_eq!(
                scene.shapes.len(),
                if workload == Workload::Empty { 0 } else { 12 }
            );
        }

        let scene = Scene::new(&Config {
            count: 12,
            ..Config::default()
        });
        let first_cycle = &scene.shapes[..6];
        assert!(matches!(
            first_cycle[0].geometry,
            Geometry::Rectangle { .. }
        ));
        assert!(matches!(first_cycle[1].geometry, Geometry::Circle { .. }));
        assert!(matches!(first_cycle[2].geometry, Geometry::Ring { .. }));
        assert!(matches!(first_cycle[3].geometry, Geometry::Line { .. }));
        assert!(matches!(first_cycle[4].geometry, Geometry::Triangle { .. }));
        assert!(matches!(
            first_cycle[5].geometry,
            Geometry::RectangleOutline { .. }
        ));
        for (first, second) in first_cycle.iter().zip(&scene.shapes[6..]) {
            assert_eq!(
                std::mem::discriminant(&first.geometry),
                std::mem::discriminant(&second.geometry)
            );
        }
    }

    #[test]
    fn keeps_motion_bounded_and_periodic() {
        let config = Config {
            count: 1,
            motion: Motion::Moving,
            ..Config::default()
        };
        let scene = Scene::new(&config);
        let shape = &scene.shapes[0];
        assert_eq!(shape.anchor_at(Motion::Static, 0), shape.anchor);
        assert_eq!(shape.anchor_at(Motion::Static, 32), shape.anchor);
        assert_ne!(
            shape.anchor_at(Motion::Moving, 0),
            shape.anchor_at(Motion::Moving, 32)
        );
        assert_eq!(
            shape.anchor_at(Motion::Moving, 3),
            shape.anchor_at(Motion::Moving, 131)
        );
        for step in 0..128 {
            let [x, y] = shape.anchor_at(Motion::Moving, step);
            assert!((x - shape.anchor[0]).abs() <= 16.0);
            assert!((y - shape.anchor[1]).abs() <= 16.0);
        }
    }

    #[test]
    fn radius_variants_generate_valid_distinct_strokes() {
        for variant in [Radius::Small, Radius::Medium] {
            let config = Config {
                workload: Workload::Rings,
                radius: variant,
                count: 32,
                ..Config::default()
            };
            let ((radius_min, radius_max), (thickness_min, thickness_max)) = circle_ranges(variant);
            for shape in Scene::new(&config).shapes {
                let Geometry::Ring { radius, thickness } = shape.geometry else {
                    panic!("ring workload must generate rings");
                };
                assert!((radius_min..=radius_max).contains(&radius));
                assert!((thickness_min..=thickness_max).contains(&thickness));
                assert!(thickness < radius);
            }
        }
    }
}
