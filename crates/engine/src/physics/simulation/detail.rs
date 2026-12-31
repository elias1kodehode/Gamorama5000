//! Optional observation of solver inputs and completed velocity constraints.

use std::mem::size_of;
use std::ops::Range;

use super::constraints::{Constraints, contact_coefficients, relative};
use crate::physics::events::{MAX_BATCHES, reserve};
use crate::physics::geometry::Vec2;
use crate::physics::{
    Body, BodyId, Collider, ColliderId, ColliderPair, ContactKind, ContactManifold2d, PhysicsError,
    PhysicsWorld2d, RestitutionCombine2d, WorldState,
};

/// Maximum observations and maximum endings in a detailed delivery window.
pub const MAX_DETAILED_RECORDS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContactPhase2d {
    Started,
    Persisting,
    /// The pair still overlaps after a shape edit or explicit teleport.
    GeometryChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContactEndReason2d {
    /// Both colliders remain eligible and the tick observes separation.
    Separated,
    Removed,
    GeometryChanged,
    Filtered,
    /// The pair's sensor or physical classification changed.
    KindChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContactEnd2d {
    pub pair: ColliderPair,
    pub bodies: [BodyId; 2],
    pub kind: ContactKind,
    pub reason: ContactEndReason2d,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct EffectiveContactMaterial2d {
    pub friction: f64,
    pub restitution: f64,
}

/// Final accumulated velocity-solver impulses in N·s, including warm start.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SolvedContactImpulse2d {
    pub normal: f64,
    /// Signed along the counterclockwise perpendicular of the A-to-B normal.
    pub tangent: f64,
    /// Velocity target in m/s after restitution threshold and support checks.
    pub target_normal_speed: f64,
}

/// Motion at the midpoint of this point's surface witnesses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ContactPointMotion2d {
    /// Velocity of B relative to A in m/s, after external forces and before
    /// warm starting or velocity solving.
    pub relative_velocity: [f64; 2],
    /// Signed projection on the A-to-B normal. Negative means closing.
    pub normal_speed: f64,
    /// Signed projection on the counterclockwise perpendicular.
    pub tangent_speed: f64,
    /// Absent for sensors. Positional correction is independent of this impulse.
    pub solved_impulse: Option<SolvedContactImpulse2d>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DetailedContact2d {
    /// Geometry observed before integration, in canonical collider order.
    pub manifold: ContactManifold2d,
    pub bodies: [BodyId; 2],
    pub phase: ContactPhase2d,
    /// Absent for sensor intersections.
    pub material: Option<EffectiveContactMaterial2d>,
    motion: [ContactPointMotion2d; 2],
}

impl DetailedContact2d {
    /// One motion sample per manifold point, in the same order.
    pub fn point_motion(&self) -> &[ContactPointMotion2d] {
        &self.motion[..self.manifold.points().len()]
    }
}

/// Detailed observations published by one successful tick.
#[derive(Clone, Copy, Debug)]
pub struct DetailedContactBatch2d<'world> {
    pub tick: u64,
    pub contacts: &'world [DetailedContact2d],
    pub ended: &'world [ContactEnd2d],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DetailedContactStorage2d {
    pub active_pairs: usize,
    pub delivered_contacts: usize,
    pub delivered_endings: usize,
    pub batches: usize,
    pub reserved_bytes: usize,
}

#[derive(Clone, Copy)]
struct Observed {
    pair: ColliderPair,
    bodies: [BodyId; 2],
    kind: ContactKind,
    geometry: [[u32; 2]; 2],
}

struct Endpoint<'a> {
    collider: &'a Collider,
    body: &'a Body,
}

impl<'a> Endpoint<'a> {
    fn new(state: &'a WorldState, id: ColliderId) -> Result<Self, PhysicsError> {
        let collider = state.colliders.get(state.collider_index(id)?);
        let body = state.bodies.get(state.bodies.index(collider.body)?);
        Ok(Self { collider, body })
    }

