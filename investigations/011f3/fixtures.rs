use crate::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsWorld2d, Pose2d,
    Shape2d, StepConfig2d, Velocity2d,
};

pub(super) const SHORT: &[(&str, u32)] = &[
    ("flat_drop", 12),
    ("rotated_drop", 15),
    ("corner", 12),
    ("rocking", 40),
    ("supported_corner", 20),
    ("reentry", 15),
    ("spin_slide", 20),
    ("mirror", 20),
    ("circle_floor", 12),
    ("circle_wall", 2),
    ("circle_oblique", 12),
    ("circle_pair", 3),
    ("circle_repeat", 45),
    ("threshold_below", 1),
    ("threshold_exact", 1),
    ("threshold_above", 1),
    ("box_stack", 12),
    ("mixed_stack", 15),
    ("unequal", 15),
    ("friction_slide", 12),
    ("incline", 15),
    ("box_impact", 8),
    ("kinematic_support", 10),
    ("small_gravity_corner", 2),
];

pub(super) const PERF: &[&str] = &["perf_single", "perf_two", "perf_mixed", "perf_stack"];

pub(super) struct Fixture {
    pub world: PhysicsWorld2d,
    pub dynamic: Vec<BodyId>,
    pub fixed: Vec<BodyId>,
    pub kinematic: Vec<BodyId>,
    probe: Option<BodyId>,
    pub floor_right: Option<f64>,
    pub gravity: [f64; 2],
}

fn rectangle(hx: f64, hy: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [hx, hy],
    }
}
fn circle(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}
fn velocity(x: f64, y: f64, angle: f64) -> Velocity2d {
    Velocity2d {
        linear: [x, y],
        angular: angle,
    }
}

impl Fixture {
    pub fn new(name: &str, hz: u32, e: f64, iterations: usize) -> Self {
        let gravity = match name {
            "circle_wall" | "circle_pair" | "threshold_below" | "threshold_exact"
            | "threshold_above" | "box_impact" => [0.0; 2],
            _ => [0.0, -9.81],
        };
        let mut f = Self {
            world: PhysicsWorld2d::with_step_config(StepConfig2d {
                gravity,
                frequency_hz: hz,
                velocity_iterations: iterations,
                ..StepConfig2d::default()
            })
            .unwrap(),
            dynamic: Vec::new(),
            fixed: Vec::new(),
            kinematic: Vec::new(),
            probe: None,
            floor_right: None,
            gravity,
        };
        f.populate(name, e);
        f
    }

    fn spawn(&mut self, position: [f64; 2], angle: f64, mode: BodyMode2d) -> BodyId {
        self.world
            .create_body(BodyDesc2d {
                pose: Pose2d { position, angle },
                mode,
            })
            .unwrap()
    }

    fn shape(&mut self, body: BodyId, shape: Shape2d, friction: f64, restitution: f64) {
        let mut desc = ColliderDesc2d::new(shape);
        desc.material.friction = friction;
        desc.material.restitution = restitution;
        self.world.attach_collider(body, desc).unwrap();
    }

    fn fixed(&mut self, p: [f64; 2], angle: f64, shape: Shape2d, friction: f64, e: f64) {
        let id = self.spawn(p, angle, BodyMode2d::Static);
        self.shape(id, shape, friction, e);
        self.fixed.push(id);
    }

    fn dynamic(
        &mut self,
        p: [f64; 2],
        angle: f64,
        shape: Shape2d,
        mass: f64,
        v: Velocity2d,
        material: [f64; 2],
    ) {
        let id = self.spawn(
            p,
            angle,
            BodyMode2d::Dynamic {
                velocity: v,
                mass: MassProperties2d {
                    mass,
                    bare_inertia: 0.3,
                },
            },
        );
        self.shape(id, shape, material[0], material[1]);
        self.dynamic.push(id);
    }

