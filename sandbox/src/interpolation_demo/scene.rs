use std::error::Error;

use gamorama5000_engine::physics::runtime::RuntimeError;

use super::*;

// The floor extends down to -13.9 m. This center-space boundary leaves
// clearance below it and ample room inside the engine's numerical domain.
const OUT_OF_PLAY_Y: f64 = -24.0;
const EXTRA: usize = 2;

#[derive(Clone, Copy)]
pub(super) struct SceneConfig {
    pub hz: u32,
    pub restitution: f64,
    pub history: bool,
}

impl Default for SceneConfig {
    fn default() -> Self {
        Self {
            hz: 30,
            restitution: 0.65,
            history: true,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub entity: Entity,
    pub body: BodyId,
    pub half_extents: [f32; 2],
    pub color: Color,
}

pub(super) struct Scene {
    pub runtime: PhysicsRuntime2d,
    pub probe: (Entity, BodyId),
    floor: Shape,
    pub rectangles: [Option<Shape>; 3],
}

impl Scene {
    pub(super) fn new(config: SceneConfig) -> Result<Self, Box<dyn Error>> {
        let mut runtime = PhysicsRuntime2d::new(
            StepConfig2d {
                frequency_hz: config.hz,
                ..StepConfig2d::default()
            },
            PresentationScale2d::new(UNITS).unwrap(),
            4,
        )?;
        runtime.set_pose_history_enabled(config.history)?;
        runtime.set_contact_tracking(true);
        let probe = runtime.spawn_bound(
            actor(
                START,
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [PROBE_SPEED, 0.0],
                        angular: 2.0,
                    },
                },
            ),
            None,
        )?;
        let floor = add_box(
            &mut runtime,
            config,
            actor([10.0, -13.6], BodyMode2d::Static),
            [9.6, 0.30],
            grid(),
        )?;
        let first = add_box(
            &mut runtime,
            config,
            falling_box([10.0, -9.5], 2.25),
            [0.55, 0.45],
            Color::rgba(0.18, 0.82, 0.74, 1.0),
        )?;
        let second = add_box(
            &mut runtime,
            config,
            falling_box([14.0, -9.0], -1.9),
            [0.65, 0.40],
            Color::rgba(0.77, 0.49, 0.91, 1.0),
        )?;
        Ok(Self {
            runtime,
            probe,
            floor,
            rectangles: [Some(first), Some(second), None],
        })
    }

    pub(super) fn shapes(&self) -> impl Iterator<Item = &Shape> {
        std::iter::once(&self.floor).chain(self.rectangles.iter().flatten())
    }

    #[cfg(any(test, feature = "profiling"))]
    pub(super) fn extra_present(&self) -> bool {
        self.rectangles[EXTRA].is_some()
    }

    pub(super) fn toggle_extra(&mut self, config: SceneConfig) -> Result<(), RuntimeError> {
        let slot = &mut self.rectangles[EXTRA];
        if let Some(shape) = *slot {
            self.runtime.despawn(shape.entity)?;
            *slot = None;
        } else {
            *slot = Some(add_box(
                &mut self.runtime,
                config,
                falling_box([7.0, -7.5], 3.5),
                [0.46; 2],
                gold(),
            )?);
        }
        Ok(())
    }

    pub(super) fn remove_escaped(&mut self, escaped: &mut u64) -> Result<(), RuntimeError> {
        for slot in &mut self.rectangles {
            let Some(shape) = *slot else { continue };
            let pose = self
                .runtime
                .physics()
                .body(shape.body)
                .map_err(RuntimeError::Physics)?
                .pose;
            if pose.position[1] < OUT_OF_PLAY_Y {
                self.runtime.despawn(shape.entity)?;
                *slot = None;
                *escaped = escaped.saturating_add(1);
            }
        }
        Ok(())
    }
}

fn actor(position: [f64; 2], mode: BodyMode2d) -> BodyDesc2d {
    BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    }
}

fn add_box(
    runtime: &mut PhysicsRuntime2d,
    config: SceneConfig,
    body: BodyDesc2d,
    half_extents: [f64; 2],
    color: Color,
) -> Result<Shape, RuntimeError> {
    let mut collider = ColliderDesc2d::new(Shape2d::Box { half_extents });
    collider.material.restitution = config.restitution;
    let (entity, body) = runtime.spawn_bound(body, Some(collider))?;
    Ok(Shape {
        entity,
        body,
        half_extents: half_extents.map(|v| (v * UNITS) as f32),
        color,
    })
}

fn falling_box(position: [f64; 2], angular: f64) -> BodyDesc2d {
    actor(
        position,
        BodyMode2d::Dynamic {
            velocity: Velocity2d {
                linear: [0.0; 2],
                angular,
            },
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 0.3,
            },
        },
    )
}
