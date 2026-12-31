//! Opt-in time-of-impact advancement.

use std::mem::size_of;
use std::ops::Range;
use std::time::{Duration, Instant};

use super::execution::ActiveExecution;
use super::islands::{ParallelSolverStats2d, ParallelSolverTimings2d};
use super::sensors::{Segment, Sensors};
use super::{MAX_BODIES, StepConfig2d, elapsed, integrate_pose, reserve};
use crate::physics::collision::Detection;
use crate::physics::events::{ContactPointMotion2d, EffectiveContactMaterial2d, MAX_BATCHES};
use crate::physics::storage::LocalId;
use crate::physics::{
    BodyId, BodyKind, ContactManifold2d, PhysicsError, PhysicsWorld2d, RestitutionCombine2d,
    WorldState,
};

pub(in crate::physics) mod angular;
mod budget;
mod parallel;
mod solve;
pub(super) mod sweep;
use budget::ImpactGroups;
pub use parallel::{
    GeometryExecutor2d, GeometryExecutorStorage2d, ParallelGeometryStats2d,
    ParallelGeometryTimings2d,
};
use solve::ImpactSolver;
use sweep::Sweeps;

#[cfg(test)]
mod tests;

const MAX_ADVANCES: u8 = 32;
const MAX_IMPACTS: usize = 32_768;
const MAX_VISITS: usize = 2_000_000;
const MAX_TESTS: usize = 131_072;
const MAX_SCAN_LEAVES: usize = 1_000_000;
const MAX_SOLVER_WORK: usize = 2_000_000;
const TIME_TIE: f64 = 1e-12;
const CONTACT_SKIN: f64 = 4e-8;
const MIN_CLOSING: f64 = 1e-8;

/// Scope of the impact-advance budget. Both modes solve in chronological
/// order on the same world clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CcdAdvancement2d {
    /// Charge every impact batch against the world budget.
    #[default]
    Global,
    /// Charge each component of dynamic bodies along its longest chain of
    /// dependent solves. Every affected body carries the resulting depth
    /// into later solves. Globally allow at most 256 chronological batches.
    CausalGroups,
}

impl CcdAdvancement2d {
    fn check_next(self, batches: usize, maximum: usize) -> Result<(), PhysicsError> {
        match self {
            Self::Global if batches >= maximum => {
                Err(PhysicsError::SimulationLimit("CCD impact advances"))
            }
            Self::CausalGroups if batches >= budget::MAX_BATCHES => {
                Err(PhysicsError::SimulationLimit("CCD chronological batches"))
            }
            _ => Ok(()),
        }
    }
}

/// World limits for opt-in CCD. Neither construction nor this setting
/// opts individual bodies in.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CcdConfig2d {
    /// Minimum relative travel in meters over the remaining part of the tick.
    /// For rotating rectangles this uses an upper bound on boundary travel.
    /// Zero admits all nonzero geometric motion.
    pub minimum_travel: f64,
    /// Maximum impact batches per tick within the configured budget scope.
    /// Exhaustion rejects the tick.
    pub max_advances: u8,
    pub advancement: CcdAdvancement2d,
}

