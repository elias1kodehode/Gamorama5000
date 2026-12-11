//! Optional contact transitions sampled from successful solver-input observations.

use super::snapshot::{copy_slice, retoken_bodies, retoken_pair};
use std::cmp::Ordering;
use std::mem::size_of;
use std::num::NonZeroU64;

pub use super::simulation::detail::{
    ContactEnd2d, ContactEndReason2d, ContactPhase2d, ContactPointMotion2d, DetailedContact2d,
    DetailedContactBatch2d, DetailedContactStorage2d, EffectiveContactMaterial2d,
    MAX_DETAILED_RECORDS, SolvedContactImpulse2d,
};
use super::{BodyId, ColliderPair, ContactKind, ContactManifold2d, PhysicsError, PhysicsWorld2d};

pub const MAX_ACTIVE_PAIRS: usize = 262_144;
pub const MAX_DELIVERED_EVENTS: usize = 524_288;
pub(super) const MAX_BATCHES: usize = 32;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactTransition {
    PhysicalBegin,
    PhysicalEnd,
    SensorEnter,
    SensorExit,
}

/// The bodies are in canonical collider order. Endpoints can be historical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEvent {
    pub pair: ColliderPair,
    pub bodies: [BodyId; 2],
    pub transition: ContactTransition,
}

/// Events observed by one successfully completed tick, before its pose integration.
#[derive(Clone, Copy, Debug)]
pub struct ContactBatch<'world> {
    pub tick: u64,
    pub events: &'world [ContactEvent],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContactEventStorage {
    pub active_pairs: usize,
    pub delivered_events: usize,
    pub batches: usize,
    pub live_bytes: usize,
    pub reserved_bytes: usize,
}

#[derive(Clone, Copy)]
struct Observation {
    pair: ColliderPair,
    bodies: [BodyId; 2],
    kind: ContactKind,
}

impl Observation {
    fn event(self, begins: bool) -> ContactEvent {
        let transition = match (self.kind, begins) {
            (ContactKind::Physical, true) => ContactTransition::PhysicalBegin,
            (ContactKind::Physical, false) => ContactTransition::PhysicalEnd,
            (ContactKind::Sensor, true) => ContactTransition::SensorEnter,
            (ContactKind::Sensor, false) => ContactTransition::SensorExit,
        };
        ContactEvent {
            pair: self.pair,
            bodies: self.bodies,
            transition,
        }
    }
}

#[derive(Clone)]
struct Span {
    tick: u64,
    start: usize,
    end: usize,
}

#[derive(Default)]
pub(super) struct ContactHistory {
    active: Vec<Observation>,
    pending: Vec<Observation>,
    staged: Vec<ContactEvent>,
    events: Vec<ContactEvent>,
    batches: Vec<Span>,
    #[cfg(test)]
    pub(super) event_limit: Option<usize>,
}

impl ContactHistory {
    pub(super) fn copy_persistent(&self, token: NonZeroU64) -> Result<Self, PhysicsError> {
        let mut result = Self {
            active: copy_slice(&self.active)?,
            events: copy_slice(&self.events)?,
            batches: copy_slice(&self.batches)?,
            ..Self::default()
        };
        for record in &mut result.active {
            retoken_pair(&mut record.pair, token);
            retoken_bodies(&mut record.bodies, token);
        }
        for record in &mut result.events {
            retoken_pair(&mut record.pair, token);
            retoken_bodies(&mut record.bodies, token);
        }
        Ok(result)
    }

    pub(super) fn prepare(
        &mut self,
        contacts: &[ContactManifold2d],
        body: impl Fn(super::ColliderId) -> Result<BodyId, PhysicsError>,
        append: bool,
    ) -> Result<(), PhysicsError> {
        self.pending.clear();
        self.staged.clear();
        reserve(
            &mut self.pending,
            contacts.len(),
            MAX_ACTIVE_PAIRS,
            "active contact pairs",
        )?;
        for m in contacts {
            self.pending.push(Observation {
                pair: m.pair,
                bodies: [body(m.pair.a)?, body(m.pair.b)?],
                kind: m.kind,
            });
        }
        let limit = MAX_DELIVERED_EVENTS;
        #[cfg(test)]
        let limit = self.event_limit.unwrap_or(limit);
        let prior = if append { self.events.len() } else { 0 };
        let available = limit
            .checked_sub(prior)
            .ok_or(PhysicsError::EventLimit("delivered transitions"))?;
        let mut old = self.active.iter().copied().peekable();
        let mut new = self.pending.iter().copied().peekable();
        let mut push = |event| {
            let required = self.staged.len() + 1;
            reserve(
                &mut self.staged,
                required,
                available,
                "delivered transitions",
            )?;
            self.staged.push(event);
            Ok::<_, PhysicsError>(())
        };
        loop {
            match (old.peek(), new.peek()) {
                (Some(a), Some(b)) => match a.pair.cmp(&b.pair) {
                    Ordering::Less => push(old.next().unwrap().event(false))?,
                    Ordering::Greater => push(new.next().unwrap().event(true))?,
                    Ordering::Equal => {
                        if a.kind != b.kind {
                            push(a.event(false))?;
                            push(b.event(true))?;
                        }
                        old.next();
                        new.next();
                    }
                },
                (Some(_), None) => push(old.next().unwrap().event(false))?,
                (None, Some(_)) => push(new.next().unwrap().event(true))?,
                (None, None) => break,
            }
        }
        let required = prior + self.staged.len();
        reserve(&mut self.events, required, limit, "delivered transitions")?;
        let batches = if append { self.batches.len() + 1 } else { 1 };
        reserve(&mut self.batches, batches, MAX_BATCHES, "tick batches")
    }

