//! Optional ownership, fixed stepping and ECS presentation for 2D physics.

use std::collections::{HashMap, TryReserveError};
use std::error::Error;
use std::fmt;
use std::mem::size_of;
use std::time::{Duration, Instant};

use crate::Transform2d;
use crate::ecs::{
    CommandBuffer, Entity, EntityError, FlushReport, RegistrationError, World, WorldCreationError,
};

use super::{
    BodyId, BodyState2d, ColliderDesc2d, ColliderId, Force2d, MassProperties2d, PhysicsError,
    PhysicsQueries, PhysicsWorld2d, Pose2d, RestitutionCombine2d, StepConfig2d, StepReport,
    TaggedBodyDesc2d, Velocity2d,
};

mod history;
mod schedule;
#[cfg(test)]
mod tests;
use history::PoseHistory;
pub use history::{
    PoseHistoryError, PoseHistoryStats, PoseHistoryStatus, PoseSampler2d, PoseSampling2d,
};
pub use schedule::{FixedStepScheduler, ScheduleError, ScheduleReport};

#[derive(Debug)]
#[non_exhaustive]
pub enum RuntimeError {
    World(WorldCreationError),
    Component(RegistrationError),
    Entity(EntityError),
    Physics(PhysicsError),
    Schedule(ScheduleError),
    Reservation(TryReserveError),
    AlreadyBound,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.source() {
            Some(error) => fmt::Display::fmt(error, f),
            None => f.write_str("entity or physics body already has a binding"),
        }
    }
}

impl Error for RuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::World(e) => Some(e),
            Self::Component(e) => Some(e),
            Self::Entity(e) => Some(e),
            Self::Physics(e) => Some(e),
            Self::Schedule(e) => Some(e),
            Self::Reservation(e) => Some(e),
            Self::AlreadyBound => None,
        }
    }
}

/// Presentation units per meter. Supported scales are 10⁻⁶ through 10⁶.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresentationScale2d(f64);

impl PresentationScale2d {
    pub fn new(units_per_meter: f64) -> Option<Self> {
        (1e-6..=1e6)
            .contains(&units_per_meter)
            .then_some(Self(units_per_meter))
    }

    /// Scale a physical radius, half-extent, or other length into presentation units.
    pub fn length(self, meters: f64) -> f64 {
        self.0 * meters
    }

    fn pose(self, pose: Pose2d) -> PresentationPose2d {
        PresentationPose2d {
            position: [
                self.length(pose.position[0]),
                self.length(-pose.position[1]),
            ],
            angle: -pose.angle,
        }
    }
}

impl Default for PresentationScale2d {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresentationPose2d {
    position: [f64; 2],
    angle: f64,
}

impl PresentationPose2d {
    pub fn position(self) -> [f64; 2] {
        self.position
    }
    pub fn angle(self) -> f64 {
        self.angle
    }

    /// Shape dimensions should already be in presentation units.
    pub fn transform(self) -> Transform2d {
        Transform2d::new(self.position, self.angle, 1.0).expect("validated physics pose and scale")
    }
}

/// Engine-owned derived data. Use the registry's `presentation` method when
/// reading arbitrary entities, since low-level ECS access can copy components.
pub struct PhysicsPresentation2d(Option<PresentationPose2d>);

impl PhysicsPresentation2d {
    pub fn pose(&self) -> Option<PresentationPose2d> {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BindingStorage {
    pub live: usize,
    pub row_capacity: usize,
    pub entity_index_capacity: usize,
    pub body_index_capacity: usize,
    pub live_payload_bytes: usize,
    /// Capacity times payload size. Hash-table overhead is excluded.
    pub reserved_payload_bytes: usize,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum TickFailure {
    Input(PhysicsError),
    Step(PhysicsError),
}

impl fmt::Display for TickFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => write!(f, "fixed-tick inputs failed: {error}"),
            Self::Step(error) => write!(f, "physics step failed: {error}"),
        }
    }
}

impl Error for TickFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Input(error) | Self::Step(error) => Some(error),
        }
    }
}

