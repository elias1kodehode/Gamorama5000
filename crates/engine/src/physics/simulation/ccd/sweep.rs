use std::mem::size_of;

use super::angular::{self, Prediction};
use super::{
    CcdStats, MAX_BODIES, MAX_SCAN_LEAVES, MAX_TESTS, MAX_VISITS, MIN_CLOSING, TIME_TIE, reserve,
};
use crate::physics::collision::query::{shapes_overlap, translation_entry};
use crate::physics::collision::swept::SweptTree;
use crate::physics::geometry::{self, Aabb, Shape, Vec2};
use crate::physics::storage::LocalId;
use crate::physics::{
    BodyKind, ColliderDesc2d, ColliderId, ColliderPair, CollisionFilter2d, ContactManifold2d,
    PhysicsError, PhysicsWorld2d,
};

#[derive(Clone, Copy)]
pub(in crate::physics::simulation) struct Motion {
    pub id: ColliderId,
    pub row: usize,
    pub kind: BodyKind,
    pub shape: Shape,
    pub bounds: Aabb,
    pub linear: Vec2,
    pub angle: f64,
    pub angular: f64,
    filter: CollisionFilter2d,
    pub sensor: bool,
    enabled: bool,
}

impl Motion {
    pub(in crate::physics::simulation) fn can_observe(self, other: Self) -> bool {
        self.id != other.id
            && (self.sensor || other.sensor)
            && (self.kind != BodyKind::Static || other.kind != BodyKind::Static)
            && self.filter.allows_pair(other.filter)
    }
    pub(super) fn can_hit(self, other: Self) -> bool {
        self.id != other.id
            && !self.sensor
            && !other.sensor
            && (self.kind == BodyKind::Dynamic || other.kind == BodyKind::Dynamic)
            && self.filter.allows_pair(other.filter)
    }

    pub(super) fn current_shape(self, world: &PhysicsWorld2d) -> Result<Shape, PhysicsError> {
        if self.kind == BodyKind::Static {
            return Ok(self.shape);
        }
        let collider = world.colliders.get(world.collider_index(self.id)?);
        geometry::shape(world.bodies.get(self.row).pose, collider.desc.shape)
    }
}

pub(in crate::physics::simulation) fn pair(a: ColliderId, b: ColliderId) -> ColliderPair {
    ColliderPair {
        a: a.min(b),
        b: a.max(b),
    }
}

#[derive(Default)]
pub(in crate::physics::simulation) struct Sweeps {
    pub tree: SweptTree,
    movers: Vec<Mover>,
    motions: Vec<Motion>,
    candidates: Vec<ColliderPair>,
    angular_candidates: Vec<ColliderPair>,
    hits: Vec<(f64, ColliderPair, bool)>,
    pub selected: Vec<ColliderPair>,
}

struct Mover {
    id: LocalId,
    owner: LocalId,
    row: usize,
    desc: ColliderDesc2d,
}

impl Sweeps {
    pub fn index_movers(&mut self, world: &PhysicsWorld2d) -> Result<(), PhysicsError> {
        self.movers.clear();
        for (row, (owner, body)) in world.bodies.iter().enumerate() {
            if body.kind != BodyKind::Static
                && let Some(id) = body.collider
            {
                let desc = world.colliders.get(world.colliders.index(id)?).desc;
                let needed = self.movers.len() + 1;
                reserve(&mut self.movers, needed, MAX_BODIES, "CCD moving colliders")?;
                self.movers.push(Mover {
                    id,
                    owner,
                    row,
                    desc,
                });
            }
        }
        self.movers.sort_unstable_by_key(|mover| mover.id);
        Ok(())
    }

    pub fn has_motion(&self, world: &PhysicsWorld2d) -> bool {
        self.movers.iter().any(|mover| {
            let body = world.bodies.get(mover.row);
            body.velocity.linear != [0.0; 2] || body.velocity.angular != 0.0
        })
    }