    pub(super) fn commit(&mut self, tick: u64, append: bool) {
        if !append {
            self.events.clear();
            self.batches.clear();
        }
        let start = self.events.len();
        self.events.extend_from_slice(&self.staged);
        self.batches.push(Span {
            tick,
            start,
            end: self.events.len(),
        });
        std::mem::swap(&mut self.active, &mut self.pending);
        self.pending.clear();
        self.staged.clear();
    }

    pub(super) fn discard_staging(&mut self) {
        self.pending.clear();
        self.staged.clear();
    }

    fn storage(&self) -> ContactEventStorage {
        ContactEventStorage {
            active_pairs: self.active.len(),
            delivered_events: self.events.len(),
            batches: self.batches.len(),
            live_bytes: self.active.len() * size_of::<Observation>()
                + self.events.len() * size_of::<ContactEvent>()
                + self.batches.len() * size_of::<Span>(),
            reserved_bytes: (self.active.capacity() + self.pending.capacity())
                * size_of::<Observation>()
                + (self.staged.capacity() + self.events.capacity()) * size_of::<ContactEvent>()
                + self.batches.capacity() * size_of::<Span>(),
        }
    }
}

impl PhysicsWorld2d {
    /// Toggle contact tracking. Changing the setting drops history and delivery buffers.
    ///
    /// ```
    /// use std::time::Duration;
    /// use gamorama5000_engine::physics::{BodyDesc2d, BodyMode2d, ColliderDesc2d,
    ///     MassProperties2d, Pose2d, Shape2d, StepConfig2d, Velocity2d};
    /// use gamorama5000_engine::physics::events::ContactTransition;
    /// use gamorama5000_engine::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};
    /// let mut runtime = PhysicsRuntime2d::new(StepConfig2d::default(), PresentationScale2d::default(), 4)?;
    /// let mut sensor = ColliderDesc2d::new(Shape2d::Circle {radius: 1.0});
    /// sensor.sensor = true;
    /// let (_, trigger) = runtime.spawn_bound(BodyDesc2d {pose:Pose2d::default(), mode:BodyMode2d::Static}, Some(sensor))?;
    /// let (ball, _) = runtime.spawn_bound(BodyDesc2d {pose:Pose2d::default(), mode:BodyMode2d::Dynamic {
    ///     velocity:Velocity2d::default(), mass:MassProperties2d {mass:1.0, bare_inertia:1.0},
    /// }}, Some(ColliderDesc2d::new(Shape2d::Circle {radius:0.25})))?;
    /// runtime.set_contact_tracking(true);
    /// let report = runtime.update(Duration::from_millis(17), false, |_| Ok(()))?;
    /// let mut collected = 0;
    /// let mut remove = None;
    /// if report.event_batches != 0 {
    ///     for batch in runtime.contact_batches() {
    ///         for event in batch.events {
    ///             if event.transition == ContactTransition::SensorEnter && event.bodies.contains(&trigger) {
    ///                 let other = event.bodies.into_iter().find(|&body| body != trigger).unwrap();
    ///                 // Resolves only current, live bindings. Historical endpoints may have expired.
    ///                 if let Some(entity) = runtime.entity_for(other) {
    ///                     collected += 1;
    ///                     remove = Some(entity);
    ///                 }
    ///             }
    ///         }
    ///     }
    /// }
    /// assert_eq!(collected, 1);
    /// assert_eq!(remove, Some(ball));
    /// if let Some(entity) = remove { runtime.despawn(entity)?; }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_contact_tracking(&mut self, enabled: bool) {
        if enabled && self.contact_history.is_none() {
            self.contact_history = Some(ContactHistory::default());
        } else if !enabled {
            self.contact_history = None;
        }
    }

    /// Read the last successful tick or runtime delivery window. Reading does
    /// not drain it. Use the runtime report to identify newly completed batches.
    pub fn contact_batches(&self) -> impl Iterator<Item = ContactBatch<'_>> {
        self.contact_history.iter().flat_map(|history| {
            history.batches.iter().map(|span| ContactBatch {
                tick: span.tick,
                events: &history.events[span.start..span.end],
            })
        })
    }

    pub fn contact_event_storage(&self) -> Option<ContactEventStorage> {
        self.contact_history.as_ref().map(ContactHistory::storage)
    }
}

pub(super) fn reserve<T>(
    buffer: &mut Vec<T>,
    required: usize,
    limit: usize,
    resource: &'static str,
) -> Result<(), PhysicsError> {
    if required > limit {
        return Err(PhysicsError::EventLimit(resource));
    }
    if required > buffer.capacity() {
        let target = required.max(buffer.capacity().saturating_mul(2)).min(limit);
        buffer.try_reserve_exact(target - buffer.len())?;
    }
    Ok(())
}