/// Application policy after an engine step rejects its logical tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PhysicsRejectionPolicy2d {
    /// Keep the established scheduler behavior across updates.
    #[default]
    KeepRunning,
    /// Pause before another automatic tick is attempted. The application
    /// can inspect the failure, change inputs or configuration, and resume.
    PauseOnRejection,
}

/// Committed physics progress, independently of redraws or elapsed wall time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PhysicsProgress2d {
    /// Engine step calls in this update. Failed input callbacks are excluded.
    pub attempted: u8,
    pub committed: u8,
    pub rejected: u8,
    pub consecutive_rejections: u64,
    pub committed_ticks: u64,
    pub simulated_seconds: f64,
    /// Committed ticks that continued safely past the legacy budget.
    pub recovered: u8,
    pub paused_on_rejection: bool,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct UpdateReport {
    pub schedule: ScheduleReport,
    pub physics_progress: PhysicsProgress2d,
    /// Diagnostics for this update's last successful physics tick, if any.
    pub last_step: Option<StepReport>,
    pub failure: Option<TickFailure>,
    pub reconciled_bindings: usize,
    pub published_poses: usize,
    /// Newly delivered batches, including empty batches for tracked ticks.
    pub event_batches: u8,
    /// Newly delivered detailed batches, including empty observed ticks.
    pub detailed_contact_batches: u8,
    /// Newly delivered CCD batches, including successful ticks with no impact.
    pub ccd_impact_batches: u8,
    /// Newly delivered continuous sensor batches, including empty tracked ticks.
    pub sensor_observation_batches: u8,
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct UpdateTimings {
    pub reconcile: Duration,
    pub schedule_and_ticks: Duration,
    pub inputs: Duration,
    pub physics: Duration,
    pub event_preparation: Duration,
    pub event_publication: Duration,
    /// Capture after successful ticks and any post-schedule continuity reset.
    pub pose_history: Duration,
    pub publication: Duration,
    pub total: Duration,
}

/// Restricted gameplay access at a tick boundary. Structural mutations and
/// teleports are separate runtime operations.
pub struct TickInputs<'a>(&'a mut PhysicsWorld2d);

impl TickInputs<'_> {
    pub fn completed_ticks(&self) -> u64 {
        self.0.completed_ticks()
    }
    pub fn body(&self, id: BodyId) -> Result<BodyState2d, PhysicsError> {
        self.0.body(id)
    }
    pub fn set_velocity(&mut self, id: BodyId, velocity: Velocity2d) -> Result<(), PhysicsError> {
        self.0.set_velocity(id, velocity)
    }
    pub fn set_force(&mut self, id: BodyId, force: Force2d) -> Result<(), PhysicsError> {
        self.0.set_force(id, force)
    }
    /// Apply an immediate center-of-mass impulse in world-space N·s.
    pub fn apply_impulse(&mut self, id: BodyId, impulse: [f64; 2]) -> Result<(), PhysicsError> {
        self.0.apply_impulse(id, impulse)
    }
    /// Apply an immediate impulse in world-space N·s at a point in world meters.
    pub fn apply_impulse_at_point(
        &mut self,
        id: BodyId,
        impulse: [f64; 2],
        point: [f64; 2],
    ) -> Result<(), PhysicsError> {
        self.0.apply_impulse_at_point(id, impulse, point)
    }
    /// Apply an immediate angular impulse in N·m·s, positive counterclockwise.
    pub fn apply_angular_impulse(&mut self, id: BodyId, impulse: f64) -> Result<(), PhysicsError> {
        self.0.apply_angular_impulse(id, impulse)
    }

    /// Query the geometry that is current at this tick-input boundary.
    pub fn query_geometry(
        &mut self,
        query: super::query::GeometryQuery2d,
        filter: super::query::GeometryFilter2d,
    ) -> Result<super::query::GeometryQueryResult2d<'_>, PhysicsError> {
        self.0.query_geometry(query, filter)
    }
}