    pub fn prepare(
        &mut self,
        world: &PhysicsWorld2d,
        enabled: &[LocalId],
        affected: &[LocalId],
        left: f64,
    ) -> Result<(), PhysicsError> {
        self.motions.clear();
        reserve(
            &mut self.motions,
            self.movers.len(),
            MAX_BODIES,
            "CCD swept colliders",
        )?;
        for &Mover {
            id,
            owner,
            row,
            desc,
        } in &self.movers
        {
            let body = world.bodies.get(row);
            let shape = geometry::shape(body.pose, desc.shape)?;
            let angular = if matches!(shape, Shape::Box(_)) {
                body.velocity.angular
            } else {
                0.0
            };
            let linear = Vec2::from(body.velocity.linear);
            self.motions.push(Motion {
                id: ColliderId {
                    token: world.token,
                    local: id,
                },
                row,
                kind: body.kind,
                shape,
                linear,
                angle: body.pose.angle,
                angular,
                bounds: shape.swept_aabb(linear * left, angular * left),
                filter: desc.filter,
                sensor: desc.sensor,
                enabled: enabled.binary_search(&owner).is_ok()
                    || affected.binary_search(&owner).is_ok(),
            });
        }
        self.tree.rebuild(
            self.motions.iter().map(|m| (m.id.local, m.bounds)),
            self.motions.len(),
        )
    }

    pub fn motion(&self, world: &PhysicsWorld2d, id: LocalId) -> Result<Motion, PhysicsError> {
        lookup(world, &self.motions, id)
    }

    pub fn candidates(
        &mut self,
        world: &PhysicsWorld2d,
        stats: &mut CcdStats,
    ) -> Result<(), PhysicsError> {
        self.candidates.clear();
        self.angular_candidates.clear();
        for &moving in self.motions.iter().filter(|m| m.enabled && !m.sensor) {
            let limit = MAX_VISITS - stats.tree_visits;
            let visits = search(world, &self.tree, moving.bounds, limit, |id| {
                count_leaf(stats)?;
                let other = lookup(world, &self.motions, id)?;
                if !moving.can_hit(other)
                    || (other.enabled && other.id < moving.id)
                    || !moving.bounds.overlaps(other.bounds)
                {
                    return Ok(());
                }
                if stats.candidates == MAX_TESTS {
                    return Err(PhysicsError::SimulationLimit("CCD candidate pairs"));
                }
                stats.candidates += 1;
                let queue = if moving.angular != 0.0 || other.angular != 0.0 {
                    stats.rotating_candidates += 1;
                    &mut self.angular_candidates
                } else {
                    &mut self.candidates
                };
                reserve(queue, queue.len() + 1, MAX_TESTS, "CCD candidate queue")?;
                queue.push(pair(moving.id, other.id));
                Ok(())
            })?;
            stats.tree_visits += visits;
        }
        Ok(())
    }

