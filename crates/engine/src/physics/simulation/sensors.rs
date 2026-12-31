//! Opt-in sensor transitions on accepted pose-integration intervals.

use std::mem::{size_of, swap};
use std::num::NonZeroU64;
use std::ops::Range;
use std::time::{Duration, Instant};

use super::ccd::{
    angular::sensor_intervals,
    sweep::{Sweeps, pair, search},
};
use super::{elapsed, reserve};
use crate::physics::collision::Detection;
use crate::physics::collision::query::translation_overlap;
use crate::physics::events::MAX_BATCHES;
use crate::physics::geometry::Vec2;
use crate::physics::snapshot::{copy_slice, retoken_bodies, retoken_pair};
use crate::physics::storage::LocalId;
use crate::physics::{BodyId, ColliderId, ColliderPair, PhysicsError, PhysicsWorld2d, WorldState};

pub(in crate::physics) const MAX_CANDIDATES: usize = 131_072;
const MAX_VISITS: usize = 2_000_000;
const MAX_LEAVES: usize = 1_000_000;
const MAX_TRANSITIONS: usize = 32_768;
const MAX_DELIVERED: usize = 131_072;
const MAX_ANGULAR_SAMPLES: usize = 262_144;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorTransition2d {
    Enter,
    Exit,
    /// Subsequent occupancy is unknown until a supported segment or an endpoint sample.
    CoverageLost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorOrigin2d {
    Sweep,
    Endpoint,
    Configuration,
    /// The angular interval was disabled or could not be certified.
    UnsupportedRotation,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SensorObservation2d {
    pub pair: ColliderPair,
    /// In canonical collider order. Historical handles can be stale.
    pub bodies: [BodyId; 2],
    /// Which endpoints requested the observation.
    pub sensors: [bool; 2],
    pub transition: SensorTransition2d,
    pub origin: SensorOrigin2d,
    pub fraction: f64,
    pub sequence: usize,
    /// An entry sampled already overlapping at the beginning of the tick.
    pub initial_overlap: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SensorObservationBatch2d<'world> {
    pub tick: u64,
    pub observations: &'world [SensorObservation2d],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContinuousSensorConfig2d {
    pub max_transitions_per_tick: usize,
    /// Zero keeps endpoint-only coverage for rotating rectangle pairs.
    pub max_angular_samples_per_tick: usize,
}

impl Default for ContinuousSensorConfig2d {
    fn default() -> Self {
        Self {
            max_transitions_per_tick: MAX_TRANSITIONS,
            max_angular_samples_per_tick: MAX_ANGULAR_SAMPLES,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContinuousSensorStats2d {
    pub segments: usize,
    pub tree_visits: usize,
    pub leaf_examinations: usize,
    pub candidates: usize,
    pub tests: usize,
    /// Candidate segments using the endpoint-only configuration.
    pub unsupported_rotating_pairs: usize,
    pub angular_tests: usize,
    pub angular_samples: usize,
    pub inconclusive_angular_pairs: usize,
    pub transitions: usize,
    pub active_pairs: usize,
    pub reserved_bytes: usize,
}

#[derive(Clone, Copy)]
struct Endpoints {
    pair: ColliderPair,
    bodies: [BodyId; 2],
    sensors: [bool; 2],
}

impl Endpoints {
    fn retoken(&mut self, token: NonZeroU64) {
        retoken_pair(&mut self.pair, token);
        retoken_bodies(&mut self.bodies, token);
    }
}

#[derive(Clone)]
struct Span {
    tick: u64,
    records: Range<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct Segment {
    pub start: f64,
    pub duration: f64,
    pub tick_length: f64,
    pub final_cut: bool,
}

impl Segment {
    fn fraction(self, local: f64) -> f64 {
        if self.final_cut && local == 1.0 {
            return 1.0;
        }
        ((self.start + self.duration * local) / self.tick_length).clamp(0.0, 1.0)
    }
}

#[derive(Default)]
struct SensorState {
    enabled: Vec<LocalId>,
    config: ContinuousSensorConfig2d,
    active: Vec<Endpoints>,
    delivered: Vec<SensorObservation2d>,
    spans: Vec<Span>,
    work: Vec<Endpoints>,
    next: Vec<Endpoints>,
    candidates: Vec<ColliderPair>,
    staged: Vec<SensorObservation2d>,
    stats: ContinuousSensorStats2d,
    timing: Duration,
    failed: bool,
    profile: bool,
    #[cfg(test)]
    panic_on_observe: bool,
}

#[derive(Default)]
pub(in crate::physics) struct Sensors {
    state: SensorState,
    sweeps: Sweeps,
}

impl Sensors {
    pub(in crate::physics) fn enabled(&self) -> &[LocalId] {
        &self.state.enabled
    }

    pub(in crate::physics) fn set_enabled_list(&mut self, ids: Vec<LocalId>) {
        self.state.enabled = ids;
    }

    pub(in crate::physics) fn remove(&mut self, id: LocalId) {
        if let Ok(index) = self.state.enabled.binary_search(&id) {
            self.state.enabled.remove(index);
        }
    }

    pub(super) fn needs_pass(&self) -> bool {
        !self.state.enabled.is_empty() || !self.state.active.is_empty()
    }

    pub(super) fn failed(&self) -> bool {
        self.state.failed
    }

    pub(super) fn stats(&self) -> ContinuousSensorStats2d {
        self.state.stats
    }

    pub(super) fn timing(&self) -> Duration {
        self.state.timing
    }

    #[cfg(test)]
    pub(super) fn set_panic_on_observe(&mut self, enabled: bool) {
        self.state.panic_on_observe = enabled;
    }

    #[cfg(test)]
    pub(super) fn sweeps_reserved_bytes(&self) -> usize {
        self.sweeps.reserved_bytes()
    }

    pub(super) fn begin(&mut self, append: bool, profile: bool) -> Result<(), PhysicsError> {
        self.state.work.clear();
        self.state.next.clear();
        self.state.staged.clear();
        self.state.stats = ContinuousSensorStats2d::default();
        self.state.timing = Duration::ZERO;
        self.state.profile = profile;
        self.state.failed = false;
        reserve(
            &mut self.state.work,
            self.state.active.len(),
            MAX_CANDIDATES,
            "active sensor pairs",
        )?;
        self.state.work.extend_from_slice(&self.state.active);
        let spans = if append {
            self.state.spans.len() + 1
        } else {
            1
        };
        reserve(
            &mut self.state.spans,
            spans,
            MAX_BATCHES,
            "sensor observation batches",
        )
    }

    pub(super) fn prepare_publication(&mut self, append: bool) -> Result<(), PhysicsError> {
        // Work was emitted in deterministic segment order. Stable ordering of a
        // pair at a cut preserves its lifecycle when transitions share a time.
        self.state.staged.sort_unstable_by(|a, b| {
            a.fraction
                .total_cmp(&b.fraction)
                .then(a.pair.cmp(&b.pair))
                .then(a.sequence.cmp(&b.sequence))
        });
        for (i, entry) in self.state.staged.iter_mut().enumerate() {
            entry.sequence = i + 1;
        }
        let old = if append {
            self.state.delivered.len()
        } else {
            0
        };
        let result = reserve(
            &mut self.state.delivered,
            old + self.state.staged.len(),
            MAX_DELIVERED,
            "delivered sensor observations",
        );
        self.state.failed = result.is_err();
        result
    }

    pub(super) fn commit(&mut self, tick: u64, append: bool) -> ContinuousSensorStats2d {
        if !append {
            self.state.delivered.clear();
            self.state.spans.clear();
        }
        let start = self.state.delivered.len();
        self.state.delivered.extend_from_slice(&self.state.staged);
        self.state.spans.push(Span {
            tick,
            records: start..self.state.delivered.len(),
        });
        swap(&mut self.state.active, &mut self.state.work);
        self.state.stats.active_pairs = self.state.active.len();
        self.state.stats.transitions = self.state.staged.len();
        self.state.stats.reserved_bytes = self.reserved_bytes();
        self.state.stats
    }

    pub(super) fn copy_persistent(&self, token: NonZeroU64) -> Result<Self, PhysicsError> {
        let mut copy = SensorState {
            config: self.state.config,
            enabled: copy_slice(&self.state.enabled)?,
            active: copy_slice(&self.state.active)?,
            delivered: copy_slice(&self.state.delivered)?,
            spans: copy_slice(&self.state.spans)?,
            ..SensorState::default()
        };
        for pair in &mut copy.active {
            pair.retoken(token);
        }
        for entry in &mut copy.delivered {
            retoken_pair(&mut entry.pair, token);
            retoken_bodies(&mut entry.bodies, token);
        }
        Ok(Self {
            state: copy,
            sweeps: Sweeps::default(),
        })
    }

    pub(super) fn persistent_bytes(&self) -> usize {
        self.state.enabled.len() * size_of::<LocalId>()
            + self.state.active.len() * size_of::<Endpoints>()
            + self.state.delivered.len() * size_of::<SensorObservation2d>()
            + self.state.spans.len() * size_of::<Span>()
    }

    fn reserved_bytes(&self) -> usize {
        self.state.enabled.capacity() * size_of::<LocalId>()
            + (self.state.active.capacity()
                + self.state.work.capacity()
                + self.state.next.capacity())
                * size_of::<Endpoints>()
            + (self.state.delivered.capacity() + self.state.staged.capacity())
                * size_of::<SensorObservation2d>()
            + self.state.spans.capacity() * size_of::<Span>()
            + self.state.candidates.capacity() * size_of::<ColliderPair>()
            + self.sweeps.reserved_bytes()
    }

    pub(super) fn observe_current(
        &mut self,
        world: &WorldState,
        detection: &Detection,
        segment: Segment,
    ) -> Result<(), PhysicsError> {
        if !self.needs_pass() {
            return Ok(());
        }
        let start = self.state.profile.then(Instant::now);
        let result = self
            .sweeps
            .index_movers(world)
            .and_then(|()| self.sweeps.prepare(world, &[], &[], segment.duration));
        self.state.timing += elapsed(start);
        let result =
            result.and_then(|()| self.state.observe(world, detection, &self.sweeps, segment));
        self.state.failed = result.is_err();
        result
    }

    pub(super) fn observe(
        &mut self,
        world: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        segment: Segment,
    ) -> Result<(), PhysicsError> {
        self.state.observe(world, detection, sweeps, segment)
    }
}

impl SensorState {
    fn observe(
        &mut self,
        world: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        segment: Segment,
    ) -> Result<(), PhysicsError> {
        let t = self.profile.then(Instant::now);
        let result = self.observe_segment(world, detection, sweeps, segment);
        self.timing += elapsed(t);
        self.failed = result.is_err();
        result
    }

    fn observe_segment(
        &mut self,
        world: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        segment: Segment,
    ) -> Result<(), PhysicsError> {
        #[cfg(test)]
        if self.panic_on_observe {
            self.panic_on_observe = false;
            panic!("injected sensor observe panic");
        }
        self.stats.segments += 1;
        self.candidates(world, detection, sweeps, segment.duration)?;
        self.next.clear();
        let mut old = 0;
        for i in 0..self.candidates.len() {
            let pair = self.candidates[i];
            while let Some(previous) = self.work.get(old).copied().filter(|p| p.pair < pair) {
                self.missing(world, previous, segment)?;
                old += 1;
            }
            let previous = self.work.get(old).copied().filter(|p| p.pair == pair);
            old += usize::from(previous.is_some());
            self.observe_pair(world, detection, sweeps, pair, previous, segment)?;
        }
        while let Some(previous) = self.work.get(old).copied() {
            self.missing(world, previous, segment)?;
            old += 1;
        }
        swap(&mut self.work, &mut self.next);
        Ok(())
    }

    fn candidates(
        &mut self,
        world: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        duration: f64,
    ) -> Result<(), PhysicsError> {
        self.candidates.clear();
        for &id in &self.enabled {
            let sensor = sweeps.motion(world, detection, id)?;
            let bounds = sensor
                .shape
                .swept_aabb(sensor.linear * duration, sensor.angular * duration);
            let visits = search(
                detection,
                &sweeps.tree,
                bounds,
                MAX_VISITS - self.stats.tree_visits,
                |id| {
                    if self.stats.leaf_examinations == MAX_LEAVES {
                        return Err(PhysicsError::SimulationLimit("sensor leaf examinations"));
                    }
                    self.stats.leaf_examinations += 1;
                    let other = sweeps.motion(world, detection, id)?;
                    if !sensor.can_observe(other)
                        || (other.id < sensor.id && self.enabled.binary_search(&id).is_ok())
                    {
                        return Ok(());
                    }
                    let other_bounds = other
                        .shape
                        .swept_aabb(other.linear * duration, other.angular * duration);
                    if bounds.overlaps(other_bounds) {
                        if self.stats.candidates == MAX_CANDIDATES {
                            return Err(PhysicsError::SimulationLimit("sensor swept candidates"));
                        }
                        self.stats.candidates += 1;
                        let n = self.candidates.len() + 1;
                        reserve(
                            &mut self.candidates,
                            n,
                            MAX_CANDIDATES,
                            "sensor candidate queue",
                        )?;
                        self.candidates.push(pair(sensor.id, other.id));
                    }
                    Ok(())
                },
            )?;
            self.stats.tree_visits += visits;
        }
        self.candidates.sort_unstable();
        Ok(())
    }

    fn observe_pair(
        &mut self,
        world: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        pair: ColliderPair,
        previous: Option<Endpoints>,
        segment: Segment,
    ) -> Result<(), PhysicsError> {
        let a = sweeps.motion(world, detection, pair.a.local)?;
        let b = sweeps.motion(world, detection, pair.b.local)?;
        let endpoints = Endpoints {
            pair,
            bodies: [world.collider(pair.a)?.body, world.collider(pair.b)?.body],
            sensors: [a, b].map(|m| self.enabled.binary_search(&m.id.local).is_ok()),
        };
        if segment.duration != 0.0 && (a.angular != 0.0 || b.angular != 0.0) {
            let limit = self.config.max_angular_samples_per_tick;
            if limit == 0 {
                self.stats.unsupported_rotating_pairs += 1;
                if let Some(previous) = previous {
                    self.push(
                        previous,
                        SensorTransition2d::CoverageLost,
                        SensorOrigin2d::UnsupportedRotation,
                        segment.fraction(0.0),
                        false,
                    )?;
                }
                return Ok(());
            }
            self.stats.angular_tests += 1;
            if let Some(observation) = sensor_intervals(
                a.into(),
                b.into(),
                segment.duration,
                &mut self.stats.angular_samples,
                limit,
            ) {
                return self.emit_intervals(
                    endpoints,
                    previous,
                    segment,
                    observation.intervals(),
                    [observation.start_inside, observation.end_inside],
                );
            } else {
                self.stats.inconclusive_angular_pairs += 1;
                self.push(
                    endpoints,
                    SensorTransition2d::CoverageLost,
                    SensorOrigin2d::UnsupportedRotation,
                    segment.fraction(0.0),
                    false,
                )?;
            }
            return Ok(());
        }
        self.stats.tests += 1;
        let relative = if segment.duration == 0.0 {
            Vec2::ZERO
        } else {
            (a.linear - b.linear) * segment.duration
        };
        let observation = translation_overlap(a.shape, b.shape, relative)?;
        self.emit_intervals(
            endpoints,
            previous,
            segment,
            observation.interval.as_slice(),
            [observation.start_inside, observation.end_inside],
        )
    }

    fn emit_intervals(
        &mut self,
        endpoints: Endpoints,
        previous: Option<Endpoints>,
        segment: Segment,
        intervals: &[[f64; 2]],
        [start_inside, end_inside]: [bool; 2],
    ) -> Result<(), PhysicsError> {
        if let Some(previous) = previous
            && intervals.first().is_none_or(|[enter, _]| *enter > 0.0)
        {
            self.push(
                previous,
                SensorTransition2d::Exit,
                SensorOrigin2d::Endpoint,
                segment.fraction(0.0),
                false,
            )?;
        }
        for (i, &[enter, exit]) in intervals.iter().enumerate() {
            if i != 0 || previous.is_none() || enter > 0.0 {
                let initial = enter == 0.0 && start_inside;
                let origin = if initial {
                    SensorOrigin2d::Endpoint
                } else {
                    SensorOrigin2d::Sweep
                };
                self.push(
                    endpoints,
                    SensorTransition2d::Enter,
                    origin,
                    segment.fraction(enter),
                    segment.start == 0.0 && initial,
                )?;
            }
            if exit < 1.0 || (segment.final_cut && !end_inside) {
                self.push(
                    endpoints,
                    SensorTransition2d::Exit,
                    SensorOrigin2d::Sweep,
                    segment.fraction(exit),
                    false,
                )?;
            } else {
                let n = self.next.len() + 1;
                reserve(&mut self.next, n, MAX_CANDIDATES, "active sensor pairs")?;
                self.next.push(endpoints);
            }
        }
        Ok(())
    }

    fn missing(
        &mut self,
        world: &WorldState,
        old: Endpoints,
        segment: Segment,
    ) -> Result<(), PhysicsError> {
        let ids = [old.pair.a, old.pair.b];
        let configured = |id: ColliderId| self.enabled.binary_search(&id.local).is_ok();
        let still_eligible = match ids.map(|id| world.collider(id)) {
            [Ok(a), Ok(b)] => {
                ids.into_iter().any(configured) && a.desc.filter.allows_pair(b.desc.filter)
            }
            _ => false,
        };
        let origin = if still_eligible {
            SensorOrigin2d::Endpoint
        } else {
            SensorOrigin2d::Configuration
        };
        self.push(
            old,
            SensorTransition2d::Exit,
            origin,
            segment.fraction(0.0),
            false,
        )
    }

    fn push(
        &mut self,
        ends: Endpoints,
        transition: SensorTransition2d,
        origin: SensorOrigin2d,
        fraction: f64,
        initial_overlap: bool,
    ) -> Result<(), PhysicsError> {
        let n = self.staged.len() + 1;
        reserve(
            &mut self.staged,
            n,
            self.config.max_transitions_per_tick,
            "sensor transitions per tick",
        )?;
        self.staged.push(SensorObservation2d {
            pair: ends.pair,
            bodies: ends.bodies,
            sensors: ends.sensors,
            transition,
            origin,
            fraction,
            sequence: n,
            initial_overlap,
        });
        Ok(())
    }
}

impl PhysicsWorld2d {
    /// Opt a live sensor collider in or out, independently of physical CCD.
    pub fn set_sensor_continuous(
        &mut self,
        id: ColliderId,
        enabled: bool,
    ) -> Result<(), PhysicsError> {
        let row = self.collider_index(id)?;
        if enabled && !self.state.colliders.get(row).desc.sensor {
            return Err(PhysicsError::BodyKindMismatch);
        }
        if enabled {
            let tracker = self
                .simulation
                .sensors
                .get_or_insert_with(Box::<Sensors>::default);
            if let Err(i) = tracker.state.enabled.binary_search(&id.local) {
                let n = tracker.state.enabled.len() + 1;
                reserve(
                    &mut tracker.state.enabled,
                    n,
                    MAX_CANDIDATES,
                    "continuous sensors",
                )?;
                tracker.state.enabled.insert(i, id.local);
            }
        } else if let Some(tracker) = &mut self.simulation.sensors {
            tracker.remove(id.local);
        }
        Ok(())
    }

    pub fn sensor_continuous_enabled(&self, id: ColliderId) -> Result<bool, PhysicsError> {
        self.collider_index(id)?;
        Ok(self
            .simulation
            .sensors
            .as_ref()
            .is_some_and(|s| s.state.enabled.binary_search(&id.local).is_ok()))
    }

    pub fn continuous_sensor_config(&self) -> ContinuousSensorConfig2d {
        self.simulation
            .sensors
            .as_ref()
            .map_or_else(ContinuousSensorConfig2d::default, |s| s.state.config)
    }

    pub fn set_continuous_sensor_config(
        &mut self,
        config: ContinuousSensorConfig2d,
    ) -> Result<(), PhysicsError> {
        if !(1..=MAX_TRANSITIONS).contains(&config.max_transitions_per_tick) {
            return Err(PhysicsError::InvalidNumber("sensor transitions per tick"));
        }
        if config.max_angular_samples_per_tick > MAX_ANGULAR_SAMPLES {
            return Err(PhysicsError::InvalidNumber(
                "sensor angular samples per tick",
            ));
        }
        self.simulation
            .sensors
            .get_or_insert_with(Box::<Sensors>::default)
            .state
            .config = config;
        Ok(())
    }

    /// Observations from the last successful standalone step or runtime update.
    pub fn sensor_observation_batches(&self) -> impl Iterator<Item = SensorObservationBatch2d<'_>> {
        self.simulation.sensors.iter().flat_map(|s| {
            s.state.spans.iter().map(|span| SensorObservationBatch2d {
                tick: span.tick,
                observations: &s.state.delivered[span.records.clone()],
            })
        })
    }
}
