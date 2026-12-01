use std::error::Error;
use std::time::Duration;

use gamorama5000_engine::Camera2d;
use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::physics::query::{QueryFilter, RayIntersection, RayMode, SpatialQuery};
use gamorama5000_engine::physics::runtime::{PhysicsRuntime2d, PresentationScale2d, UpdateReport};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, BodyState2d, ColliderDesc2d, ColliderState2d,
    MassProperties2d, Material2d, PhysicsError, Pose2d, Shape2d, StepConfig2d, StepReport,
    Velocity2d,
};

pub(super) type LabResult<T> = Result<T, Box<dyn Error>>;
pub(super) const LIMIT: usize = 1024;
pub(super) const BATCH: usize = 10;
pub(super) const GRAVITY: [[f64; 2]; 5] =
    [[0.0, -9.81], [0.0; 2], [0.0, -3.0], [0.0, 9.81], [5.0, 0.0]];
pub(super) const VELOCITY_SWEEPS: [usize; 4] = [8, 4, 12, 16];
pub(super) const POSITION_SWEEPS: [usize; 4] = [3, 0, 1, 2];
const SIZES: [f64; 3] = [0.45, 0.25, 0.75];
const MASSES: [f64; 3] = [1.0, 0.5, 3.0];
const MATERIALS: [Material2d; 3] = [
    Material2d {
        friction: 0.60,
        restitution: 0.15,
    },
    Material2d {
        friction: 0.20,
        restitution: 0.85,
    },
    Material2d {
        friction: 1.20,
        restitution: 0.0,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Circle,
    Box,
    Move,
    Impulse,
    Ray,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Preset {
    #[default]
    Mixed,
    Empty,
    Stacks,
    Contacts100,
    Separated100,
    Separated1000,
}

impl Preset {
    pub const ALL: [Self; 6] = [
        Self::Mixed,
        Self::Empty,
        Self::Stacks,
        Self::Contacts100,
        Self::Separated100,
        Self::Separated1000,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Mixed => "mixed",
            Self::Empty => "empty",
            Self::Stacks => "stacks",
            Self::Contacts100 => "contacts100",
            Self::Separated100 => "separated100",
            Self::Separated1000 => "separated1000",
        }
    }
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Spawn {
    pub size: usize,
    pub material: usize,
    pub mass: usize,
}

impl Spawn {
    pub fn settings(self) -> (f64, Material2d, f64) {
        (
            SIZES[self.size],
            MATERIALS[self.material],
            MASSES[self.mass],
        )
    }
    pub fn size_next(&mut self) {
        self.size = (self.size + 1) % SIZES.len();
    }
    pub fn material_next(&mut self) {
        self.material = (self.material + 1) % MATERIALS.len();
    }
    pub fn mass_next(&mut self) {
        self.mass = (self.mass + 1) % MASSES.len();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Gesture {
    Move { body: BodyId, offset: [f64; 2] },
    Aim(BodyId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RayResult {
    Hit(RayIntersection),
    Miss,
    Rejected,
}

#[derive(Clone, Copy)]
pub(super) struct RayView {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub result: RayResult,
}

#[derive(Default)]
pub(super) struct Stats {
    pub events: [u64; 4],
    pub steps: u8,
    pub discarded: u64,
    pub failed: u64,
    pub unexecuted: u64,
    pub last_step: Option<StepReport>,
    pub physics: Duration,
    pub integration: Duration,
    pub query_sync: Duration,
    pub query_traversal: Duration,
    pub query_bytes: usize,
}

pub(super) struct Lab {
    pub runtime: PhysicsRuntime2d,
    pub preset: Preset,
    pub half: [f64; 2],
    pub tool: Tool,
    pub spawn: Spawn,
    pub selected: Option<BodyId>,
    pub gesture: Option<Gesture>,
    pub ray: Option<RayView>,
    pub overlays: u8,
    pub gravity: usize,
    pub velocity: usize,
    pub position: usize,
    pub stats: Stats,
    pub fault: Option<String>,
}

impl Lab {
    pub fn new(preset: Preset) -> LabResult<Self> {
        let (half, scale, gravity) = match preset {
            Preset::Separated1000 => ([24.0, 15.0], 19.0, 1),
            Preset::Separated100 => ([10.5, 6.0], 48.0, 1),
            _ => ([10.5, 6.0], 48.0, 0),
        };
        let config = StepConfig2d {
            gravity: GRAVITY[gravity],
            ..StepConfig2d::default()
        };
        let mut runtime =
            PhysicsRuntime2d::new(config, PresentationScale2d::new(scale).unwrap(), 4)?;
        runtime.set_contact_tracking(true);
        let mut lab = Self {
            runtime,
            preset,
            half,
            tool: Tool::Circle,
            spawn: Spawn::default(),
            selected: None,
            gesture: None,
            ray: None,
            overlays: 1,
            gravity,
            velocity: 0,
            position: 0,
            stats: Stats::default(),
            fault: None,
        };
        lab.populate()?;
        Ok(lab)
    }

    pub fn reset(&mut self, preset: Preset) -> LabResult<()> {
        let mut next = Self::new(preset)?;
        next.runtime.set_paused(self.runtime.is_paused());
        next.tool = self.tool;
        next.spawn = self.spawn;
        next.overlays = self.overlays;
        *self = next;
        Ok(())
    }

    fn populate(&mut self) -> LabResult<()> {
        let [w, h] = self.half;
        let box_ = |half_extents| Shape2d::Box { half_extents };
        for sign in [-1.0, 1.0] {
            self.fixed([0.0, sign * h], box_([w, 0.25]), false)?;
            self.fixed([sign * w, 0.0], box_([0.25, h]), false)?;
        }
        self.fixed([-4.0, -0.7], box_([1.55, 0.4]), true)?;
        match self.preset {
            Preset::Mixed => {
                for (p, shape, angle) in [
                    ([-4.0, 2.5], Shape2d::Circle { radius: 0.65 }, 0.0),
                    ([-6.5, 3.7], Shape2d::Circle { radius: 0.45 }, 0.0),
                    ([2.5, 3.1], box_([0.57, 0.42]), 0.3),
                    ([5.6, 2.5], box_([0.48; 2]), -0.2),
                ] {
                    self.add_dynamic(
                        p,
                        shape,
                        angle,
                        Spawn {
                            material: 1,
                            ..Spawn::default()
                        },
                        Velocity2d {
                            linear: [0.0; 2],
                            angular: 0.7,
                        },
                    )?;
                }
            }
            Preset::Empty => {}
            Preset::Stacks => {
                self.stack(-2.5, 5, 0.46)?;
                self.stack(2.5, 10, 0.46)?;
            }
            Preset::Contacts100 => {
                for column in 0..20 {
                    self.stack((f64::from(column) - 9.5) * 0.96, 5, 0.40)?;
                }
            }
            Preset::Separated100 | Preset::Separated1000 => {
                let (columns, rows, pitch) = if self.preset == Preset::Separated100 {
                    (10, 10, 1.04)
                } else {
                    (40, 25, 1.1)
                };
                for row in 0..rows {
                    for column in 0..columns {
                        let x = (f64::from(column) - f64::from(columns - 1) * 0.5) * pitch;
                        let y = (f64::from(row) - f64::from(rows - 1) * 0.5) * pitch;
                        self.add_dynamic(
                            [x, y],
                            Shape2d::Circle { radius: 0.24 },
                            0.0,
                            Spawn::default(),
                            Velocity2d::default(),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn stack(&mut self, x: f64, count: u32, half: f64) -> LabResult<()> {
        for row in 0..count {
            let y = -self.half[1] + 0.25 + half - 0.001 + f64::from(row) * (2.0 * half - 0.001);
            self.add_dynamic(
                [x, y],
                Shape2d::Box {
                    half_extents: [half; 2],
                },
                0.0,
                Spawn::default(),
                Velocity2d::default(),
            )?;
        }
        Ok(())
    }

    fn fixed(&mut self, position: [f64; 2], shape: Shape2d, sensor: bool) -> LabResult<()> {
        let mut collider = ColliderDesc2d::new(shape);
        collider.sensor = sensor;
        self.runtime.spawn_bound(
            BodyDesc2d {
                pose: Pose2d {
                    position,
                    angle: 0.0,
                },
                mode: BodyMode2d::Static,
            },
            Some(collider),
        )?;
        Ok(())
    }

    fn admit(&self, p: [f64; 2], amount: usize) -> LabResult<()> {
        if amount > LIMIT.saturating_sub(self.runtime.physics().body_count()) {
            return Err("laboratory body limit is 1024".into());
        }
        if !p
            .into_iter()
            .zip(self.half)
            .all(|(v, limit)| v.is_finite() && v.abs() < limit)
        {
            return Err("place object centers inside the arena".into());
        }
        Ok(())
    }

    fn add_dynamic(
        &mut self,
        position: [f64; 2],
        shape: Shape2d,
        angle: f64,
        spawn: Spawn,
        velocity: Velocity2d,
    ) -> LabResult<BodyId> {
        self.admit(position, 1)?;
        let (_, material, mass) = spawn.settings();
        let mut collider = ColliderDesc2d::new(shape);
        collider.material = material;
        let (_, body) = self.runtime.spawn_bound(
            BodyDesc2d {
                pose: Pose2d { position, angle },
                mode: BodyMode2d::Dynamic {
                    velocity,
                    mass: MassProperties2d {
                        mass,
                        bare_inertia: mass,
                    },
                },
            },
            Some(collider),
        )?;
        Ok(body)
    }

    pub fn spawn_at(&mut self, position: [f64; 2], is_box: bool) -> LabResult<BodyId> {
        let (size, _, _) = self.spawn.settings();
        let shape = if is_box {
            Shape2d::Box {
                half_extents: [size, size * 0.78],
            }
        } else {
            Shape2d::Circle { radius: size }
        };
        self.add_dynamic(position, shape, 0.0, self.spawn, Velocity2d::default())
    }

    pub fn batch_at(&mut self, position: [f64; 2]) -> LabResult<usize> {
        let (size, _, _) = self.spawn.settings();
        let pitch = 2.0 * size + 0.18;
        let points = std::array::from_fn::<_, BATCH, _>(|i| {
            [
                position[0] + ((i % 5) as f64 - 2.0) * pitch,
                position[1] + ((i / 5) as f64 - 0.5) * pitch,
            ]
        });
        for &p in &points {
            self.admit(p, BATCH)?;
        }
        for (i, p) in points.into_iter().enumerate() {
            if let Err(error) = self.spawn_at(p, false) {
                return Err(format!("batch stopped after {i}/{BATCH}: {error}").into());
            }
        }
        Ok(BATCH)
    }

    pub fn live_object(&self, id: BodyId) -> LabResult<(BodyState2d, ColliderState2d)> {
        let state = self.runtime.physics().body(id)?;
        if state.kind != BodyKind::Dynamic || self.runtime.entity_for(id).is_none() {
            return Err("expected a live bound dynamic body".into());
        }
        let collider = self
            .runtime
            .physics()
            .collider(state.collider.ok_or("body no longer has a collider")?)?;
        if collider.desc.sensor {
            return Err("sensor excluded from manipulation".into());
        }
        Ok((state, collider))
    }

    pub fn prune_selection(&mut self) {
        if self
            .selected
            .is_some_and(|id| self.live_object(id).is_err())
        {
            self.selected = None;
            self.gesture = None;
        }
    }

    pub fn select(&mut self, position: [f64; 2]) -> Result<Option<BodyId>, PhysicsError> {
        let found = self.runtime.query(
            SpatialQuery::Point(position),
            QueryFilter {
                include_sensors: false,
                body_kind: Some(BodyKind::Dynamic),
                ..QueryFilter::default()
            },
        )?;
        self.selected = found.hits.first().map(|hit| hit.body);
        self.prune_selection();
        Ok(self.selected)
    }

    pub fn destroy_selected(&mut self) -> LabResult<bool> {
        self.prune_selection();
        let Some(id) = self.selected else {
            return Ok(false);
        };
        let entity = self
            .runtime
            .entity_for(id)
            .ok_or("selection has no live entity")?;
        self.runtime.despawn(entity)?;
        self.selected = None;
        self.gesture = None;
        Ok(true)
    }

    pub fn reposition(&mut self, body: BodyId, position: [f64; 2]) -> LabResult<()> {
        let (state, _) = self.live_object(body)?;
        if !position
            .into_iter()
            .zip(self.half)
            .all(|(v, h)| v.is_finite() && v.abs() < h)
        {
            return Err("reposition target must remain inside arena".into());
        }
        self.runtime.teleport(
            body,
            Pose2d {
                position,
                angle: state.pose.angle,
            },
        )?;
        Ok(())
    }

    pub fn impulse(&mut self, body: BodyId, target: [f64; 2]) -> LabResult<[f64; 2]> {
        let (state, _) = self.live_object(body)?;
        let impulse = aim_impulse(state.pose.position, target)?;
        let mass = state.mass.expect("dynamic mass").mass;
        let mut velocity = state.velocity;
        for (v, j) in velocity.linear.iter_mut().zip(impulse) {
            *v += j / mass;
        }
        self.runtime.inputs().set_velocity(body, velocity)?;
        Ok(impulse)
    }

    pub fn ray_to(&mut self, to: [f64; 2]) -> Result<RayView, PhysicsError> {
        let from = [-self.half[0] + 1.0, self.half[1] - 1.0];
        let query = SpatialQuery::Segment {
            from,
            to,
            mode: RayMode::Closest,
        };
        let filter = QueryFilter::default();
        #[cfg(feature = "profiling")]
        let result = self.runtime.query_profiled(query, filter).map(|(hits, t)| {
            self.stats.query_sync += t.synchronization;
            self.stats.query_traversal += t.traversal_and_geometry;
            hits
        });
        #[cfg(not(feature = "profiling"))]
        let result = self.runtime.query(query, filter);
        let found = match result {
            Ok(found) => found,
            Err(error) => {
                self.ray = Some(RayView {
                    from,
                    to,
                    result: RayResult::Rejected,
                });
                return Err(error);
            }
        };
        self.stats.query_bytes = found.stats.reserved_result_bytes;
        let result = found
            .hits
            .first()
            .and_then(|hit| hit.ray)
            .map_or(RayResult::Miss, RayResult::Hit);
        Ok(RayView { from, to, result })
    }

    pub fn tick(&mut self, elapsed: Duration, manual: bool) -> LabResult<()> {
        self.stats.query_sync = Duration::ZERO;
        self.stats.query_traversal = Duration::ZERO;
        #[cfg(feature = "profiling")]
        let report = {
            let (report, times) = self.runtime.update_profiled(elapsed, manual, |_| Ok(()))?;
            self.stats.physics = times.physics;
            self.stats.integration = times.total.saturating_sub(times.physics);
            report
        };
        #[cfg(not(feature = "profiling"))]
        let report = self.runtime.update(elapsed, manual, |_| Ok(()))?;
        self.record(&report);
        if let Some(error) = report.failure {
            return Err(error.into());
        }
        Ok(())
    }

    fn record(&mut self, report: &UpdateReport) {
        self.stats.steps = report.schedule.completed;
        self.stats.discarded += report.schedule.discarded;
        self.stats.failed += u64::from(report.schedule.failed);
        self.stats.unexecuted += u64::from(report.schedule.unexecuted);
        self.stats.last_step = report.last_step.or(self.stats.last_step);
        if report.event_batches != 0 {
            for batch in self.runtime.contact_batches() {
                for event in batch.events {
                    let i = match event.transition {
                        ContactTransition::PhysicalBegin => 0,
                        ContactTransition::PhysicalEnd => 1,
                        ContactTransition::SensorEnter => 2,
                        ContactTransition::SensorExit => 3,
                    };
                    self.stats.events[i] += 1;
                }
            }
        }
    }

    pub fn fault(&mut self, error: String) {
        self.runtime.set_paused(true);
        self.gesture = None;
        self.fault = Some(error);
    }
}

pub(super) fn mouse_world(
    camera: Camera2d,
    viewport: (f32, f32),
    logical: (f64, f64),
    scale: PresentationScale2d,
) -> Option<[f64; 2]> {
    let (x, y) = logical;
    if !(x >= 0.0 && y >= 0.0 && x < f64::from(viewport.0) && y < f64::from(viewport.1)) {
        return None;
    }
    let [x, y] = camera.screen_to_world([x, y], viewport)?;
    let scale = scale.length(1.0);
    Some([x / scale, -y / scale])
}

pub(super) fn aim_impulse(origin: [f64; 2], target: [f64; 2]) -> LabResult<[f64; 2]> {
    let [x, y] = [target[0] - origin[0], target[1] - origin[1]];
    let len = x.hypot(y);
    if !len.is_finite() {
        return Err("impulse aim must be finite".into());
    }
    if len == 0.0 {
        return Ok([0.0; 2]);
    }
    let magnitude = (2.5 * len).min(20.0);
    Ok([x / len * magnitude, y / len * magnitude])
}