/// Owns the ECS, the physical world and the sole entity/body binding registry.
///
/// ```
/// use std::time::Duration;
/// use gamorama5000_engine::physics::{BodyDesc2d, BodyMode2d, ColliderDesc2d,
///     MassProperties2d, Pose2d, Shape2d, StepConfig2d, Velocity2d};
/// use gamorama5000_engine::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};
///
/// let mut game = PhysicsRuntime2d::new(StepConfig2d::default(), PresentationScale2d::default(), 4)?;
/// let (entity, body) = game.spawn_bound(BodyDesc2d {
///     pose: Pose2d { position: [0.0, 2.0], angle: 0.0 },
///     mode: BodyMode2d::Dynamic { velocity: Velocity2d::default(),
///         mass: MassProperties2d { mass: 1.0, bare_inertia: 1.0 } },
/// }, Some(ColliderDesc2d::new(Shape2d::Circle { radius: 0.25 })))?;
/// let report = game.update(Duration::from_millis(17), false, |_| Ok(()))?;
/// assert!(report.failure.is_none());
/// assert_eq!(report.schedule.completed, 1);
/// let shown = game.presentation(entity).unwrap();
/// assert_eq!(shown.position()[1], -game.physics().body(body)?.pose.position[1]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct PhysicsRuntime2d {
    ecs: World,
    physics: PhysicsWorld2d,
    scheduler: FixedStepScheduler,
    scale: PresentationScale2d,
    bindings: Vec<(Entity, BodyId)>,
    entities: HashMap<Entity, usize>,
    bodies: HashMap<BodyId, Entity>,
    pose_history: PoseHistory,
    rejection_policy: PhysicsRejectionPolicy2d,
    consecutive_rejections: u64,
}

impl PhysicsRuntime2d {
    /// Query against the current physics poses of this runtime.
    pub fn query_rotational_sweep(
        &mut self,
        sweep: super::query::RotationalSweep2d,
        filter: super::query::GeometryFilter2d,
    ) -> Result<super::query::AngularSweepResult2d, PhysicsError> {
        self.physics.query_rotational_sweep(sweep, filter)
    }

    /// Apply an in-place edit without replacing bound identities. Pose
    /// changes resample the affected interpolation history.
    pub fn apply_edits(
        &mut self,
        edits: &[super::PhysicsEdit2d],
        clearance: super::ClearancePolicy2d,
    ) -> Result<super::PhysicsEditReport2d, super::PhysicsEditError2d> {
        let report = self.physics.apply_edits(edits, clearance)?;
        for edit in edits {
            if let super::PhysicsEdit2d::Body(body, patch) = edit
                && patch.pose.is_some()
                && let Some(entity) = self.bodies.get(body)
                && let Some(rows) = &self.pose_history.rows
            {
                let pose = self
                    .physics
                    .body(*body)
                    .expect("committed edit has a live body")
                    .pose;
                let row = self.entities[entity];
                if rows[row].current != pose {
                    self.pose_history.seed_row(row, pose);
                }
            }
        }
        Ok(report)
    }

    pub fn new(
        config: StepConfig2d,
        scale: PresentationScale2d,
        catch_up: u8,
    ) -> Result<Self, RuntimeError> {
        Self::with_ecs(
            World::try_new().map_err(RuntimeError::World)?,
            config,
            scale,
            catch_up,
        )
    }

    pub(crate) fn with_ecs(
        mut ecs: World,
        config: StepConfig2d,
        scale: PresentationScale2d,
        catch_up: u8,
    ) -> Result<Self, RuntimeError> {
        let scheduler = FixedStepScheduler::new(config.frequency_hz, catch_up)
            .map_err(RuntimeError::Schedule)?;
        let physics = PhysicsWorld2d::with_step_config(config).map_err(RuntimeError::Physics)?;
        ecs.register::<PhysicsPresentation2d>()
            .map_err(RuntimeError::Component)?;
        Ok(Self {
            ecs,
            physics,
            scheduler,
            scale,
            bindings: Vec::new(),
            entities: HashMap::new(),
            bodies: HashMap::new(),
            pose_history: PoseHistory::default(),
            rejection_policy: PhysicsRejectionPolicy2d::default(),
            consecutive_rejections: 0,
        })
    }

    pub fn ecs(&self) -> &World {
        &self.ecs
    }
    /// Low-level edits are reconciled before the next update, or explicitly
    /// with `reconcile`. Prefer `despawn` and `flush` for immediate cleanup.
    pub fn ecs_mut(&mut self) -> &mut World {
        &mut self.ecs
    }
    pub fn physics(&self) -> &PhysicsWorld2d {
        &self.physics
    }