    fn geometry_revision(&self) -> [u32; 2] {
        [self.collider.shape_revision, self.body.teleport_revision]
    }
}

impl Observed {
    fn new(manifold: ContactManifold2d, ends: &[Endpoint<'_>; 2]) -> Self {
        Self {
            pair: manifold.pair,
            bodies: std::array::from_fn(|i| BodyId {
                token: manifold.pair.a.token,
                local: ends[i].collider.body,
            }),
            kind: manifold.kind,
            geometry: std::array::from_fn(|i| ends[i].geometry_revision()),
        }
    }

    fn ended(self, reason: ContactEndReason2d) -> ContactEnd2d {
        ContactEnd2d {
            pair: self.pair,
            bodies: self.bodies,
            kind: self.kind,
            reason,
        }
    }

    fn absence(self, state: &WorldState) -> Result<ContactEndReason2d, PhysicsError> {
        use ContactEndReason2d::*;
        let ends = match (
            Endpoint::new(state, self.pair.a),
            Endpoint::new(state, self.pair.b),
        ) {
            (Ok(a), Ok(b)) => [a, b],
            (Err(PhysicsError::StaleIdentity), _) | (_, Err(PhysicsError::StaleIdentity)) => {
                return Ok(Removed);
            }
            (Err(error), _) | (_, Err(error)) => return Err(error),
        };
        let [a, b] = ends.each_ref().map(|end| end.collider.desc);
        let kind = if a.sensor || b.sensor {
            ContactKind::Sensor
        } else {
            ContactKind::Physical
        };
        Ok(if !a.filter.allows_pair(b.filter) {
            Filtered
        } else if self.kind != kind {
            KindChanged
        } else if self.geometry != ends.each_ref().map(Endpoint::geometry_revision) {
            GeometryChanged
        } else {
            Separated
        })
    }
}

#[derive(Clone)]
struct Span {
    tick: u64,
    contacts: Range<usize>,
    ended: Range<usize>,
}

#[derive(Default)]
pub(in crate::physics) struct DetailHistory {
    active: Vec<Observed>,
    pending: Vec<Observed>,
    staged_contacts: Vec<DetailedContact2d>,
    staged_ends: Vec<ContactEnd2d>,
    contacts: Vec<DetailedContact2d>,
    ends: Vec<ContactEnd2d>,
    spans: Vec<Span>,
    #[cfg(test)]
    limit: Option<usize>,
    #[cfg(test)]
    pub(super) panic_on_stage: bool,
}

impl DetailHistory {
    pub(in crate::physics) fn copy_persistent(
        &self,
        token: std::num::NonZeroU64,
    ) -> Result<Self, PhysicsError> {
        use crate::physics::snapshot::{copy_slice, retoken_bodies, retoken_pair};
        let mut result = Self {
            active: copy_slice(&self.active)?,
            contacts: copy_slice(&self.contacts)?,
            ends: copy_slice(&self.ends)?,
            spans: copy_slice(&self.spans)?,
            ..Self::default()
        };
        for record in &mut result.active {
            retoken_pair(&mut record.pair, token);
            retoken_bodies(&mut record.bodies, token);
        }
        for record in &mut result.contacts {
            retoken_pair(&mut record.manifold.pair, token);
            retoken_bodies(&mut record.bodies, token);
        }
        for record in &mut result.ends {
            retoken_pair(&mut record.pair, token);
            retoken_bodies(&mut record.bodies, token);
        }
        Ok(result)
    }

    pub(in crate::physics) fn persistent_bytes(&self) -> usize {
        self.active.len() * size_of::<Observed>()
            + self.contacts.len() * size_of::<DetailedContact2d>()
            + self.ends.len() * size_of::<ContactEnd2d>()
            + self.spans.len() * size_of::<Span>()
    }

