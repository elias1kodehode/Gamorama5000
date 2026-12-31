use std::f64::consts::TAU;
use std::mem::size_of;
use std::time::{Duration, Instant};

use super::collision::{CollisionStats, CollisionTimings, Detection};
use super::events::ContactHistory;
use super::{
    Body, BodyKind, PhysicsError, PhysicsWorld2d, Pose2d, RestitutionCombine2d, Velocity2d,
    WorldState,
};

mod cache;
pub mod ccd;
mod constraints;
pub(super) mod detail;
pub(super) mod execution;
mod islands;
mod position;
pub(super) mod sensors;
use cache::Cache;
use ccd::{Ccd, CcdConfig2d, CcdStats, CcdTimings, GeometryExecutor2d};
use constraints::{Budget, Constraints};
use execution::{ActiveExecution, PhysicsExecutor2d};
pub use islands::{
    ParallelSolverStats2d, ParallelSolverTimings2d, SolverIslandBody2d, SolverIslandContact2d,
};
use sensors::{ContinuousSensorStats2d, Segment, Sensors};

pub(super) const MAX_BODIES: usize = 100_000;

/// Fixed-step settings. The rate and iteration budgets are selected at
/// construction. All values use the production physics units.
///
/// ```
/// use gamorama5000_engine::physics::{
///     BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError,
///     PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
/// };
///
/// let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
///     gravity: [0.0, -9.81],
///     ..StepConfig2d::default()
/// })?;
/// let floor = world.create_body(BodyDesc2d {
///     pose: Pose2d { position: [0.0, -0.5], angle: 0.0 },
///     mode: BodyMode2d::Static,
/// })?;
/// world.attach_collider(floor, ColliderDesc2d::new(Shape2d::Box {
///     half_extents: [8.0, 0.5],
/// }))?;
/// let ball = world.create_body(BodyDesc2d {
///     pose: Pose2d { position: [0.0, 3.0], angle: 0.0 },
///     mode: BodyMode2d::Dynamic {
///         velocity: Velocity2d::default(),
///         mass: MassProperties2d { mass: 1.0, bare_inertia: 1.0 },
///     },
/// })?;
/// let mut disk = ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 });
/// disk.material.restitution = 0.8;
/// world.attach_collider(ball, disk)?;
/// for _ in 0..60 {
///     world.step()?;
/// }
/// let state = world.body(ball)?;
/// assert_eq!(world.completed_ticks(), 60);
/// assert!(state.pose.position[1].is_finite());
/// assert!(state.velocity.linear[1].is_finite());
/// # Ok::<(), PhysicsError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepConfig2d {
    pub frequency_hz: u32,
    pub gravity: [f64; 2],
    pub velocity_iterations: usize,
    pub position_iterations: usize,
    pub warm_start: bool,
}

impl Default for StepConfig2d {
    fn default() -> Self {
        Self {
            frequency_hz: 60,
            gravity: [0.0, -9.81],
            velocity_iterations: 8,
            position_iterations: 3,
            warm_start: true,
        }
    }
}

impl StepConfig2d {
    fn validate(self) -> Result<(), PhysicsError> {
        if !(30..=240).contains(&self.frequency_hz) {
            return Err(PhysicsError::InvalidNumber("step frequency"));
        }
        if !(1..=16).contains(&self.velocity_iterations) || self.position_iterations > 3 {
            return Err(PhysicsError::InvalidNumber("solver iterations"));
        }
        validate_gravity(self.gravity)
    }

    /// Seconds per step. The exact simulation clock is the tick divided by Hz.
    pub fn interval_seconds(self) -> f64 {
        1.0 / f64::from(self.frequency_hz)
    }
}

/// Estimated vector bytes for the step's working records and retained storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StepStorage {
    pub rollback_live: usize,
    pub rollback_reserved: usize,
    pub constraint_live: usize,
    pub constraint_reserved: usize,
    pub cache_live: usize,
    pub cache_reserved: usize,
}