    pub fn predict(
        &mut self,
        world: &PhysicsWorld2d,
        left: f64,
        minimum: f64,
        solved: &[ContactManifold2d],
        prune: bool,
        stats: &mut CcdStats,
    ) -> Result<Option<f64>, PhysicsError> {
        self.hits.clear();
        self.selected.clear();
        let mut earliest = f64::INFINITY;
        for &pair in &self.candidates {
            let a = self.motion(world, pair.a.local)?;
            let b = self.motion(world, pair.b.local)?;
            let relative = a.linear - b.linear;
            let displacement = relative * left;
            if displacement.length() <= minimum {
                continue;
            }
            stats.toi_tests += 1;
            if shapes_overlap(a.shape, b.shape) {
                stats.initial_overlaps += 1;
                continue;
            }
            let Some((fraction, outward)) = translation_entry(a.shape, b.shape, displacement)
            else {
                continue;
            };
            if outward.is_some_and(|normal| relative.dot(normal) >= -MIN_CLOSING) {
                continue;
            }
            let time = fraction * left;
            if time <= earliest + TIME_TIE {
                earliest = earliest.min(time);
                let needed = self.hits.len() + 1;
                reserve(&mut self.hits, needed, MAX_TESTS, "CCD predicted impacts")?;
                self.hits.push((time, pair, false));
            }
        }
        let mut unresolved = None::<(f64, PhysicsError)>;
        let angular_end = left.min(earliest + angular::MAX_TIME_ERROR);
        for &pair in &self.angular_candidates {
            let a = self.motion(world, pair.a.local)?;
            let b = self.motion(world, pair.b.local)?;
            let was_solved = solved.binary_search_by_key(&pair, |m| m.pair).is_ok();
            // A later candidate must still take part in the simultaneous
            // test. Only exclude it after proving the entire tie window clear.
            let prefix = prune
                .then(|| (earliest + angular::MAX_TIME_ERROR).next_up())
                .filter(|cutoff| *cutoff < angular_end);
            match angular::predict(
                a,
                b,
                (angular_end, left, prefix),
                minimum,
                was_solved,
                stats,
            )? {
                Prediction::Clear => {}
                Prediction::Unresolved { from, error } => {
                    if unresolved.as_ref().is_none_or(|(t, _)| from < *t) {
                        unresolved = Some((from, error));
                    }
                }
                Prediction::Hit(time) => {
                    earliest = earliest.min(time);
                    let needed = self.hits.len() + 1;
                    reserve(&mut self.hits, needed, MAX_TESTS, "CCD predicted impacts")?;
                    self.hits.push((time, pair, true));
                }
            }
        }
        if let Some((from, error)) = unresolved
            && from <= earliest + TIME_TIE
        {
            return Err(error);
        }
        if !earliest.is_finite() {
            return Ok(None);
        }
        reserve(
            &mut self.selected,
            self.hits.len(),
            MAX_TESTS,
            "CCD simultaneous impacts",
        )?;
        for &(time, pair, angular) in &self.hits {
            if time <= earliest + TIME_TIE
                || (angular
                    && time <= earliest + angular::MAX_TIME_ERROR
                    && angular::overlaps_at(
                        self.motion(world, pair.a.local)?,
                        self.motion(world, pair.b.local)?,
                        earliest,
                    ))
            {
                // An angular witness can lag a genuine simultaneous touch
                // at a cut chosen by another pair. Include actual overlaps
                // before they become initial contacts on the next segment.
                self.selected.push(pair);
            }
        }
        self.selected.sort_unstable();
        Ok(Some(earliest))
    }

    pub fn reserved_bytes(&self) -> usize {
        self.tree.reserved_bytes()
            + self.movers.capacity() * size_of::<Mover>()
            + self.motions.capacity() * size_of::<Motion>()
            + (self.candidates.capacity()
                + self.angular_candidates.capacity()
                + self.selected.capacity())
                * size_of::<ColliderPair>()
            + self.hits.capacity() * size_of::<(f64, ColliderPair, bool)>()
    }
}

fn lookup(world: &PhysicsWorld2d, motions: &[Motion], id: LocalId) -> Result<Motion, PhysicsError> {
    if let Ok(index) = motions.binary_search_by_key(&id, |m| m.id.local) {
        return Ok(motions[index]);
    }
    let collider = world.colliders.get(world.colliders.index(id)?);
    let row = world.bodies.index(collider.body)?;
    if world.bodies.get(row).kind != BodyKind::Static {
        return Err(PhysicsError::CollisionIntegrity("missing CCD motion proxy"));
    }
    let shape = world.detection.cached_shape(id)?;
    Ok(Motion {
        id: ColliderId {
            token: world.token,
            local: id,
        },
        row,
        kind: BodyKind::Static,
        shape,
        bounds: shape.aabb(),
        linear: Vec2::ZERO,
        angle: world.bodies.get(row).pose.angle,
        angular: 0.0,
        filter: collider.desc.filter,
        sensor: collider.desc.sensor,
        enabled: false,
    })
}

pub(in crate::physics::simulation) fn search(
    world: &PhysicsWorld2d,
    swept: &SweptTree,
    bounds: Aabb,
    limit: usize,
    mut leaf: impl FnMut(LocalId) -> Result<(), PhysicsError>,
) -> Result<usize, PhysicsError> {
    let visits = world
        .detection
        .search_static(bounds, limit, &mut leaf)
        .map_err(|error| match error {
            PhysicsError::QueryLimit(_) => {
                PhysicsError::SimulationLimit("CCD static tree traversal")
            }
            error => error,
        })?;
    Ok(visits + swept.search(bounds, limit - visits, leaf)?)
}

pub(super) fn count_leaf(stats: &mut CcdStats) -> Result<(), PhysicsError> {
    if stats.leaf_examinations == MAX_SCAN_LEAVES {
        return Err(PhysicsError::SimulationLimit("CCD leaf examinations"));
    }
    stats.leaf_examinations += 1;
    Ok(())
}
