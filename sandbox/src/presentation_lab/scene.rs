use gamorama5000_engine::ecs::Entity;
use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::physics::query::{QueryFilter, SpatialQuery};
use gamorama5000_engine::physics::runtime::{
    PhysicsRuntime2d, PresentationScale2d, RuntimeError, TickFailure, UpdateReport,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError,
    Pose2d, Shape2d, StepConfig2d, Velocity2d,
};
use std::time::Duration;

pub(super) const HZ: u32 = 60;
pub(super) const UNITS: f64 = 40.0;
pub(super) const MAX_DYNAMIC: usize = 48;
const FIXED: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Circle,
    Crate,
    Floor,
    Wall,
    Platform,
}

impl Shape {
    pub(super) fn dimensions(self) -> [f32; 2] {
        match self {
            Self::Circle => [0.46, 0.46],
            Self::Crate => [0.58, 0.38],
            Self::Floor => [9.2, 0.30],
            Self::Wall => [0.24, 2.1],
            Self::Platform => [1.45, 0.19],
        }
    }

    fn collider(self) -> ColliderDesc2d {
        let [x, y] = self.dimensions().map(f64::from);
        let mut collider = ColliderDesc2d::new(if self == Self::Circle {
            Shape2d::Circle { radius: x }
        } else {
            Shape2d::Box {
                half_extents: [x, y],
            }
        });
        collider.material.restitution = 0.42;
        collider.material.friction = 0.55;
        collider
    }
}

#[derive(Clone, Copy)]
pub(super) struct Actor {
    pub entity: Entity,
    pub id: BodyId,
    pub shape: Shape,
}

#[derive(Debug)]
pub(super) enum Failure {
    Runtime(RuntimeError),
    Tick { attempted: u128, error: TickFailure },
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runtime(error) => write!(f, "Runtime {error}"),
            Self::Tick { attempted, error } => write!(f, "Tick {attempted}  {error}"),
        }
    }
}

pub(super) struct Scene {
    pub runtime: PhysicsRuntime2d,
    pub actors: Vec<Actor>,
    pub selected: Option<BodyId>,
    pub collision_begins: u64,
    pub escaped: u64,
    pub last_points: usize,
    pub failure: Option<Failure>,
    #[cfg(feature = "profiling")]
    pub timings: Option<gamorama5000_engine::physics::runtime::UpdateTimings>,
    serial: usize,
}

impl Scene {
    pub(super) fn new(population: usize) -> Result<Self, Box<dyn std::error::Error>> {
        let mut runtime = PhysicsRuntime2d::new(
            StepConfig2d {
                frequency_hz: HZ,
                ..StepConfig2d::default()
            },
            PresentationScale2d::new(UNITS).unwrap(),
            4,
        )?;
        runtime.reserve_bindings(MAX_DYNAMIC + FIXED)?;
        runtime.set_pose_history_enabled(true)?;
        runtime.set_contact_tracking(true);
        let mut scene = Self {
            runtime,
            actors: Vec::with_capacity(MAX_DYNAMIC + FIXED),
            selected: None,
            collision_begins: 0,
            escaped: 0,
            last_points: 0,
            failure: None,
            #[cfg(feature = "profiling")]
            timings: None,
            serial: 0,
        };
        scene.add(Shape::Floor, [0.0, -4.8], BodyMode2d::Static)?;
        for x in [-9.0, 9.0] {
            scene.add(Shape::Wall, [x, -2.4], BodyMode2d::Static)?;
        }
        scene.add(
            Shape::Platform,
            [0.0, -1.6],
            BodyMode2d::Kinematic {
                velocity: Velocity2d {
                    linear: [2.4, 0.0],
                    angular: 0.0,
                },
            },
        )?;
        for index in 0..population {
            let shape = if index.is_multiple_of(2) {
                Shape::Circle
            } else {
                Shape::Crate
            };
            let x = -7.0 + (index % 8) as f64 * 2.0;
            let y = -2.9 + (index / 8) as f64 * 1.45;
            let actor = scene.add(
                shape,
                [x, y],
                dynamic(if index.is_multiple_of(2) { 0.0 } else { 0.9 }),
            )?;
            if index == 0 {
                scene.selected = Some(actor.id);
            }
        }
        Ok(scene)
    }

    fn add(
        &mut self,
        shape: Shape,
        position: [f64; 2],
        mode: BodyMode2d,
    ) -> Result<Actor, RuntimeError> {
        let (entity, id) = self.runtime.spawn_bound(
            BodyDesc2d {
                pose: Pose2d {
                    position,
                    angle: 0.0,
                },
                mode,
            },
            Some(shape.collider()),
        )?;
        let actor = Actor { entity, id, shape };
        self.actors.push(actor);
        Ok(actor)
    }

    pub(super) fn dynamic_count(&self) -> usize {
        self.actors.len() - FIXED
    }

    pub(super) fn selected_actor(&self) -> Option<Actor> {
        let id = self.selected?;
        self.actors.iter().find(|actor| actor.id == id).copied()
    }