    pub(super) fn stage(
        &mut self,
        state: &WorldState,
        contacts: &[ContactManifold2d],
        rule: RestitutionCombine2d,
        append: bool,
    ) -> Result<(), PhysicsError> {
        #[cfg(test)]
        if self.panic_on_stage {
            self.panic_on_stage = false;
            panic!("injected detailed contact stage panic");
        }
        self.discard_staging();
        let limit = MAX_DETAILED_RECORDS;
        #[cfg(test)]
        let limit = self.limit.unwrap_or(limit);
        let retained_contacts = if append { self.contacts.len() } else { 0 };
        let retained_ends = if append { self.ends.len() } else { 0 };
        let remaining_ends = limit
            .checked_sub(retained_ends)
            .ok_or(PhysicsError::EventLimit("detailed endings"))?;
        let spans = if append { self.spans.len() + 1 } else { 1 };
        reserve(
            &mut self.pending,
            contacts.len(),
            limit,
            "detailed active pairs",
        )?;
        reserve(
            &mut self.staged_contacts,
            contacts.len(),
            limit,
            "staged detailed contacts",
        )?;
        reserve(
            &mut self.contacts,
            retained_contacts + contacts.len(),
            limit,
            "delivered detailed contacts",
        )?;
        reserve(&mut self.spans, spans, MAX_BATCHES, "detailed tick batches")?;

        let mut old = self.active.iter().copied().peekable();
        let mut end = |entry, reason| {
            let needed = self.staged_ends.len() + 1;
            reserve(
                &mut self.staged_ends,
                needed,
                remaining_ends,
                "detailed endings",
            )?;
            self.staged_ends.push(Observed::ended(entry, reason));
            Ok::<_, PhysicsError>(())
        };
        for &manifold in contacts {
            while old.peek().is_some_and(|entry| entry.pair < manifold.pair) {
                let entry = old.next().unwrap();
                end(entry, entry.absence(state)?)?;
            }
            let endpoints = [
                Endpoint::new(state, manifold.pair.a)?,
                Endpoint::new(state, manifold.pair.b)?,
            ];
            let current = Observed::new(manifold, &endpoints);
            let phase = if let Some(entry) = old.next_if(|entry| entry.pair == current.pair) {
                if entry.kind != current.kind {
                    end(entry, ContactEndReason2d::KindChanged)?;
                    ContactPhase2d::Started
                } else if entry.geometry != current.geometry {
                    ContactPhase2d::GeometryChanged
                } else {
                    ContactPhase2d::Persisting
                }
            } else {
                ContactPhase2d::Started
            };
            self.pending.push(current);
            self.staged_contacts
                .push(observe(manifold, current, &endpoints, phase, rule));
        }
        for entry in old {
            end(entry, entry.absence(state)?)?;
        }
        reserve(
            &mut self.ends,
            retained_ends + self.staged_ends.len(),
            limit,
            "delivered detailed endings",
        )
    }

    pub(super) fn finish_solve(&mut self, constraints: &Constraints) {
        let mut groups = constraints.groups.iter();
        for detail in &mut self.staged_contacts {
            if detail.manifold.kind == ContactKind::Physical {
                let group = groups.next().expect("physical manifold owns one group");
                debug_assert_eq!(
                    group.ids,
                    [detail.manifold.pair.a.local, detail.manifold.pair.b.local]
                );
                for (point, row) in detail
                    .motion
                    .iter_mut()
                    .zip(&constraints.rows[group.first..group.first + group.len])
                {
                    point.solved_impulse = Some(SolvedContactImpulse2d {
                        normal: row.impulse.normal,
                        tangent: row.impulse.tangent,
                        target_normal_speed: row.target,
                    });
                }
            }
        }
        debug_assert!(groups.next().is_none());
    }

