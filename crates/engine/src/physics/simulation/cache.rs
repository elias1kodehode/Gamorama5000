use std::mem::size_of;

use super::constraints::{
    self, Constraints, Group, Impulse, MAX_ROWS, RESTITUTION_THRESHOLD, Row, Stamp,
};
use super::{StepReport, reserve};
use crate::physics::geometry::Vec2;
use crate::physics::storage::{Dense, LocalId};
use crate::physics::{Body, ContactFeature, PhysicsError};

const ANCHOR_DISTANCE: f64 = 0.025;
const NORMAL_DOT: f64 = 0.98;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    ids: [LocalId; 2],
    features: [ContactFeature; 2],
}

#[derive(Clone)]
struct Entry {
    key: Key,
    stamps: [Stamp; 2],
    anchors: [Vec2; 2],
    normal: Vec2,
    impulse: Impulse,
    zero_restitution_target: bool,
}

#[derive(Default)]
pub(super) struct Cache {
    previous: Vec<Entry>,
    next: Vec<Entry>,
}

impl Cache {
    #[cfg(test)]
    pub(super) fn compare_replay(&self, other: &Self) {
        assert_eq!(self.previous.len(), other.previous.len());
        for (a, b) in self.previous.iter().zip(&other.previous) {
            assert!(a.key == b.key && a.stamps == b.stamps);
            let bits = |entry: &Entry| {
                [
                    entry.anchors[0].x,
                    entry.anchors[0].y,
                    entry.anchors[1].x,
                    entry.anchors[1].y,
                    entry.normal.x,
                    entry.normal.y,
                    entry.impulse.normal,
                    entry.impulse.tangent,
                ]
                .map(f64::to_bits)
            };
            assert_eq!(bits(a), bits(b));
            assert_eq!(a.zero_restitution_target, b.zero_restitution_target);
        }
    }

    pub(super) fn copy_persistent(&self) -> Result<Self, PhysicsError> {
        Ok(Self {
            previous: crate::physics::snapshot::copy_slice(&self.previous)?,
            next: Vec::new(),
        })
    }

    pub fn reserve_next(&mut self, rows: usize) -> Result<(), PhysicsError> {
        self.next.clear();
        reserve(&mut self.next, rows, MAX_ROWS, "contact cache entries")
    }

    pub fn clear(&mut self) {
        self.previous.clear();
        self.next.clear();
    }

    pub fn bytes(&self) -> (usize, usize) {
        (
            self.previous.len() * size_of::<Entry>(),
            self.reserved_bytes(),
        )
    }

    pub fn reserved_bytes(&self) -> usize {
        (self.previous.capacity() + self.next.capacity()) * size_of::<Entry>()
    }

    pub fn match_previous(
        &self,
        constraints: &mut Constraints,
        bodies: &Dense<Body>,
        gravity: Vec2,
        dt: f64,
        report: &mut StepReport,
    ) {
        for g in &constraints.groups {
            let rows = &mut constraints.rows[g.first..g.first + g.len];
            if let [first, second] = rows
                && (first.target > 0.0) != (second.target > 0.0)
            {
                let (impact, support) = if first.target > 0.0 {
                    (first, second)
                } else {
                    (second, first)
                };
                // Match the support row first so classification shares its lookup
                // and continuity checks. Matching stages impulses in scratch only.
                if self.match_row(g, support, report).is_some_and(|entry| {
                    entry.zero_restitution_target && entry.impulse.normal > 0.0
                }) {
                    let [a, b] = g.inverse.map(|v| if v.mass > 0.0 { 1.0 } else { 0.0 });
                    let gravity_closing = -((gravity.dot(g.normal) * (b - a)) * dt);
                    if gravity_closing > 0.0 {
                        let endpoints = g.indices.map(|i| bodies.get(i));
                        let closing = constraints::closing_speed(endpoints, impact.arms, g.normal);
                        if closing - gravity_closing <= RESTITUTION_THRESHOLD {
                            impact.target = 0.0;
                        }
                    }
                }
                self.match_row(g, impact, report);
            } else {
                for row in rows {
                    self.match_row(g, row, report);
                }
            }
        }
    }