/// Diagnostics for one successfully completed step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct StepReport {
    pub tick: u64,
    pub interval_seconds: f64,
    pub bodies: usize,
    pub colliders: usize,
    /// Pre-integration detection counts. Use collision-only detection for final poses.
    pub detected: CollisionStats,
    pub prepared_points: usize,
    pub velocity_work: usize,
    pub position_geometry_checks: usize,
    pub correction_points: usize,
    pub cache_geometry_checks: usize,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub cache_rejected: usize,
    pub cache_invalidated: usize,
    pub storage: StepStorage,
    pub scratch_grew: bool,
    pub ccd: CcdStats,
    pub solver: ParallelSolverStats2d,
    pub sensors: ContinuousSensorStats2d,
}

/// Opt-in CPU timings. Ordinary stepping does not read a clock.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct StepTimings {
    pub preflight: Duration,
    pub forces: Duration,
    pub detection: CollisionTimings,
    pub prepare: Duration,
    pub cache_matching: Duration,
    pub warm_start: Duration,
    pub velocity: Duration,
    pub integration: Duration,
    pub position: Duration,
    pub cache_refresh: Duration,
    pub publication: Duration,
    pub event_preparation: Duration,
    pub event_publication: Duration,
    pub detailed_contacts: Duration,
    pub total: Duration,
    pub ccd: CcdTimings,
    pub solver: ParallelSolverTimings2d,
    pub sensors: Duration,
}

struct StepContext<'a> {
    state: &'a mut WorldState,
    detection: &'a mut Detection,
    contact_history: &'a mut Option<ContactHistory>,
    contact_details: &'a mut Option<detail::DetailHistory>,
}

#[derive(Default)]
pub(super) struct Simulation {
    config: StepConfig2d,
    restitution_combine: RestitutionCombine2d,
    tick: u64,
    backup: Vec<(Pose2d, Velocity2d)>,
    constraints: Constraints,
    cache: Cache,
    pub(super) ccd_config: CcdConfig2d,
    pub(super) ccd: Option<Box<Ccd>>,
    pub(super) sensors: Option<Box<Sensors>>,
}

impl PhysicsWorld2d {
    pub fn completed_ticks(&self) -> u64 {
        self.simulation.tick
    }
    pub fn step_config(&self) -> StepConfig2d {
        self.simulation.config
    }

    /// Read the restitution combination rule for this world.
    pub fn restitution_combine(&self) -> RestitutionCombine2d {
        self.simulation.restitution_combine
    }

    /// Select the restitution combination rule for subsequent steps.
    /// Changing it clears warm-start impulses and their support history.
    /// Setting the current rule preserves history.
    pub fn set_restitution_combine(&mut self, rule: RestitutionCombine2d) {
        if self.simulation.restitution_combine != rule {
            self.simulation.restitution_combine = rule;
            self.simulation.cache.clear();
        }
    }

    /// Update gravity for subsequent fixed steps.
    pub fn set_gravity(&mut self, gravity: [f64; 2]) -> Result<(), PhysicsError> {
        validate_gravity(gravity)?;
        self.simulation.config.gravity = gravity;
        Ok(())
    }

    /// Edit iteration counts between steps. Frequency, gravity and contact
    /// history are preserved. A real change clears warm-start impulses.
    pub fn set_solver_iterations(
        &mut self,
        velocity: usize,
        position: usize,
    ) -> Result<(), PhysicsError> {
        let current = self.simulation.config;
        let next = StepConfig2d {
            velocity_iterations: velocity,
            position_iterations: position,
            ..current
        };
        next.validate()?;
        if next != current {
            self.simulation.config = next;
            self.simulation.cache.clear();
        }
        Ok(())
    }

    /// Advance one fixed interval. A failed step preserves the previous state
    /// and tick, and may discard derived collision and warm-start history.
    pub fn step(&mut self) -> Result<StepReport, PhysicsError> {
        self.step_internal(false, Budget::default(), false, false, None)
            .map(|(report, _)| report)
    }