    fn populate(&mut self, name: &str, e: f64) {
        let zero = Velocity2d::default();
        if matches!(name, "finite" | "extended") || name.starts_with("perturb_") {
            let probe = self.spawn(
                [2.0, -5.5],
                0.0,
                BodyMode2d::Kinematic {
                    velocity: velocity(6.0, 0.0, 2.0),
                },
            );
            self.probe = Some(probe);
            self.kinematic.push(probe);
            let hx = if name == "finite" { 9.6 } else { 100.0 };
            self.floor_right = Some(10.0 + hx);
            self.fixed([10.0, -13.6], 0.0, rectangle(hx, 0.30), 0.6, e);
            self.dynamic(
                [10.0, -9.5],
                0.0,
                rectangle(0.55, 0.45),
                1.0,
                velocity(0.0, 0.0, 2.25),
                [0.6, e],
            );
            self.dynamic(
                [14.0, -9.0],
                0.0,
                rectangle(0.65, 0.40),
                1.0,
                velocity(0.0, 0.0, -1.9),
                [0.6, e],
            );
            if let Some(delta) = name.strip_prefix("perturb_") {
                let delta: f64 = delta.parse().unwrap();
                self.world
                    .teleport(
                        self.dynamic[0],
                        Pose2d {
                            position: [10.0, -9.5],
                            angle: delta * 0.0005,
                        },
                    )
                    .unwrap();
                self.world
                    .teleport(
                        self.dynamic[1],
                        Pose2d {
                            position: [14.0, -9.0 + delta * 0.001],
                            angle: 0.0,
                        },
                    )
                    .unwrap();
            }
            return;
        }
        if name.starts_with("perf_") {
            self.fixed([0.0, -0.4], 0.0, rectangle(98.0, 0.4), 0.6, 0.0);
            if name == "perf_stack" {
                for lane in 0..24 {
                    for y in 0..8 {
                        self.dynamic(
                            [f64::from(lane) * 3.0 - 35.0, 0.448 + f64::from(y) * 0.897],
                            0.0,
                            rectangle(0.46, 0.45),
                            1.0,
                            zero,
                            [0.6, 0.0],
                        );
                    }
                }
            } else {
                for i in 0..144 {
                    let shape = if name == "perf_single" || (name == "perf_mixed" && i % 2 == 0) {
                        circle(0.45)
                    } else {
                        rectangle(0.50, 0.45)
                    };
                    self.dynamic(
                        [f64::from(i) * 1.26 - 90.0, 0.448],
                        0.0,
                        shape,
                        1.0,
                        zero,
                        [0.6, 0.4],
                    );
                }
            }
            return;
        }
        if name.starts_with("threshold_") || name == "circle_wall" {
            self.fixed([0.3, 0.0], 0.0, rectangle(0.3, 4.0), 0.0, 0.0);
            let (x, speed) = match name {
                "threshold_below" => (-0.5, 0.99),
                "threshold_exact" => (-0.5, 1.0),
                "threshold_above" => (-0.5, 1.01),
                _ => (-2.0, 6.0),
            };
            self.dynamic(
                [x, 0.0],
                0.0,
                circle(0.5),
                1.0,
                velocity(speed, 0.0, 0.0),
                [0.0, e],
            );
            return;
        }
        if name == "circle_pair" || name == "box_impact" {
            let shape = if name == "circle_pair" {
                circle(0.5)
            } else {
                rectangle(0.5, 0.35)
            };
            self.dynamic(
                [-1.5, 0.0],
                0.0,
                shape,
                1.0,
                velocity(4.0, 0.0, 0.0),
                [0.0, e],
            );
            self.dynamic(
                [1.5, 0.0],
                0.0,
                shape,
                3.0,
                velocity(-2.0, 0.0, 0.0),
                [0.0, e],
            );
            return;
        }
        if name == "kinematic_support" {
            let platform = self.spawn(
                [0.0, -0.35],
                0.0,
                BodyMode2d::Kinematic {
                    velocity: velocity(0.30, 0.25, 0.0),
                },
            );
            self.shape(platform, rectangle(6.0, 0.35), 0.6, e);
            self.kinematic.push(platform);
        } else {
            let incline: f64 = if name == "incline" { 0.15 } else { 0.0 };
            self.fixed([0.0, -0.4], incline, rectangle(95.0, 0.4), 0.6, e);
        }
        let shape = rectangle(0.55, 0.45);
        let material = [0.6, e];
        match name {
            "flat_drop" => self.dynamic([0.0, 4.0], 0.0, shape, 1.0, zero, material),
            "rotated_drop" => self.dynamic([0.0, 4.0], 0.31, shape, 1.0, zero, material),
            "corner" => self.dynamic(
                [0.0, 0.73],
                0.36,
                shape,
                1.0,
                velocity(0.0, -4.0, 0.0),
                material,
            ),
            "rocking" => self.dynamic(
                [0.0, 0.55],
                0.28,
                shape,
                1.0,
                velocity(0.0, 0.0, -2.3),
                material,
            ),
            "supported_corner" => self.dynamic(
                [0.0, 0.452],
                0.011,
                shape,
                1.0,
                velocity(0.0, -0.2, -3.8),
                material,
            ),
            "small_gravity_corner" => self.dynamic(
                [0.0, 0.451],
                0.011,
                shape,
                1.0,
                velocity(0.0, 0.0, -1.6),
                material,
            ),
            "reentry" => self.dynamic(
                [0.0, 0.449],
                0.0,
                shape,
                1.0,
                velocity(0.0, 5.0, 0.0),
                material,
            ),
            "spin_slide" => self.dynamic(
                [0.0, 3.0],
                0.25,
                shape,
                1.0,
                velocity(2.0, 0.0, 2.0),
                material,
            ),
            "mirror" => self.dynamic(
                [0.0, 3.0],
                -0.25,
                shape,
                1.0,
                velocity(-2.0, 0.0, -2.0),
                material,
            ),
            "circle_floor" | "circle_repeat" => {
                self.dynamic([0.0, 3.5], 0.0, circle(0.5), 1.0, zero, material)
            }
            "circle_oblique" => self.dynamic(
                [0.0, 3.5],
                0.0,
                circle(0.5),
                1.0,
                velocity(3.0, -1.0, 2.0),
                material,
            ),
            "friction_slide" => self.dynamic(
                [0.0, 0.448],
                0.0,
                shape,
                1.0,
                velocity(8.0, 0.0, 0.0),
                material,
            ),
            "incline" => self.dynamic(
                [4.0, 1.8],
                0.15,
                shape,
                1.0,
                velocity(-1.0, 0.0, 0.0),
                material,
            ),
            "kinematic_support" => self.dynamic([0.0, 0.447], 0.0, shape, 1.0, zero, material),
            "box_stack" | "mixed_stack" | "unequal" => {
                let count = if name == "unequal" { 4 } else { 6 };
                let mut top = 0.0;
                for i in 0..count {
                    let (hx, hy) = if name == "mixed_stack" {
                        (0.70 - i as f64 * 0.07, 0.42 - i as f64 * 0.03)
                    } else {
                        (0.55, 0.45)
                    };
                    let mass = if name == "unequal" {
                        [5.0, 0.5, 3.5, 0.6][i]
                    } else {
                        1.0
                    };
                    self.dynamic(
                        [0.0, top + hy - 0.001],
                        0.0,
                        rectangle(hx, hy),
                        mass,
                        zero,
                        material,
                    );
                    top += 2.0 * hy - 0.001;
                }
            }
            _ => panic!("unknown fixture {name}"),
        }
    }

    pub fn tick_input(&mut self) {
        if let Some(probe) = self.probe
            && self.world.body(probe).unwrap().pose.position[0] >= 17.0
        {
            self.world
                .teleport(
                    probe,
                    Pose2d {
                        position: [2.0, -5.5],
                        angle: 0.0,
                    },
                )
                .unwrap();
        }
    }
}
