use std::mem::size_of;

use crate::body::{Body, disjoint};
use crate::contract::Pair;
use crate::manifold::Manifold;
use crate::math::Vec2;
use crate::response::apply;
use crate::solver::{Endpoint, Impulses, Key, Row};
use crate::{Error, MAX_POINTS, reserve};

const ANCHOR_LIMIT: f64 = 0.025;
const NORMAL_DOT_LIMIT: f64 = 0.98;

#[derive(Clone, Copy)]
struct Entry {
    key: Key,
    anchors: [Vec2; 2],
    normal: Vec2,
    endpoints: [Endpoint; 2],
    impulses: Impulses,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hit: usize,
    pub miss: usize,
    pub rejected: usize,
    pub invalidated: usize,
}

#[derive(Default)]
pub struct Cache {
    entries: Vec<Entry>,
    next: Vec<Entry>,
}

fn continuous(old: [Vec2; 2], old_n: Vec2, new: [Vec2; 2], n: Vec2) -> bool {
    old_n.dot(n) >= NORMAL_DOT_LIMIT
        && old.into_iter().zip(new).all(|(a, b)| {
            let delta = a - b;
            delta.dot(delta) <= ANCHOR_LIMIT * ANCHOR_LIMIT
        })
}

impl Cache {
    pub fn recover(&self, rows: &mut [Row]) -> CacheStats {
        let mut stats = CacheStats::default();
        for row in rows {
            let Ok(i) = self
                .entries
                .binary_search_by_key(&row.key, |entry| entry.key)
            else {
                stats.miss += 1;
                continue;
            };
            let entry = self.entries[i];
            if row.target > 0.0
                || entry.endpoints != row.endpoints
                || !continuous(entry.anchors, entry.normal, row.anchors, row.normal)
            {
                stats.rejected += 1;
                continue;
            }
            let normal = entry.impulses.normal.max(0.0);
            let bound = row.friction * normal;
            let tangent = entry.impulses.tangent * entry.normal.perp().dot(row.normal.perp());
            row.impulse = Impulses {
                normal,
                tangent: tangent.clamp(-bound, bound),
            };
            stats.hit += 1;
        }
        stats
    }

    pub fn apply(rows: &[Row], bodies: &mut [Body]) -> Result<f64, Error> {
        let mut work = 0.0;
        for row in rows {
            if row.impulse != Impulses::default() {
                let [a, b] = disjoint(bodies, row.indices)?;
                let impulse =
                    row.normal * row.impulse.normal + row.normal.perp() * row.impulse.tangent;
                work += apply(a, b, row.arms, impulse);
            }
        }
        Ok(work)
    }

    pub fn begin_update(&mut self, count: usize) -> Result<(), Error> {
        if count > MAX_POINTS {
            return Err(Error::Limit("cache entries"));
        }
        self.next.clear();
        reserve(&mut self.next, count)
    }

    pub fn keep_manifold(
        &mut self,
        rows: &[Row],
        pair: Pair,
        a: &Body,
        b: &Body,
        manifold: Manifold,
    ) {
        for point in manifold.points() {
            let key = Key {
                pair,
                features: point.features,
                revisions: [a.shape_revision, b.shape_revision],
            };
            let row = rows.iter().find(|r| r.key == key);
            if let Some(r) = row.filter(|r| {
                continuous(
                    r.anchors,
                    r.normal,
                    [a.pose.local(point.a), b.pose.local(point.b)],
                    manifold.normal,
                )
            }) {
                self.keep_row(r);
            }
        }
    }

    // The prepared performance workload uses unchanged poses and features.
    // Integrated steps call keep_manifold to verify actual continuation.
    pub fn keep_row(&mut self, row: &Row) {
        self.next.push(Entry {
            key: row.key,
            normal: row.normal,
            anchors: row.anchors,
            endpoints: row.endpoints,
            impulses: row.impulse,
        });
    }

    pub fn finish_update(&mut self) -> usize {
        self.next.sort_unstable_by_key(|e| e.key);
        let invalid = self
            .entries
            .iter()
            .filter(|e| self.next.binary_search_by_key(&e.key, |n| n.key).is_err())
            .count();
        std::mem::swap(&mut self.entries, &mut self.next);
        self.next.clear();
        invalid
    }

    pub fn remove(&mut self, id: crate::contract::ColliderId) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|e| e.key.pair.0 != id && e.key.pair.1 != id);
        before - self.entries.len()
    }

    pub fn bytes(&self) -> (usize, usize) {
        (
            self.entries.len() * size_of::<Entry>(),
            (self.entries.capacity() + self.next.capacity()) * size_of::<Entry>(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::BodyKind;
    use crate::response::tests::{disk, near};
    use crate::solver::{Input, Preparation, geometry, solve};

    fn prep(bodies: &[Body; 2]) -> Preparation {
        let mut p = Preparation::default();
        let m = geometry(&bodies[0], &bodies[1]).unwrap().unwrap();
        p.order(&[Input::new(bodies[0].id, bodies[1].id, m)], false, false)
            .unwrap();
        p.resolve(bodies).unwrap();
        p.prepare(bodies).unwrap();
        p
    }

    #[test]
    fn cache_keys_stamps_anchor_continuity_impact_and_separation() {
        let mut initial = [
            disk(1, BodyKind::Dynamic, 0.0, 1.0),
            disk(2, BodyKind::Static, 1.0, 1.0),
        ];
        initial[0].velocity.x = 0.5;
        let mut p = prep(&initial);
        let mut solved = initial;
        solve(&mut p.rows, &mut solved, 1).unwrap();
        let mut cache = Cache::default();
        cache.begin_update(1).unwrap();
        cache.keep_row(&p.rows[0]);
        assert_eq!(cache.finish_update(), 0);

        let mut hit = prep(&initial);
        assert_eq!(cache.recover(&mut hit.rows).hit, 1);
        near(hit.rows[0].impulse.normal, 0.5);
        let mut warm = initial;
        Cache::apply(&hit.rows, &mut warm).unwrap();
        near(warm[0].velocity.x, 0.0);

        for mutation in [0, 1, 2, 3, 4] {
            let mut changed = initial;
            match mutation {
                0 => changed[0].motion_revision += 1,
                1 => changed[0].material.friction *= 0.5,
                2 => changed[0].inv_inertia *= 0.5,
                3 => changed[0].kind = BodyKind::Kinematic,
                _ => changed[0].pose.center = Vec2::new(0.1, 0.2),
            }
            let mut r = prep(&changed);
            assert_eq!(cache.recover(&mut r.rows).rejected, 1);
        }
        for slot_reuse in [false, true] {
            let mut changed = initial;
            if slot_reuse {
                changed[0].id.generation += 1;
            } else {
                changed[0].shape_revision += 1;
            }
            assert_eq!(cache.recover(&mut prep(&changed).rows).miss, 1);
        }
        let mut impact = prep(&initial);
        impact.rows[0].target = 2.0;
        assert_eq!(cache.recover(&mut impact.rows).rejected, 1);
        cache.begin_update(0).unwrap();
        assert_eq!(cache.finish_update(), 1);
        assert_eq!(cache.recover(&mut prep(&initial).rows).miss, 1);
    }
}