impl Default for CcdConfig2d {
    fn default() -> Self {
        Self {
            minimum_travel: 0.0,
            max_advances: 16,
            advancement: CcdAdvancement2d::Global,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CcdStats {
    pub sweeps: usize,
    pub tree_visits: usize,
    pub leaf_examinations: usize,
    pub candidates: usize,
    pub toi_tests: usize,
    /// Swept candidates routed to angular CCD.
    pub rotating_candidates: usize,
    /// Angular pairs searched after travel threshold filtering.
    pub angular_tests: usize,
    /// Separation evaluations for angular pairs in this tick.
    pub angular_samples: usize,
    /// Conservative earlier-hit window checks and successful exclusions.
    pub angular_prefix_checks: usize,
    pub angular_prefix_exclusions: usize,
    pub initial_overlaps: usize,
    pub island_checks: usize,
    pub velocity_work: usize,
    pub advances: usize,
    pub impacts: usize,
    /// Number of dynamic contact group instances across all solved batches.
    pub causal_groups: usize,
    pub largest_causal_group: usize,
    pub causal_unions: usize,
    /// Greatest causal depth reached in the tick.
    pub peak_group_advances: usize,
    /// Global cuts completed beyond the legacy budget in a committed tick.
    pub advances_after_global_budget: usize,
    pub parallel: ParallelGeometryStats2d,
    pub solver: ParallelSolverStats2d,
    pub reserved_bytes: usize,
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct CcdTimings {
    pub preparation: Duration,
    pub traversal: Duration,
    pub time_of_impact: Duration,
    pub resolution: Duration,
    pub causal_budget: Duration,
    pub advancement: Duration,
    pub parallel: ParallelGeometryTimings2d,
    pub solver: ParallelSolverTimings2d,
    pub touching_network: Duration,
    pub constraint_preparation: Duration,
    pub velocity_solve: Duration,
    pub impact_observations: Duration,
}

/// One transient physical impact. The manifold normal points from A to B,
/// in the same canonical order as the body and collider handles.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CcdImpact2d {
    /// Fraction of the original fixed tick, independent of the number of advances.
    pub fraction: f64,
    /// One-based simultaneous batch number within the original tick.
    pub sequence: usize,
    pub manifold: ContactManifold2d,
    pub bodies: [BodyId; 2],
    /// Body poses at the impact batch, in canonical collider order.
    pub poses: [crate::physics::Pose2d; 2],
    pub material: EffectiveContactMaterial2d,
    /// At least one rectangle was rotating during the impact search.
    pub rotational: bool,
    /// A bounded geometry-only skin recovered a numerically missed touch.
    pub recovered_geometry: bool,
    motion: [ContactPointMotion2d; 2],
}

impl CcdImpact2d {
    /// Incoming point velocities and the resulting velocity-solver impulses.
    pub fn point_motion(&self) -> &[ContactPointMotion2d] {
        &self.motion[..self.manifold.points().len()]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CcdImpactBatch2d<'world> {
    pub tick: u64,
    pub impacts: &'world [CcdImpact2d],
}

#[derive(Clone)]
struct Span {
    tick: u64,
    impacts: Range<usize>,
}

#[derive(Default)]
pub(in crate::physics) struct Ccd {
    pub(in crate::physics) enabled: Vec<LocalId>,
    sweeps: Sweeps,
    solver: ImpactSolver,
    groups: ImpactGroups,
    staged: Vec<CcdImpact2d>,
    delivered: Vec<CcdImpact2d>,
    batches: Vec<Span>,
    failed_work: Option<CcdStats>,
}

impl Ccd {
    pub(super) fn copy_persistent(
        &self,
        token: std::num::NonZeroU64,
    ) -> Result<Self, PhysicsError> {
        use crate::physics::snapshot::{copy_slice, retoken_bodies, retoken_pair};
        let mut result = Self {
            enabled: copy_slice(&self.enabled)?,
            delivered: copy_slice(&self.delivered)?,
            batches: copy_slice(&self.batches)?,
            ..Self::default()
        };
        for record in &mut result.delivered {
            retoken_pair(&mut record.manifold.pair, token);
            retoken_bodies(&mut record.bodies, token);
        }
        Ok(result)
    }

    pub(super) fn persistent_bytes(&self) -> usize {
        self.enabled.len() * size_of::<LocalId>()
            + self.delivered.len() * size_of::<CcdImpact2d>()
            + self.batches.len() * size_of::<Span>()
    }

    pub(in crate::physics) fn remove_body(&mut self, id: LocalId) {
        if let Ok(index) = self.enabled.binary_search(&id) {
            self.enabled.remove(index);
        }
    }

    pub(super) fn set_enabled(&mut self, id: LocalId, enabled: bool) -> Result<(), PhysicsError> {
        match self.enabled.binary_search(&id) {
            Ok(index) if !enabled => {
                self.enabled.remove(index);
            }
            Err(index) if enabled => {
                let needed = self.enabled.len() + 1;
                reserve(&mut self.enabled, needed, MAX_BODIES, "CCD enabled bodies")?;
                self.enabled.insert(index, id);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn has_enabled(&self) -> bool {
        !self.enabled.is_empty()
    }

    pub(super) fn begin(&mut self) {
        self.failed_work = None;
        self.staged.clear();
        self.solver.affected.clear();
        self.solver.manifolds.clear();
    }

    pub(super) fn prepare_publication(&mut self, append: bool) -> Result<(), PhysicsError> {
        let prior = if append { self.delivered.len() } else { 0 };
        let spans = if append { self.batches.len() + 1 } else { 1 };
        reserve(
            &mut self.delivered,
            prior + self.staged.len(),
            MAX_IMPACTS,
            "CCD delivered impacts",
        )?;
        reserve(&mut self.batches, spans, MAX_BATCHES, "CCD tick batches")
    }

    pub(super) fn commit(&mut self, tick: u64, append: bool) {
        if !append {
            self.delivered.clear();
            self.batches.clear();
        }
        let start = self.delivered.len();
        self.delivered.extend_from_slice(&self.staged);
        self.batches.push(Span {
            tick,
            impacts: start..self.delivered.len(),
        });
    }

    pub(super) fn affected(&self) -> &[LocalId] {
        &self.solver.affected
    }

    pub(super) fn advance(
        &mut self,
        state: &mut WorldState,
        detection: &Detection,
        settings: (StepConfig2d, RestitutionCombine2d, CcdConfig2d),
        profile: bool,
        sensors: Option<&mut Sensors>,
        execution: Option<ActiveExecution<'_>>,
    ) -> Result<(CcdStats, CcdTimings), PhysicsError> {
        let mut stats = CcdStats::default();
        let mut timings = CcdTimings::default();
        let result = self.run_advancement(
            (state, detection),
            settings,
            profile,
            sensors,
            execution,
            (&mut stats, &mut timings),
        );
        if result.is_err() {
            stats.impacts = self.staged.len();
            stats.reserved_bytes = self.reserved_bytes();
            self.failed_work = Some(stats);
        }
        result.map(|()| (stats, timings))
    }

    fn run_advancement(
        &mut self,
        (state, detection): (&mut WorldState, &Detection),
        (step, rule, config): (StepConfig2d, RestitutionCombine2d, CcdConfig2d),
        profile: bool,
        mut sensors: Option<&mut Sensors>,
        mut execution: Option<ActiveExecution<'_>>,
        (stats, timings): (&mut CcdStats, &mut CcdTimings),
    ) -> Result<(), PhysicsError> {
        let dt = step.interval_seconds();
        let t = profile.then(Instant::now);
        self.sweeps.index_movers(state)?;
        let moving = self.sweeps.has_motion(state);
        timings.preparation = elapsed(t);
        if !moving {
            if let Some(sensors) = sensors {
                self.sweeps.prepare(state, &[], &[], dt)?;
                sensors.observe(
                    state,
                    detection,
                    &self.sweeps,
                    Segment {
                        start: 0.0,
                        duration: dt,
                        tick_length: dt,
                        final_cut: true,
                    },
                )?;
            }
            let t = profile.then(Instant::now);
            advance_poses(state, dt)?;
            timings.advancement = elapsed(t);
            return Ok(());
        }
        let mut left = dt;
        let mut island_work = MAX_SOLVER_WORK;
        let grouped = config.advancement == CcdAdvancement2d::CausalGroups;
        let global_limit = usize::from(config.max_advances);
        if grouped {
            let t = profile.then(Instant::now);
            self.groups.reset(state.body_count())?;
            timings.causal_budget = elapsed(t);
        }
        while left > 0.0 {
            let t = profile.then(Instant::now);
            self.sweeps
                .prepare(state, &self.enabled, &self.solver.affected, left)?;
            timings.preparation += elapsed(t);
            let t = profile.then(Instant::now);
            self.sweeps.candidates(state, detection, stats)?;
            timings.traversal += elapsed(t);
            let t = profile.then(Instant::now);
            let next = self.sweeps.predict(
                state,
                detection,
                (left, config.minimum_travel, grouped),
                &self.solver.manifolds,
                stats,
                execution
                    .as_mut()
                    .and_then(ActiveExecution::geometry)
                    .map(|pool| (pool, profile, &mut timings.parallel)),
            )?;
            timings.time_of_impact += elapsed(t);
            stats.sweeps += 1;
            if next.is_some() {
                config
                    .advancement
                    .check_next(stats.advances, global_limit)?;
            }
            let duration = next.unwrap_or(left);
            if duration > 0.0
                && let Some(sensors) = sensors.as_deref_mut()
            {
                sensors.observe(
                    state,
                    detection,
                    &self.sweeps,
                    Segment {
                        start: dt - left,
                        duration,
                        tick_length: dt,
                        final_cut: duration == left,
                    },
                )?;
            }
            let Some(advance) = next else {
                let t = profile.then(Instant::now);
                advance_poses(state, left)?;
                timings.advancement += elapsed(t);
                break;
            };
            let t = profile.then(Instant::now);
            if advance > 0.0 {
                advance_poses(state, advance)?;
            }
            left = (left - advance).max(0.0);
            timings.advancement += elapsed(t);
            stats.advances += 1;
            let fraction = ((dt - left) / dt).clamp(0.0, 1.0);
            let t = profile.then(Instant::now);
            self.solver.gather(state, detection, &self.sweeps, stats)?;
            let network = elapsed(t);
            timings.resolution += network;
            timings.touching_network += network;
            if grouped {
                let t = profile.then(Instant::now);
                self.solver.charge_groups(
                    state,
                    detection,
                    &self.sweeps,
                    &mut self.groups,
                    config.max_advances,
                    stats,
                )?;
                timings.causal_budget += elapsed(t);
            }
            let t = profile.then(Instant::now);
            let work = self.solver.resolve(
                (state, detection),
                &self.sweeps,
                (step, rule),
                (fraction, island_work),
                (stats, &mut self.staged),
                (profile, execution.as_mut(), timings),
            )?;
            island_work -= work;
            timings.resolution += elapsed(t);
        }
        stats.impacts = self.staged.len();
        stats.advances_after_global_budget = stats.advances.saturating_sub(global_limit);
        Ok(())
    }

    pub(super) fn reserved_bytes(&self) -> usize {
        self.sweeps.reserved_bytes()
            + self.solver.reserved_bytes()
            + self.groups.reserved_bytes()
            + self.enabled.capacity() * size_of::<LocalId>()
            + (self.staged.capacity() + self.delivered.capacity()) * size_of::<CcdImpact2d>()
            + self.batches.capacity() * size_of::<Span>()
    }
}

fn advance_poses(state: &mut WorldState, elapsed: f64) -> Result<(), PhysicsError> {
    for body in state.bodies.values_mut() {
        integrate_pose(body, elapsed)?;
    }
    Ok(())
}

impl PhysicsWorld2d {
    /// Work attempted before the most recent failure inside continuous
    /// advancement. Records staged during that attempt were rolled back.
    /// A later tick attempt or restoration clears the diagnostic.
    pub fn failed_ccd_work(&self) -> Option<CcdStats> {
        self.simulation.ccd.as_ref().and_then(|ccd| ccd.failed_work)
    }

    pub fn ccd_config(&self) -> CcdConfig2d {
        self.simulation.ccd_config
    }

    /// Set world CCD limits for subsequent ticks.
    pub fn set_ccd_config(&mut self, config: CcdConfig2d) -> Result<(), PhysicsError> {
        if !(0.0..=1_000.0).contains(&config.minimum_travel) {
            return Err(PhysicsError::InvalidNumber("CCD minimum travel"));
        }
        if !(1..=MAX_ADVANCES).contains(&config.max_advances) {
            return Err(PhysicsError::InvalidNumber("CCD maximum advances"));
        }
        self.simulation.ccd_config = config;
        Ok(())
    }

    /// Opt a live dynamic body in or out. It may be configured before a
    /// collider is attached. Collision partners need no opt-in.
    pub fn set_body_ccd(&mut self, body: BodyId, enabled: bool) -> Result<(), PhysicsError> {
        if self.state.bodies.get(self.body_index(body)?).kind != BodyKind::Dynamic {
            return Err(PhysicsError::BodyKindMismatch);
        }
        if enabled {
            self.simulation
                .ccd
                .get_or_insert_with(Box::<Ccd>::default)
                .set_enabled(body.local, true)?;
        } else if let Some(ccd) = &mut self.simulation.ccd {
            ccd.set_enabled(body.local, false)?;
        }
        Ok(())
    }

    pub fn body_ccd_enabled(&self, body: BodyId) -> Result<bool, PhysicsError> {
        self.body_index(body)?;
        Ok(self
            .simulation
            .ccd
            .as_ref()
            .is_some_and(|ccd| ccd.enabled.binary_search(&body.local).is_ok()))
    }

    /// Results from the last successful standalone tick or runtime update.
    /// They are distinct from discrete contact and detailed contact batches.
    pub fn ccd_impact_batches(&self) -> impl Iterator<Item = CcdImpactBatch2d<'_>> {
        self.simulation.ccd.iter().flat_map(|ccd| {
            ccd.batches.iter().map(|span| CcdImpactBatch2d {
                tick: span.tick,
                impacts: &ccd.delivered[span.impacts.clone()],
            })
        })
    }
}