    /// Advance a tick using reusable workers for eligible angular searches.
    /// Authoritative reduction, contact solving and publication stay on
    /// the calling thread.
    pub fn step_with_geometry(
        &mut self,
        geometry: &mut GeometryExecutor2d,
    ) -> Result<StepReport, PhysicsError> {
        self.step_internal(
            false,
            Budget::default(),
            false,
            false,
            Some(ActiveExecution::geometry_only(geometry)),
        )
        .map(|(report, _)| report)
    }

    /// Advance a tick using the caller's shared finite worker set and phase selection.
    pub fn step_with_executor(
        &mut self,
        executor: &mut PhysicsExecutor2d,
    ) -> Result<StepReport, PhysicsError> {
        self.step_internal(
            false,
            Budget::default(),
            false,
            false,
            Some(executor.active()),
        )
        .map(|(report, _)| report)
    }

    /// Advance one fixed interval and record the CPU timings of its stages.
    #[cfg(feature = "profiling")]
    pub fn step_profiled(&mut self) -> Result<(StepReport, StepTimings), PhysicsError> {
        self.step_internal(true, Budget::default(), false, true, None)
    }

    #[cfg(feature = "profiling")]
    pub fn step_with_geometry_profiled(
        &mut self,
        geometry: &mut GeometryExecutor2d,
    ) -> Result<(StepReport, StepTimings), PhysicsError> {
        self.step_internal(
            true,
            Budget::default(),
            false,
            true,
            Some(ActiveExecution::geometry_only(geometry)),
        )
    }

    #[cfg(feature = "profiling")]
    pub fn step_with_executor_profiled(
        &mut self,
        executor: &mut PhysicsExecutor2d,
    ) -> Result<(StepReport, StepTimings), PhysicsError> {
        self.step_internal(
            true,
            Budget::default(),
            false,
            true,
            Some(executor.active()),
        )
    }

    pub(super) fn step_for_update(
        &mut self,
        append: bool,
        profile_events: bool,
        execution: Option<ActiveExecution<'_>>,
    ) -> Result<(StepReport, StepTimings), PhysicsError> {
        self.step_internal(false, Budget::default(), append, profile_events, execution)
    }

    fn step_internal(
        &mut self,
        profile: bool,
        budget: Budget,
        append_events: bool,
        profile_events: bool,
        mut execution: Option<ActiveExecution<'_>>,
    ) -> Result<(StepReport, StepTimings), PhysicsError> {
        let start = profile.then(Instant::now);
        if let Some(execution) = &mut execution {
            execution.pool.islands.records.clear();
            execution.pool.islands.contacts.clear();
        }
        let mut ctx = StepContext {
            state: &mut self.state,
            detection: &mut self.detection,
            contact_history: &mut self.contact_history,
            contact_details: &mut self.contact_details,
        };
        let result = self.simulation.advance(
            &mut ctx,
            (profile, append_events, profile_events),
            budget,
            execution.as_mut().map(ActiveExecution::reborrow),
        );
        if result.is_err()
            && let Some(execution) = &mut execution
        {
            execution.pool.islands.records.clear();
            execution.pool.islands.contacts.clear();
        }
        result.map(|(report, mut timings)| {
            timings.total = elapsed(start);
            (report, timings)
        })
    }
}

impl Simulation {
    pub(super) fn copy_persistent(
        &self,
        token: std::num::NonZeroU64,
    ) -> Result<Self, PhysicsError> {
        Ok(Self {
            config: self.config,
            restitution_combine: self.restitution_combine,
            tick: self.tick,
            cache: self.cache.copy_persistent()?,
            ccd_config: self.ccd_config,
            ccd: self
                .ccd
                .as_ref()
                .map(|c| c.copy_persistent(token).map(Box::new))
                .transpose()?,
            sensors: self
                .sensors
                .as_ref()
                .map(|s| s.copy_persistent(token).map(Box::new))
                .transpose()?,
            ..Self::default()
        })
    }

