use gamorama5000_engine::physics::ccd::CcdAdvancement2d;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError, PhysicsWorld2d,
    Pose2d, Shape2d, StepConfig2d, Velocity2d,
};

pub const SCENES: &[&str] = &[
    "stacks", "small", "pile", "mixed", "floor", "moving", "ccd", "sensors", "rotors",
];

pub struct Scene {
    pub world: PhysicsWorld2d,
    reset: Vec<(BodyId, Pose2d, Velocity2d)>,
}

impl Scene {
    pub fn prepare_tick(&mut self) -> Result<(), PhysicsError> {
        for &(body, pose, velocity) in &self.reset {
            self.world.teleport(body, pose)?;
            self.world.set_velocity(body, velocity)?;
        }
        Ok(())
    }

    pub fn new(
        name: &str,
        count: usize,
        height: usize,
        hz: u32,
        iterations: usize,
    ) -> Result<Self, PhysicsError> {
        let ccd = matches!(name, "ccd" | "sensors" | "rotors");
        let mut scene = Self {
            world: PhysicsWorld2d::with_step_config(StepConfig2d {
                frequency_hz: hz,
                gravity: if ccd { [0.; 2] } else { [0., -9.81] },
                velocity_iterations: iterations,
                ..Default::default()
            })?,
            reset: Vec::new(),
        };
        if ccd {
            let mut config = scene.world.ccd_config();
            config.advancement = CcdAdvancement2d::CausalGroups;
            scene.world.set_ccd_config(config)?;
            if name == "rotors" {
                scene.rotors(count)?;
            } else {
                scene.lanes(count, hz, name == "sensors")?;
            }
        } else {
            scene.stacks(name, count, height)?;
        }
        Ok(scene)
    }

    fn stacks(&mut self, name: &str, count: usize, height: usize) -> Result<(), PhysicsError> {
        let separated = height.max(1);
        let columns = match name {
            "pile" => count.isqrt().max(1),
            "mixed" => count.div_ceil(3),
            "small" => count,
            _ => count.div_ceil(separated),
        };
        if name != "stacks" {
            let mode = if name == "moving" {
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [0.45, 0.],
                        angular: 0.,
                    },
                }
            } else {
                BodyMode2d::Static
            };
            let width = columns as f64 * 2.3 + 4.;
            let tiles = (width / 170.).ceil() as usize;
            let tile = width / tiles as f64;
            for i in 0..tiles {
                let x = -width * 0.5 + tile * (i as f64 + 0.5);
                self.add([x, -0.5], 0., [tile * 0.5, 0.5], mode, [0.65, 0.05])?;
            }
        }
        for i in 0..count {
            let (col, row, pitch) = match name {
                "pile" => (i % columns, i / columns, 0.985),
                "small" => (i, 0, 2.3),
                "mixed" if i < count / 2 => (0, i, 2.3),
                "mixed" => (1 + (i - count / 2) / 2, (i - count / 2) % 2, 2.3),
                _ => (i / separated, i % separated, 2.3),
            };
            let x = (col as f64 - (columns.saturating_sub(1)) as f64 * 0.5) * pitch;
            if name == "stacks" && row == 0 {
                self.add([x, -0.5], 0., [1.05, 0.5], BodyMode2d::Static, [0.65, 0.05])?;
            }
            self.add(
                [
                    x,
                    0.497 + row as f64 * if name == "pile" { 0.989 } else { 0.998 },
                ],
                0.,
                if name == "pile" && i % 3 == 1 {
                    [0.5, 0.]
                } else {
                    [0.5, 0.5]
                },
                dynamic(
                    [0., 0.],
                    if name == "pile" {
                        0.8 + (i % 5) as f64 * 0.1
                    } else {
                        1.
                    },
                ),
                [
                    if i % 5 == 0 { 0.36 } else { 0.57 },
                    if i % 7 == 0 { 0.6 } else { 0. },
                ],
            )?;
        }
        Ok(())
    }

    fn lanes(&mut self, count: usize, hz: u32, sensors: bool) -> Result<(), PhysicsError> {
        let count = count.max(1);
        for first in (0..count).step_by(100) {
            let lanes = (count - first).min(100);
            let y = (first as f64 + (lanes - 1) as f64 * 0.5 - (count - 1) as f64 * 0.5) * 1.42;
            let half = lanes as f64 * 0.71;
            self.add([0., y], 0., [0.18, half], BodyMode2d::Static, [0., 1.])?;
            if sensors {
                let id = self.add([-1.2, y], 0., [0.12, half], BodyMode2d::Static, [0., 0.])?;
                let collider = self.world.body(id)?.collider.unwrap();
                let mut desc = self.world.collider(collider)?.desc;
                desc.sensor = true;
                self.world.edit_collider(collider, desc)?;
                self.world.set_sensor_continuous(collider, true)?;
            }
        }
        let speed = 4.8 * f64::from(hz);
        for i in 0..count {
            let y = (i as f64 - (count - 1) as f64 * 0.5) * 1.42;
            let id = self.add(
                [-2.8, y],
                0.,
                [0.22, 0.],
                dynamic([speed, 0.], 1.),
                [0., 1.],
            )?;
            self.world.set_body_ccd(id, true)?;
            let state = self.world.body(id)?;
            self.reset.push((id, state.pose, state.velocity));
        }
        Ok(())
    }

    fn rotors(&mut self, count: usize) -> Result<(), PhysicsError> {
        let cols = count.isqrt().max(1);
        for i in 0..count {
            let x = (i % cols) as f64 * 5.2;
            let y = (i / cols) as f64 * 5.2;
            let rotor = self.add(
                [x, y],
                0.,
                [1.65, 0.04],
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [0.; 2],
                        angular: 80.,
                    },
                },
                [0., 0.75],
            )?;
            let ball = self.add(
                [x + 0.8, y + 0.9],
                0.,
                [0.13, 0.],
                dynamic([0.; 2], 1.),
                [0., 0.75],
            )?;
            self.world.set_body_ccd(ball, true)?;
            for id in [rotor, ball] {
                let b = self.world.body(id)?;
                self.reset.push((id, b.pose, b.velocity));
            }
        }
        Ok(())
    }

    fn add(
        &mut self,
        position: [f64; 2],
        angle: f64,
        half: [f64; 2],
        mode: BodyMode2d,
        [friction, restitution]: [f64; 2],
    ) -> Result<BodyId, PhysicsError> {
        let id = self.world.create_body(BodyDesc2d {
            pose: Pose2d { position, angle },
            mode,
        })?;
        let mut desc = ColliderDesc2d::new(if half[1] == 0. {
            Shape2d::Circle { radius: half[0] }
        } else {
            Shape2d::Box { half_extents: half }
        });
        desc.material.friction = friction;
        desc.material.restitution = restitution;
        self.world.attach_collider(id, desc)?;
        Ok(id)
    }
}

fn dynamic(linear: [f64; 2], mass: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear,
            angular: 0.,
        },
        mass: MassProperties2d {
            mass,
            bare_inertia: mass * 0.18,
        },
    }
}