    pub(super) fn commit(&mut self, tick: u64, append: bool) {
        if !append {
            self.contacts.clear();
            self.ends.clear();
            self.spans.clear();
        }
        let start = self.contacts.len();
        let end = self.ends.len();
        self.contacts.extend_from_slice(&self.staged_contacts);
        self.ends.extend_from_slice(&self.staged_ends);
        self.spans.push(Span {
            tick,
            contacts: start..self.contacts.len(),
            ended: end..self.ends.len(),
        });
        std::mem::swap(&mut self.active, &mut self.pending);
        self.discard_staging();
    }

    pub(super) fn discard_staging(&mut self) {
        self.pending.clear();
        self.staged_contacts.clear();
        self.staged_ends.clear();
    }

    fn storage(&self) -> DetailedContactStorage2d {
        DetailedContactStorage2d {
            active_pairs: self.active.len(),
            delivered_contacts: self.contacts.len(),
            delivered_endings: self.ends.len(),
            batches: self.spans.len(),
            reserved_bytes: (self.active.capacity() + self.pending.capacity())
                * size_of::<Observed>()
                + (self.contacts.capacity() + self.staged_contacts.capacity())
                    * size_of::<DetailedContact2d>()
                + (self.ends.capacity() + self.staged_ends.capacity()) * size_of::<ContactEnd2d>()
                + self.spans.capacity() * size_of::<Span>(),
        }
    }
}

fn observe(
    manifold: ContactManifold2d,
    current: Observed,
    ends: &[Endpoint<'_>; 2],
    phase: ContactPhase2d,
    rule: RestitutionCombine2d,
) -> DetailedContact2d {
    let motion = point_motion(manifold, ends.each_ref().map(|end| end.body));
    let material = (manifold.kind == ContactKind::Physical).then(|| {
        let [a, b] = ends.each_ref().map(|end| end.collider.desc.material);
        let (friction, restitution) = contact_coefficients(a, b, rule);
        EffectiveContactMaterial2d {
            friction,
            restitution,
        }
    });
    DetailedContact2d {
        manifold,
        bodies: current.bodies,
        phase,
        material,
        motion,
    }
}

pub(super) fn point_motion(
    manifold: ContactManifold2d,
    bodies: [&Body; 2],
) -> [ContactPointMotion2d; 2] {
    let mut motion = [ContactPointMotion2d::default(); 2];
    let normal = Vec2::from(manifold.normal);
    for (point, motion) in manifold.points().iter().zip(&mut motion) {
        let a = Vec2::from(point.witness_a);
        let midpoint = a + (Vec2::from(point.witness_b) - a) * 0.5;
        let arms = bodies.map(|body| midpoint - Vec2::from(body.pose.position));
        let velocity = relative(bodies, arms);
        *motion = ContactPointMotion2d {
            relative_velocity: velocity.into(),
            normal_speed: velocity.dot(normal),
            tangent_speed: velocity.dot(normal.perp()),
            solved_impulse: None,
        };
    }
    motion
}

impl PhysicsWorld2d {
    /// Enable independent detailed contact observation. Disabling releases its buffers.
    pub fn set_detailed_contact_tracking(&mut self, enabled: bool) {
        if enabled {
            self.contact_details
                .get_or_insert_with(DetailHistory::default);
        } else {
            self.contact_details = None;
        }
    }

    /// Read the last successful tick or runtime delivery window without draining it.
    pub fn detailed_contact_batches(&self) -> impl Iterator<Item = DetailedContactBatch2d<'_>> {
        self.contact_details.iter().flat_map(|history| {
            history.spans.iter().map(|span| DetailedContactBatch2d {
                tick: span.tick,
                contacts: &history.contacts[span.contacts.clone()],
                ended: &history.ends[span.ended.clone()],
            })
        })
    }

    pub fn detailed_contact_storage(&self) -> Option<DetailedContactStorage2d> {
        self.contact_details.as_ref().map(DetailHistory::storage)
    }
}

#[cfg(test)]
mod tests;