    pub(super) fn pick(&mut self, world: [f64; 2]) -> Result<(), PhysicsError> {
        let hits = self.runtime.query(
            SpatialQuery::Point(physics_point(world)),
            QueryFilter {
                include_sensors: false,
                body_kind: Some(BodyKind::Dynamic),
                ..QueryFilter::default()
            },
        )?;
        self.selected = hits.hits.first().map(|hit| hit.body);
        Ok(())
    }

    pub(super) fn spawn(&mut self, shape: Shape) -> Result<(), RuntimeError> {
        if self.dynamic_count() < MAX_DYNAMIC {
            let index = self.serial % 8;
            let p = [-7.0 + index as f64 * 2.0, 5.1];
            let actor = self.add(shape, p, dynamic(0.6))?;
            self.selected = Some(actor.id);
            self.serial = (index + 1) % 8;
        }
        Ok(())
    }

    pub(super) fn remove_selected(&mut self) -> Result<(), RuntimeError> {
        if let Some(index) = self.actors.iter().position(|a| self.selected == Some(a.id)) {
            self.remove(index)?;
        }
        Ok(())
    }

    fn remove(&mut self, index: usize) -> Result<(), RuntimeError> {
        let actor = self.actors[index];
        self.runtime.despawn(actor.entity)?;
        self.actors.swap_remove(index);
        if self.selected == Some(actor.id) {
            self.selected = None;
        }
        Ok(())
    }

    fn cull(&mut self) -> Result<(), RuntimeError> {
        for index in (FIXED..self.actors.len()).rev() {
            let body = self
                .runtime
                .physics()
                .body(self.actors[index].id)
                .map_err(RuntimeError::Physics)?;
            let [x, y] = body.pose.position;
            if x.abs() > 16.0 || !(-10.0..=14.0).contains(&y) {
                self.remove(index)?;
                self.escaped = self.escaped.saturating_add(1);
            }
        }
        Ok(())
    }

    pub(super) fn teleport(&mut self) -> Result<(), PhysicsError> {
        if let Some(id) = self.selected {
            self.runtime.teleport(
                id,
                Pose2d {
                    position: [0.0, 4.8],
                    angle: 0.0,
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn impulse(&mut self) -> Result<(), PhysicsError> {
        if let Some(id) = self.selected {
            let state = self.runtime.physics().body(id)?;
            let mass = state.mass.expect("only dynamic actors are selectable").mass;
            let mut velocity = state.velocity;
            // Bound the input impulse and decline another while already moving up quickly.
            if velocity.linear[1] < 8.0 {
                velocity.linear[1] += 3.4 / mass;
                self.runtime.inputs().set_velocity(id, velocity)?;
            }
        }
        Ok(())
    }

    pub(super) fn advance(&mut self, elapsed: Duration, manual: bool, profile: bool) -> u8 {
        if self.failure.is_some() {
            return 0;
        }
        match self.advance_inner(elapsed, manual, profile) {
            Ok(completed) => completed,
            Err(error) => {
                self.failure = Some(Failure::Runtime(error));
                0
            }
        }
    }

    fn advance_inner(
        &mut self,
        elapsed: Duration,
        manual: bool,
        profile: bool,
    ) -> Result<u8, RuntimeError> {
        self.cull()?;
        let platform = self.actors[3].id;
        let drive = |tick: &mut gamorama5000_engine::physics::runtime::TickInputs<'_>| {
            let state = tick.body(platform)?;
            let x = state.pose.position[0];
            let vx = state.velocity.linear[0];
            if x * vx > 0.0 && x.abs() >= 4.7 {
                tick.set_velocity(
                    platform,
                    Velocity2d {
                        linear: [-vx, 0.0],
                        angular: 0.0,
                    },
                )?;
            }
            Ok(())
        };
        #[cfg(feature = "profiling")]
        let report = if profile {
            let (report, timings) = self.runtime.update_profiled(elapsed, manual, drive)?;
            self.timings = Some(timings);
            report
        } else {
            self.runtime.update(elapsed, manual, drive)?
        };
        #[cfg(not(feature = "profiling"))]
        let report = {
            let _ = profile;
            self.runtime.update(elapsed, manual, drive)?
        };
        let completed = report.schedule.completed;
        self.observe(report);
        if self.failure.is_none() {
            self.cull()?;
        }
        Ok(completed)
    }

    fn observe(&mut self, report: UpdateReport) {
        if let Some(last) = report.last_step {
            self.last_points = last.prepared_points;
        }
        if report.event_batches != 0 {
            let begins = self
                .runtime
                .contact_batches()
                .flat_map(|b| b.events)
                .filter(|e| e.transition == ContactTransition::PhysicalBegin)
                .count();
            self.collision_begins = self.collision_begins.saturating_add(begins as u64);
        }
        if let Some(error) = report.failure {
            self.failure = Some(Failure::Tick {
                attempted: u128::from(self.runtime.physics().completed_ticks()) + 1,
                error,
            });
        }
    }
}

fn dynamic(angular: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: [0.0; 2],
            angular,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 0.3,
        },
    }
}

pub(super) fn physics_point([x, y]: [f64; 2]) -> [f64; 2] {
    [x / UNITS, -y / UNITS]
}