    pub(super) fn persistent_bytes(&self) -> usize {
        self.cache.bytes().0
            + self.ccd.as_ref().map_or(0, |c| c.persistent_bytes())
            + self.sensors.as_ref().map_or(0, |s| s.persistent_bytes())
    }

    pub(super) fn new(config: StepConfig2d) -> Result<Self, PhysicsError> {
        config.validate()?;
        Ok(Self {
            config,
            ..Self::default()
        })
    }

    fn advance(
        &mut self,
        ctx: &mut StepContext<'_>,
        (profile, append_events, profile_events): (bool, bool, bool),
        budget: Budget,
        execution: Option<ActiveExecution<'_>>,
    ) -> Result<(StepReport, StepTimings), PhysicsError> {
        let mut timings = StepTimings::default();
        let t = profile.then(Instant::now);
        if let Some(ccd) = &mut self.ccd {
            ccd.begin();
        }
        let tick = self
            .tick
            .checked_add(1)
            .ok_or(PhysicsError::SimulationTickExhausted)?;
        let bodies = ctx.state.body_count();
        let before = self.backup.capacity();
        let constraint_before = self.constraints.reserved_bytes();
        let cache_before = self.cache.reserved_bytes();
        self.backup.clear();
        reserve(
            &mut self.backup,
            bodies,
            MAX_BODIES,
            "live bodies and rollback records",
        )?;
        self.backup
            .extend(ctx.state.bodies.iter().map(|(_, b)| (b.pose, b.velocity)));
        if let Some(sensors) = &mut self.sensors {
            sensors.begin(append_events, profile)?;
        }
        timings.preflight = elapsed(t);
        let mut report = StepReport {
            tick,
            bodies,
            colliders: ctx.state.collider_count(),
            interval_seconds: self.config.interval_seconds(),
            ..StepReport::default()
        };
        let result = self
            .run(
                ctx,
                &mut report,
                &mut timings,
                (profile, append_events),
                budget,
                execution,
            )
            .and_then(|()| {
                if let Some(history) = ctx.contact_history.as_mut() {
                    let t = profile_events.then(Instant::now);
                    let state = &*ctx.state;
                    history.prepare(
                        ctx.detection.contacts(),
                        |id| {
                            let collider = state.colliders.get(state.colliders.index(id.local)?);
                            Ok(super::BodyId {
                                token: id.token,
                                local: collider.body,
                            })
                        },
                        append_events,
                    )?;
                    timings.event_preparation = elapsed(t);
                }
                if let Some(ccd) = &mut self.ccd {
                    ccd.prepare_publication(append_events)?;
                }
                if let Some(sensors) = &mut self.sensors {
                    sensors.prepare_publication(append_events)?;
                }
                Ok(())
            });
        if let Err(error) = result {
            for (body, &(pose, velocity)) in ctx.state.bodies.values_mut().zip(&self.backup) {
                body.pose = pose;
                body.velocity = velocity;
            }
            *ctx.detection = Detection::default();
            if let Some(history) = ctx.contact_history.as_mut() {
                history.discard_staging();
            }
            if let Some(details) = ctx.contact_details.as_mut() {
                details.discard_staging();
            }
            if self.sensors.as_ref().is_some_and(|s| s.failed()) {
                self.cache.discard_next();
            } else {
                self.cache.clear();
            }
            self.constraints.groups.clear();
            self.constraints.rows.clear();
            return Err(error);
        }
        let t = profile.then(Instant::now);
        ctx.detection.discard_output();
        ctx.detection.invalidate_spatial();
        if self.config.warm_start {
            self.cache.commit_next();
        }
        report.storage.rollback_live = self.backup.len() * size_of::<(Pose2d, Velocity2d)>();
        report.storage.rollback_reserved =
            self.backup.capacity() * size_of::<(Pose2d, Velocity2d)>();
        (
            report.storage.constraint_live,
            report.storage.constraint_reserved,
        ) = self.constraints.bytes();
        (report.storage.cache_live, report.storage.cache_reserved) = self.cache.bytes();
        report.scratch_grew = self.backup.capacity() > before
            || report.detected.scratch_grew
            || report.storage.constraint_reserved > constraint_before
            || report.storage.cache_reserved > cache_before;
        self.tick = tick;
        timings.publication += elapsed(t);
        if let Some(history) = ctx.contact_history.as_mut() {
            let t = profile_events.then(Instant::now);
            history.commit(tick, append_events);
            timings.event_publication = elapsed(t);
        }
        if let Some(details) = ctx.contact_details.as_mut() {
            let t = profile.then(Instant::now);
            details.commit(tick, append_events);
            timings.detailed_contacts += elapsed(t);
        }
        if let Some(ccd) = &mut self.ccd {
            ccd.commit(tick, append_events);
            report.ccd.reserved_bytes = ccd.reserved_bytes();
        }
        if let Some(sensors) = &mut self.sensors {
            report.sensors = sensors.commit(tick, append_events);
            timings.sensors = sensors.timing();
        }
        Ok((report, timings))
    }

