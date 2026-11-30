use std::mem::size_of;

use super::constraints::{self, Constraints, Impulse, MAX_ROWS, Stamp};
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

struct Entry {
    key: Key,
    stamps: [Stamp; 2],
    anchors: [Vec2; 2],
    normal: Vec2,
    impulse: Impulse,
}

#[derive(Default)]
pub(super) struct Cache {
    previous: Vec<Entry>,
    next: Vec<Entry>,
}

impl Cache {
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

    pub fn match_previous(&self, constraints: &mut Constraints, report: &mut StepReport) {
        for g in &constraints.groups {
            for row in &mut constraints.rows[g.first..g.first + g.len] {
                let key = Key {
                    ids: g.ids,
                    features: row.features,
                };
                let Ok(idx) = self.previous.binary_search_by_key(&key, |e| e.key) else {
                    report.cache_misses += 1;
                    continue;
                };
                let e = &self.previous[idx];
                if row.target > 0.0
                    || e.stamps != g.stamps
                    || !continuous(e.anchors, e.normal, row.anchors, g.normal)
                {
                    report.cache_rejected += 1;
                    continue;
                }
                let normal = e.impulse.normal.max(0.0);
                let bound = g.friction * normal;
                let tangent = e.impulse.tangent * e.normal.perp().dot(g.normal.perp());
                row.impulse = Impulse {
                    normal,
                    tangent: tangent.clamp(-bound, bound),
                };
                row.matched = true;
                report.cache_hits += 1;
            }
        }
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
                });
                retained += usize::from(row.matched);
            }
        }
        report.cache_invalidated = self.previous.len() - retained;
        std::mem::swap(&mut self.previous, &mut self.next);
        self.next.clear();
        Ok(())
    }
}

fn continuous(a: [Vec2; 2], na: Vec2, b: [Vec2; 2], nb: Vec2) -> bool {
    na.dot(nb) >= NORMAL_DOT
        && a.into_iter().zip(b).all(|(a, b)| {
            let diff = a - b;
            diff.dot(diff) <= ANCHOR_DISTANCE * ANCHOR_DISTANCE
        })
}