    #[inline]
    fn match_row(&self, group: &Group, row: &mut Row, report: &mut StepReport) -> Option<&Entry> {
        let key = Key {
            ids: group.ids,
            features: row.features,
        };
        let Ok(idx) = self.previous.binary_search_by_key(&key, |e| e.key) else {
            report.cache_misses += 1;
            return None;
        };
        let entry = &self.previous[idx];
        if row.target > 0.0
            || entry.stamps != group.stamps
            || !continuous(entry.anchors, entry.normal, row.anchors, group.normal)
        {
            report.cache_rejected += 1;
            return None;
        }
        let normal = entry.impulse.normal.max(0.0);
        let bound = group.friction * normal;
        let tangent = entry.impulse.tangent * entry.normal.perp().dot(group.normal.perp());
        row.impulse = Impulse {
            normal,
            tangent: tangent.clamp(-bound, bound),
        };
        row.matched = true;
        report.cache_hits += 1;
        Some(entry)
    }

    pub fn warm(constraints: &Constraints, bodies: &mut Dense<Body>) -> Result<(), PhysicsError> {
        for g in &constraints.groups {
            let [a, b] = constraints::endpoints(bodies, g.indices)?;
            for row in &constraints.rows[g.first..g.first + g.len] {
                if row.impulse != Impulse::default() {
                    let impulse =
                        g.normal * row.impulse.normal + g.normal.perp() * row.impulse.tangent;
                    constraints::apply([a, b], g.inverse, row.arms, impulse);
                }
            }
        }
        Ok(())
    }

    pub fn refresh(
        &mut self,
        constraints: &Constraints,
        bodies: &Dense<Body>,
        report: &mut StepReport,
    ) -> Result<(), PhysicsError> {
        let mut retained = 0;
        for g in &constraints.groups {
            let poses = g.indices.map(|row| bodies.get(row).pose);
            report.cache_geometry_checks += 1;
            let Some(current) = g.manifold(poses)? else {
                continue;
            };
            // Iterate the prepared rows so the next cache is already in the
            // canonical order required by the following lookup.
            for row in &constraints.rows[g.first..g.first + g.len] {
                let Some(point) = current.points().iter().find(|p| p.features == row.features)
                else {
                    continue;
                };
                let anchors = [
                    constraints::local_point(poses[0], point.a),
                    constraints::local_point(poses[1], point.b),
                ];
                if !continuous(row.anchors, g.normal, anchors, current.normal) {
                    continue;
                }
                self.next.push(Entry {
                    key: Key {
                        ids: g.ids,
                        features: row.features,
                    },
                    stamps: g.stamps,
                    anchors: row.anchors,
                    normal: g.normal,
                    impulse: row.impulse,
                    zero_restitution_target: row.target == 0.0,
                });
                retained += usize::from(row.matched);
            }
        }
        report.cache_invalidated = self.previous.len() - retained;
        Ok(())
    }

    pub(super) fn remove_affected(&mut self, affected: &[LocalId]) {
        self.next.retain(|entry| {
            entry
                .stamps
                .iter()
                .all(|stamp| affected.binary_search(&stamp.owner).is_err())
        });
    }

    pub(super) fn commit_next(&mut self) {
        std::mem::swap(&mut self.previous, &mut self.next);
        self.next.clear();
    }

    pub(super) fn discard_next(&mut self) {
        self.next.clear();
    }
}

fn continuous(a: [Vec2; 2], na: Vec2, b: [Vec2; 2], nb: Vec2) -> bool {
    na.dot(nb) >= NORMAL_DOT
        && a.into_iter().zip(b).all(|(a, b)| {
            let diff = a - b;
            diff.dot(diff) <= ANCHOR_DISTANCE * ANCHOR_DISTANCE
        })
}

#[cfg(test)]
mod tests;