    fn run(
        &mut self,
        ctx: &mut StepContext<'_>,
        report: &mut StepReport,
        timings: &mut StepTimings,
        (profile, append_events): (bool, bool),
        budget: Budget,
        mut execution: Option<ActiveExecution<'_>>,
    ) -> Result<(), PhysicsError> {
        let dt = report.interval_seconds;
        let t = profile.then(Instant::now);
        for body in ctx.state.bodies.values_mut() {
            apply_forces(body, self.config.gravity, dt)?;
        }
        timings.forces = elapsed(t);
        (report.detected, timings.detection) = ctx.detection.run_for_step(ctx.state, profile)?;

        let t = profile.then(Instant::now);
        let work = self.constraints.prepare(
            ctx.state,
            ctx.detection.contacts(),
            self.config,
            self.restitution_combine,
            budget,
        )?;
        report.prepared_points = self.constraints.rows.len();
        report.velocity_work = work.velocity;
        if self.config.warm_start {
            self.cache.reserve_next(report.prepared_points)?;
        }
        timings.prepare = elapsed(t);

        if let Some(details) = ctx.contact_details.as_mut() {
            let t = profile.then(Instant::now);
            details.stage(
                ctx.state,
                ctx.detection.contacts(),
                self.restitution_combine,
                append_events,
            )?;
            timings.detailed_contacts += elapsed(t);
        }
        if self.config.warm_start {
            let t = profile.then(Instant::now);
            self.cache.match_previous(
                &mut self.constraints,
                &ctx.state.bodies,
                self.config.gravity.into(),
                dt,
                report,
            );
            timings.cache_matching = elapsed(t);
            let t = profile.then(Instant::now);
            Cache::warm(&self.constraints, &mut ctx.state.bodies)?;
            timings.warm_start = elapsed(t);
        }
        let t = profile.then(Instant::now);
        self.constraints.solve_velocity(
            ctx.state,
            self.config.velocity_iterations,
            execution.as_mut(),
            profile,
            (&mut report.solver, &mut timings.solver),
        )?;
        timings.velocity = elapsed(t);
        if let Some(details) = ctx.contact_details.as_mut() {
            let t = profile.then(Instant::now);
            details.finish_solve(&self.constraints);
            timings.detailed_contacts += elapsed(t);
        }
        let t = profile.then(Instant::now);
        if let Some(ccd) = &mut self.ccd
            && ccd.has_enabled()
        {
            (report.ccd, timings.ccd) = ccd.advance(
                ctx.state,
                ctx.detection,
                (self.config, self.restitution_combine, self.ccd_config),
                profile,
                self.sensors.as_deref_mut().filter(|s| s.needs_pass()),
                execution,
            )?;
        } else {
            if let Some(sensors) = &mut self.sensors {
                sensors.observe_current(
                    ctx.state,
                    ctx.detection,
                    Segment {
                        start: 0.0,
                        duration: dt,
                        tick_length: dt,
                        final_cut: true,
                    },
                )?;
            }
            for body in ctx.state.bodies.values_mut() {
                integrate_pose(body, dt)?;
            }
        }
        timings.integration = elapsed(t);

        let t = profile.then(Instant::now);
        for _ in 0..self.config.position_iterations {
            position::sweep(&self.constraints, &mut ctx.state.bodies, report)?;
        }
        timings.position = elapsed(t);
        if let Some(sensors) = &mut self.sensors
            && (report.correction_points != 0
                || sensors.stats().unsupported_rotating_pairs != 0
                || sensors.stats().inconclusive_angular_pairs != 0)
        {
            sensors.observe_current(
                ctx.state,
                ctx.detection,
                Segment {
                    start: dt,
                    duration: 0.0,
                    tick_length: dt,
                    final_cut: true,
                },
            )?;
        }
        if self.config.warm_start {
            let t = profile.then(Instant::now);
            self.cache
                .refresh(&self.constraints, &ctx.state.bodies, report)?;
            if let Some(ccd) = &self.ccd
                && !ccd.affected().is_empty()
            {
                self.cache.remove_affected(ccd.affected());
            }
            timings.cache_refresh = elapsed(t);
        }
        let t = profile.then(Instant::now);
        for (_, body) in ctx.state.bodies.iter() {
            validate_velocity(body.velocity)?;
            validate_pose(body.pose)?;
        }
        timings.publication = elapsed(t);
        Ok(())
    }
}

