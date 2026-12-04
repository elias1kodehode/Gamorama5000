// Appended to the unchanged 011F.3 fixture module in disposable exports.
pub(super) const GENERAL: &[(&str, u32)] = &[
    ("wide", 120),
    ("tall", 120),
    ("heavy", 120),
    ("fast_spin", 120),
    ("inclined", 120),
    ("weak_gravity", 120),
    ("diagonal_gravity", 120),
    ("driven_force", 120),
    ("moving_support", 30),
    ("marginal_pulse", 30),
    ("fast_pulse", 30),
];

impl Fixture {
    fn populate_general(&mut self, name: &str, e: f64) {
        let (extent, mass, angle, spin) = match name {
            "wide" => ([1.05, 0.32], 1.0, 0.0, 2.25),
            "tall" => ([0.35, 0.80], 1.0, 0.0, 2.25),
            "heavy" => ([0.55, 0.45], 4.0, 0.0, 2.25),
            "fast_spin" => ([0.55, 0.45], 1.0, 0.0, 5.5),
            "inclined" => ([0.55, 0.45], 1.0, 0.23, 2.25),
            "marginal_pulse" | "fast_pulse" => ([0.50, 0.50], 1.0, 0.0, 0.0),
            _ => ([0.55, 0.45], 1.0, 0.0, 2.25),
        };
        let ground = rectangle(98.0, 0.30);
        if name == "moving_support" {
            let id = self.spawn(
                [0.0, -0.30],
                0.0,
                BodyMode2d::Kinematic {
                    velocity: velocity(0.15, 0.0, 0.0),
                },
            );
            self.shape(id, ground, 0.6, e);
            self.kinematic.push(id);
        } else {
            self.fixed([0.0, -0.30], 0.0, ground, 0.6, e);
        }
        let y = if name.ends_with("_pulse") { 0.499 } else { 3.8 };
        self.dynamic(
            [0.0, y],
            angle,
            rectangle(extent[0], extent[1]),
            mass,
            velocity(0.0, 0.0, spin),
            [0.6, e],
        );
        self.floor_right = Some(98.0);
        if name == "driven_force" {
            self.world
                .set_force(
                    self.dynamic[0],
                    crate::physics::Force2d {
                        linear: [0.25, -0.55],
                        torque: 0.08,
                    },
                )
                .unwrap();
        }
    }

    pub fn general_input(&mut self, name: &str, attempt: u64) {
        if !name.ends_with("_pulse") {
            return;
        }
        let force = match attempt {
            10 if name == "marginal_pulse" => crate::physics::Force2d {
                linear: [0.0, -15.0],
                torque: 11.2,
            },
            10 => crate::physics::Force2d {
                linear: [0.0, -15.0],
                torque: 22.4,
            },
            11 => crate::physics::Force2d::default(),
            _ => return,
        };
        self.world.set_force(self.dynamic[0], force).unwrap();
    }
}