    pub fn set_gravity(&mut self, gravity: [f64; 2]) -> Result<(), PhysicsError> {
        self.physics.set_gravity(gravity)
    }

    /// Select the world's restitution rule for subsequent ticks.
    pub fn set_restitution_combine(&mut self, rule: RestitutionCombine2d) {
        self.physics.set_restitution_combine(rule);
    }

    pub fn set_ccd_config(&mut self, config: super::ccd::CcdConfig2d) -> Result<(), PhysicsError> {
        self.physics.set_ccd_config(config)
    }

    pub fn set_body_ccd(&mut self, body: BodyId, enabled: bool) -> Result<(), PhysicsError> {
        self.physics.set_body_ccd(body, enabled)
    }

    pub fn ccd_impact_batches(&self) -> impl Iterator<Item = super::ccd::CcdImpactBatch2d<'_>> {
        self.physics.ccd_impact_batches()
    }

    pub fn set_sensor_continuous(
        &mut self,
        collider: ColliderId,
        enabled: bool,
    ) -> Result<(), PhysicsError> {
        self.physics.set_sensor_continuous(collider, enabled)
    }

    pub fn sensor_observation_batches(
        &self,
    ) -> impl Iterator<Item = super::SensorObservationBatch2d<'_>> {
        self.physics.sensor_observation_batches()
    }

    pub fn set_solver_iterations(
        &mut self,
        velocity: usize,
        position: usize,
    ) -> Result<(), PhysicsError> {
        self.physics.set_solver_iterations(velocity, position)
    }

    pub fn set_contact_tracking(&mut self, enabled: bool) {
        self.physics.set_contact_tracking(enabled);
    }

    pub fn set_detailed_contact_tracking(&mut self, enabled: bool) {
        self.physics.set_detailed_contact_tracking(enabled);
    }

    /// Read the latest delivered observations. Use the update report to detect new batches.
    pub fn detailed_contact_batches(
        &self,
    ) -> impl Iterator<Item = super::events::DetailedContactBatch2d<'_>> {
        self.physics.detailed_contact_batches()
    }

    /// Last update with a successful tracked tick, in chronological order.
    /// Check the latest report's `event_batches` before applying consequences.
    pub fn contact_batches(&self) -> impl Iterator<Item = super::events::ContactBatch<'_>> {
        self.physics.contact_batches()
    }

    /// Access the unified, zero-allocation physics query facade over current poses.
    pub fn queries(&mut self) -> PhysicsQueries<'_> {
        self.physics.queries()
    }

    /// Query the authoritative physics world after any explicit ECS reconciliation.
    pub fn query(
        &mut self,
        query: super::query::SpatialQuery,
        filter: super::query::QueryFilter,
    ) -> Result<super::query::QueryResult<'_>, PhysicsError> {
        self.physics.query(query, filter)
    }

    /// Query current authoritative shapes after any explicit ECS reconciliation.
    pub fn query_geometry(
        &mut self,
        query: super::query::GeometryQuery2d,
        filter: super::query::GeometryFilter2d,
    ) -> Result<super::query::GeometryQueryResult2d<'_>, PhysicsError> {
        self.physics.query_geometry(query, filter)
    }

    #[cfg(feature = "profiling")]
    pub fn query_geometry_profiled(
        &mut self,
        query: super::query::GeometryQuery2d,
        filter: super::query::GeometryFilter2d,
    ) -> Result<
        (
            super::query::GeometryQueryResult2d<'_>,
            super::query::QueryTimings,
        ),
        PhysicsError,
    > {
        self.physics.query_geometry_profiled(query, filter)
    }

    #[cfg(feature = "profiling")]
    pub fn query_profiled(
        &mut self,
        query: super::query::SpatialQuery,
        filter: super::query::QueryFilter,
    ) -> Result<(super::query::QueryResult<'_>, super::query::QueryTimings), PhysicsError> {
        self.physics.query_profiled(query, filter)
    }
    pub fn scale(&self) -> PresentationScale2d {
        self.scale
    }
    pub fn is_paused(&self) -> bool {
        self.scheduler.is_paused()
    }
    pub fn set_paused(&mut self, paused: bool) {
        if self.scheduler.is_paused() != paused {
            self.scheduler.set_paused(paused);
            self.reset_pose_history();
        }
    }

    pub fn rejection_policy(&self) -> PhysicsRejectionPolicy2d {
        self.rejection_policy
    }

    pub fn set_rejection_policy(&mut self, policy: PhysicsRejectionPolicy2d) {
        self.rejection_policy = policy;
    }
    pub fn inputs(&mut self) -> TickInputs<'_> {
        TickInputs(&mut self.physics)
    }

    pub fn binding_storage(&self) -> BindingStorage {
        let row_size = size_of::<(Entity, BodyId)>();
        let entity_index_size = size_of::<(Entity, usize)>();
        let body_index_size = size_of::<(BodyId, Entity)>();
        BindingStorage {
            live: self.bindings.len(),
            row_capacity: self.bindings.capacity(),
            entity_index_capacity: self.entities.capacity(),
            body_index_capacity: self.bodies.capacity(),
            live_payload_bytes: self.bindings.len()
                * (row_size + entity_index_size + body_index_size),
            reserved_payload_bytes: self.bindings.capacity() * row_size
                + self.entities.capacity() * entity_index_size
                + self.bodies.capacity() * body_index_size,
        }
    }

    pub fn reserve_bindings(&mut self, additional: usize) -> Result<(), RuntimeError> {
        self.bindings
            .try_reserve(additional)
            .map_err(RuntimeError::Reservation)?;
        self.entities
            .try_reserve(additional)
            .map_err(RuntimeError::Reservation)?;
        self.bodies
            .try_reserve(additional)
            .map_err(RuntimeError::Reservation)
    }

    pub fn body_for(&self, entity: Entity) -> Option<BodyId> {
        let &row = self.entities.get(&entity)?;
        self.ecs.is_alive(entity).then_some(self.bindings[row].1)
    }

    pub fn entity_for(&self, body: BodyId) -> Option<Entity> {
        let &entity = self.bodies.get(&body)?;
        self.ecs.is_alive(entity).then_some(entity)
    }

    pub fn presentation(&self, entity: Entity) -> Option<PresentationPose2d> {
        self.body_for(entity)?;
        self.ecs
            .get::<PhysicsPresentation2d>(entity)
            .ok()
            .flatten()?
            .pose()
    }

    pub fn create_body(
        &mut self,
        desc: impl Into<TaggedBodyDesc2d>,
    ) -> Result<BodyId, PhysicsError> {
        self.physics.create_body(desc)
    }

    pub fn body_user_data(&self, body: BodyId) -> Result<u64, PhysicsError> {
        self.physics.body_user_data(body)
    }

    pub fn set_body_user_data(&mut self, body: BodyId, user_data: u64) -> Result<(), PhysicsError> {
        self.physics.set_body_user_data(body, user_data)
    }

    pub fn collider_user_data(&self, collider: ColliderId) -> Result<u64, PhysicsError> {
        self.physics.collider_user_data(collider)
    }

    pub fn set_collider_user_data(
        &mut self,
        collider: ColliderId,
        user_data: u64,
    ) -> Result<(), PhysicsError> {
        self.physics.set_collider_user_data(collider, user_data)
    }

    pub fn attach_collider(
        &mut self,
        body: BodyId,
        desc: ColliderDesc2d,
    ) -> Result<ColliderId, PhysicsError> {
        self.physics.attach_collider(body, desc)
    }

    /// Detach the collider while preserving its body and ownership binding.
    pub fn detach_collider(&mut self, collider: ColliderId) -> Result<(), PhysicsError> {
        self.physics.destroy_collider(collider)
    }

    /// Update dynamic mass and bare inertia through the authoritative world.
    pub fn set_mass(&mut self, body: BodyId, mass: MassProperties2d) -> Result<(), PhysicsError> {
        self.physics.set_mass(body, mass)
    }

    /// Replace validated shape, material, sensor and filter properties together.
    pub fn edit_collider(
        &mut self,
        collider: ColliderId,
        desc: ColliderDesc2d,
    ) -> Result<(), PhysicsError> {
        self.physics.edit_collider(collider, desc)
    }

    /// Explicit physics edit. The next update republishes the pose even if no tick runs.
    pub fn teleport(&mut self, body: BodyId, pose: Pose2d) -> Result<(), PhysicsError> {
        self.physics.teleport(body, pose)?;
        if self.pose_history.rows.is_some()
            && let Some(entity) = self.bodies.get(&body)
        {
            self.pose_history.seed_row(self.entities[entity], pose);
        }
        Ok(())
    }

    pub fn bind(&mut self, entity: Entity, body: BodyId) -> Result<(), RuntimeError> {
        let pose = self.physics.body(body).map_err(RuntimeError::Physics)?.pose;
        self.ecs
            .register::<PhysicsPresentation2d>()
            .map_err(RuntimeError::Component)?;
        self.ecs
            .get::<PhysicsPresentation2d>(entity)
            .map_err(RuntimeError::Entity)?;
        if self.entities.contains_key(&entity) || self.bodies.contains_key(&body) {
            return Err(RuntimeError::AlreadyBound);
        }
        self.reserve_bindings(1)?;
        self.ecs
            .insert(entity, PhysicsPresentation2d(Some(self.scale.pose(pose))))
            .map_err(RuntimeError::Entity)?;
        self.add_binding(entity, body, pose);
        Ok(())
    }

    /// Create an entity, body and optional collider together. A returned error
    /// preserves preexisting live objects. Register and add gameplay components separately.
    pub fn spawn_bound(
        &mut self,
        desc: impl Into<TaggedBodyDesc2d>,
        collider: Option<ColliderDesc2d>,
    ) -> Result<(Entity, BodyId), RuntimeError> {
        let tagged = desc.into();
        let pose = tagged.desc.pose;
        self.reserve_bindings(1)?;
        self.ecs
            .register::<PhysicsPresentation2d>()
            .map_err(RuntimeError::Component)?;
        let body = self
            .physics
            .create_body(tagged)
            .map_err(RuntimeError::Physics)?;
        let result = (|| {
            if let Some(collider) = collider {
                self.physics
                    .attach_collider(body, collider)
                    .map_err(RuntimeError::Physics)?;
            }
            let entity = self
                .ecs
                .spawn((PhysicsPresentation2d(Some(self.scale.pose(pose))),))
                .map_err(RuntimeError::Entity)?;
            self.add_binding(entity, body, pose);
            Ok((entity, body))
        })();
        if result.is_err() {
            self.physics
                .destroy_body(body)
                .expect("new body has valid ownership");
        }
        result
    }

    /// Remove ownership and keep the body alive. Clear any existing derived pose.
    pub fn unbind(&mut self, entity: Entity) -> Option<BodyId> {
        if !self.ecs.is_alive(entity) {
            return None;
        }
        let &row = self.entities.get(&entity)?;
        Some(self.release_binding(entity, row))
    }

    fn release_binding(&mut self, entity: Entity, row: usize) -> BodyId {
        let body = self.remove_binding(row);
        if let Ok(Some(presentation)) = self.ecs.get_mut::<PhysicsPresentation2d>(entity) {
            presentation.0 = None;
        }
        body
    }

    /// Destroy the body and its collider. The bound entity survives.
    pub fn destroy_body(&mut self, body: BodyId) -> Result<(), PhysicsError> {
        self.physics.destroy_body(body)?;
        if let Some(&entity) = self.bodies.get(&body) {
            self.release_binding(entity, self.entities[&entity]);
        }
        Ok(())
    }

    /// Despawn an ECS entity and destroy any body it owns.
    pub fn despawn(&mut self, entity: Entity) -> Result<(), RuntimeError> {
        self.ecs.despawn(entity).map_err(RuntimeError::Entity)?;
        if let Some(&row) = self.entities.get(&entity) {
            let body = self.bindings[row].1;
            self.physics
                .destroy_body(body)
                .map_err(RuntimeError::Physics)?;
            self.remove_binding(row);
        }
        Ok(())
    }

    /// Commit deferred ECS commands and reconcile their lifecycle effects.
    pub fn flush(&mut self, commands: &mut CommandBuffer) -> Result<FlushReport, RuntimeError> {
        let result = commands
            .flush(&mut self.ecs)
            .map_err(RuntimeError::Reservation);
        self.reconcile()?;
        result
    }

    /// Resolve low-level despawns and prepare engine-owned presentation slots.
    /// Earlier cleanups remain committed if a later repair fails.
    pub fn reconcile(&mut self) -> Result<usize, RuntimeError> {
        let mut count = 0;
        let mut row = 0;
        while let Some(&(entity, body)) = self.bindings.get(row) {
            if !self.ecs.is_alive(entity) {
                self.physics
                    .destroy_body(body)
                    .map_err(RuntimeError::Physics)?;
                self.remove_binding(row);
                count += 1;
                continue;
            }
            if self
                .ecs
                .get::<PhysicsPresentation2d>(entity)
                .map_err(RuntimeError::Entity)?
                .is_none()
            {
                let pose = self.physics.body(body).map_err(RuntimeError::Physics)?.pose;
                self.ecs
                    .insert(entity, PhysicsPresentation2d(Some(self.scale.pose(pose))))
                    .map_err(RuntimeError::Entity)?;
            }
            row += 1;
        }
        Ok(count)
    }

    /// Run scheduled ticks and publish the latest committed poses. A tick
    /// failure is returned inside the report alongside any completed work.
    pub fn update(
        &mut self,
        elapsed: Duration,
        manual: bool,
        before_tick: impl FnMut(&mut TickInputs<'_>) -> Result<(), PhysicsError>,
    ) -> Result<UpdateReport, RuntimeError> {
        self.update_internal(elapsed, manual, before_tick, false, None)
            .map(|(report, _)| report)
    }

    /// Use the supplied geometry workers during this update. Scheduling,
    /// inputs, the solver and observation publication stay on the caller.
    pub fn update_with_geometry(
        &mut self,
        elapsed: Duration,
        manual: bool,
        geometry: &mut super::ccd::GeometryExecutor2d,
        before_tick: impl FnMut(&mut TickInputs<'_>) -> Result<(), PhysicsError>,
    ) -> Result<UpdateReport, RuntimeError> {
        self.update_internal(
            elapsed,
            manual,
            before_tick,
            false,
            Some(super::simulation::execution::ActiveExecution::geometry_only(geometry)),
        )
        .map(|(report, _)| report)
    }

    /// Run scheduled ticks with explicit angular geometry and velocity solver modes.
    pub fn update_with_executor(
        &mut self,
        elapsed: Duration,
        manual: bool,
        executor: &mut super::PhysicsExecutor2d,
        before_tick: impl FnMut(&mut TickInputs<'_>) -> Result<(), PhysicsError>,
    ) -> Result<UpdateReport, RuntimeError> {
        self.update_internal(elapsed, manual, before_tick, false, Some(executor.active()))
            .map(|(report, _)| report)
    }

    #[cfg(feature = "profiling")]
    pub fn update_profiled(
        &mut self,
        elapsed: Duration,
        manual: bool,
        before_tick: impl FnMut(&mut TickInputs<'_>) -> Result<(), PhysicsError>,
    ) -> Result<(UpdateReport, UpdateTimings), RuntimeError> {
        self.update_internal(elapsed, manual, before_tick, true, None)
    }

    fn update_internal(
        &mut self,
        elapsed: Duration,
        manual: bool,
        mut before_tick: impl FnMut(&mut TickInputs<'_>) -> Result<(), PhysicsError>,
        profile: bool,
        mut execution: Option<super::simulation::execution::ActiveExecution<'_>>,
    ) -> Result<(UpdateReport, UpdateTimings), RuntimeError> {
        let start = profile.then(Instant::now);
        let reconciled_bindings = self.reconcile()?;
        let mut timings = UpdateTimings {
            reconcile: measured(start),
            ..UpdateTimings::default()
        };
        let mut last_step = None;
        let mut recovered = 0;
        let phase = profile.then(Instant::now);
        let (schedule, failure) = self
            .scheduler
            .execute(elapsed, manual, || {
                let stage = profile.then(Instant::now);
                let inputs = before_tick(&mut TickInputs(&mut self.physics));
                timings.inputs += measured(stage);
                inputs.map_err(TickFailure::Input)?;
                let stage = profile.then(Instant::now);
                let step = self.physics.step_for_update(
                    last_step.is_some(),
                    profile,
                    execution
                        .as_mut()
                        .map(super::simulation::execution::ActiveExecution::reborrow),
                );
                timings.physics += measured(stage);
                let (step, step_times) = step.map_err(TickFailure::Step)?;
                recovered += u8::from(step.ccd.advances_after_global_budget > 0);
                timings.event_preparation += step_times.event_preparation;
                timings.event_publication += step_times.event_publication;
                if self.pose_history.rows.is_some() {
                    let stage = profile.then(Instant::now);
                    self.pose_history.capture(&self.physics, &self.bindings);
                    timings.pose_history += measured(stage);
                }
                last_step = Some(step);
                Ok(())
            })
            .map_err(RuntimeError::Schedule)?;
        timings.schedule_and_ticks = measured(phase);
        let rejected = u8::from(matches!(failure, Some(TickFailure::Step(_))));
        if schedule.completed != 0 {
            self.consecutive_rejections = 0;
        }
        self.consecutive_rejections = self
            .consecutive_rejections
            .saturating_add(u64::from(rejected));
        let paused_on_rejection = rejected != 0
            && self.rejection_policy == PhysicsRejectionPolicy2d::PauseOnRejection
            && !self.scheduler.is_paused();
        if paused_on_rejection {
            self.scheduler.set_paused(true);
        }
        let committed_ticks = self.physics.completed_ticks();
        let physics_progress = PhysicsProgress2d {
            attempted: schedule.completed + rejected,
            committed: schedule.completed,
            rejected,
            consecutive_rejections: self.consecutive_rejections,
            committed_ticks,
            simulated_seconds: committed_ticks as f64
                * self.physics.step_config().interval_seconds(),
            recovered,
            paused_on_rejection,
        };
        if self.pose_history.rows.is_some()
            && (schedule.discarded != 0 || failure.is_some() || schedule.manual)
        {
            let phase = profile.then(Instant::now);
            self.reset_pose_history();
            timings.pose_history += measured(phase);
        }
        let phase = profile.then(Instant::now);
        for &(entity, body) in &self.bindings {
            let pose = self
                .physics
                .body(body)
                .expect("binding owns a live body")
                .pose;
            self.ecs
                .get_mut::<PhysicsPresentation2d>(entity)
                .expect("reconciled live entity")
                .expect("preflighted presentation slot")
                .0 = Some(self.scale.pose(pose));
        }
        timings.publication = measured(phase);
        timings.total = measured(start);
        Ok((
            UpdateReport {
                schedule,
                physics_progress,
                last_step,
                failure,
                reconciled_bindings,
                published_poses: self.bindings.len(),
                event_batches: if self.physics.contact_history.is_some() {
                    schedule.completed
                } else {
                    0
                },
                detailed_contact_batches: if self.physics.contact_details.is_some() {
                    schedule.completed
                } else {
                    0
                },
                ccd_impact_batches: if self.physics.simulation.ccd.is_some() {
                    schedule.completed
                } else {
                    0
                },
                sensor_observation_batches: if self.physics.simulation.sensors.is_some() {
                    schedule.completed
                } else {
                    0
                },
            },
            timings,
        ))
    }

    fn add_binding(&mut self, entity: Entity, body: BodyId, pose: Pose2d) {
        self.entities.insert(entity, self.bindings.len());
        self.bodies.insert(body, entity);
        self.bindings.push((entity, body));
        self.pose_history.push(pose);
    }

    fn remove_binding(&mut self, row: usize) -> BodyId {
        let (entity, body) = self.bindings.swap_remove(row);
        self.pose_history.remove(row);
        self.entities.remove(&entity);
        self.bodies.remove(&body);
        if let Some(&(moved, _)) = self.bindings.get(row) {
            *self
                .entities
                .get_mut(&moved)
                .expect("moved binding has an index") = row;
        }
        body
    }
}

fn measured(start: Option<Instant>) -> Duration {
    start.map_or(Duration::ZERO, |time| time.elapsed())
}