fn validate_gravity(gravity: [f64; 2]) -> Result<(), PhysicsError> {
    if gravity
        .into_iter()
        .all(|v| (-10_000.0..=10_000.0).contains(&v))
    {
        Ok(())
    } else {
        Err(PhysicsError::InvalidNumber("gravity"))
    }
}

fn apply_forces(body: &mut Body, gravity: [f64; 2], dt: f64) -> Result<(), PhysicsError> {
    if let Some(mass) = body.mass {
        for (i, g) in gravity.into_iter().enumerate() {
            body.velocity.linear[i] += (g + body.force.linear[i] * mass.mass.recip()) * dt;
        }
        body.velocity.angular += body.force.torque * body.inertia.recip() * dt;
        validate_velocity(body.velocity)?;
    }
    Ok(())
}

fn integrate_pose(body: &mut Body, dt: f64) -> Result<(), PhysicsError> {
    if body.kind != BodyKind::Static {
        for (p, v) in body.pose.position.iter_mut().zip(body.velocity.linear) {
            *p += v * dt;
        }
        body.pose.angle = wrap_angle(body.pose.angle + body.velocity.angular * dt);
        validate_pose(body.pose)?;
    }
    Ok(())
}

pub(in crate::physics) fn wrap_angle(angle: f64) -> f64 {
    if angle.abs() > TAU {
        angle % TAU
    } else {
        angle
    }
}

fn validate_velocity(velocity: Velocity2d) -> Result<(), PhysicsError> {
    velocity
        .validate()
        .map_err(|_| PhysicsError::SimulationNumerical("velocity outside the admitted domain"))
}

fn validate_pose(pose: Pose2d) -> Result<(), PhysicsError> {
    pose.validate()
        .map_err(|_| PhysicsError::SimulationNumerical("pose outside the admitted domain"))
}

fn elapsed(start: Option<Instant>) -> Duration {
    start.map_or(Duration::ZERO, |t| t.elapsed())
}

fn reserve<T>(
    vec: &mut Vec<T>,
    needed: usize,
    limit: usize,
    name: &'static str,
) -> Result<(), PhysicsError> {
    if needed > limit {
        return Err(PhysicsError::SimulationLimit(name));
    }
    if needed > vec.capacity() {
        let desired = needed.max(vec.capacity().saturating_mul(2)).min(limit);
        vec.try_reserve_exact(desired - vec.len())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
