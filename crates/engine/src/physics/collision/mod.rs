use std::mem::size_of;
use std::time::{Duration, Instant};

use super::geometry::{self, Aabb, Feature, Manifold, Shape};
use super::storage::LocalId;
use super::{BodyKind, ColliderId, CollisionFilter2d, PhysicsError, PhysicsWorld2d, Pose2d};

pub mod query;
pub(super) mod swept;
#[cfg(test)]
mod tests;
mod tree;
use tree::{NONE, Tree, Update};

const MAX_COLLIDERS: usize = 100_000;
const MAX_SLOTS: usize = 262_144;
const MAX_PAIRS: usize = 262_144;
const MAX_POINTS: usize = MAX_PAIRS * 2;

#[derive(Clone, Copy)]
struct Limits {
    visits: u64,
    raw: u64,
    candidates: usize,
    manifolds: usize,
    points: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            visits: 20_000_000,
            raw: 5_000_000,
            candidates: MAX_PAIRS,
            manifolds: MAX_PAIRS,
            points: MAX_POINTS,
        }
    }
}

/// Canonically ordered full collider identities from one detection pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColliderPair {
    pub a: ColliderId,
    pub b: ColliderId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactKind {
    Physical,
    Sensor,
}

/// A distinct surface witness on each collider with signed separation in meters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContactPoint2d {
    pub witness_a: [f64; 2],
    pub witness_b: [f64; 2],
    pub separation: f64,
    pub features: [Feature; 2],
}

/// A completed narrow-phase contact. The unit normal is oriented A to B.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ContactManifold2d {
    pub pair: ColliderPair,
    pub kind: ContactKind,
    pub normal: [f64; 2],
    points: [ContactPoint2d; 2],
    count: usize,
}

impl ContactManifold2d {
    /// One or two points in lexicographic feature-pair order.
    pub fn points(&self) -> &[ContactPoint2d] {
        &self.points[..self.count]
    }

    pub(super) fn from_geometry(
        pair: ColliderPair,
        kind: ContactKind,
        manifold: Manifold,
    ) -> Result<Self, PhysicsError> {
        let count = manifold.points().len();
        let normal = manifold.normal;
        let mut points = [ContactPoint2d::default(); 2];
        for (out, p) in points.iter_mut().zip(manifold.points()) {
            let tolerance = 32.0 * f64::EPSILON * p.a.max_abs().max(p.b.max_abs()).max(1.0);
            if ((p.b - p.a).dot(normal) - p.separation).abs() > tolerance {
                return Err(PhysicsError::CollisionGeometry(
                    "inconsistent witness separation",
                ));
            }
            *out = ContactPoint2d {
                witness_a: p.a.into(),
                witness_b: p.b.into(),
                separation: p.separation,
                features: p.features,
            };
        }
        if count == 2 && points[0].features >= points[1].features {
            return Err(PhysicsError::CollisionIntegrity("contact feature ordering"));
        }
        Ok(Self {
            pair,
            kind,
            normal: normal.into(),
            points,
            count,
        })
    }
}

/// Vector byte estimates. Live geometry counts occupied records only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CollisionStorage {
    pub geometry_live: usize,
    pub geometry_reserved: usize,
    pub tree_live: usize,
    pub tree_reserved: usize,
    pub output_live: usize,
    pub output_reserved: usize,
    pub scratch_reserved: usize,
}

/// Work and storage observations for the completed detection pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CollisionStats {
    pub initial_build: bool,
    pub geometry_updates: usize,
    pub tree_inserts: usize,
    pub tree_removes: usize,
    pub retained_bounds: usize,
    pub escaped_reinsertions: usize,
    pub shrink_reinsertions: usize,
    pub tree_height: u32,
    pub node_slots: usize,
    pub live_nodes: usize,
    pub node_visits: u64,
    pub raw_leaf_encounters: u64,
    pub traversal_peak: usize,
    pub candidates: usize,
    pub narrow_rejections: usize,
    pub physical_manifolds: usize,
    pub sensor_manifolds: usize,
    pub points: usize,
    /// Peak transient bytes requested for the spatial permutation.
    pub bulk_order_bytes: usize,
    pub scratch_grew: bool,
    pub storage: CollisionStorage,
}

/// Opt-in CPU timings of the stages within production detection.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct CollisionTimings {
    pub geometry_refresh: Duration,
    pub tree_maintenance: Duration,
    pub traversal: Duration,
    pub ordering: Duration,
    pub narrow_phase: Duration,
    pub total: Duration,
}

/// Borrowed results of the current successful detection operation.
pub struct CollisionDetection<'world> {
    pub candidates: &'world [ColliderPair],
    pub contacts: &'world [ContactManifold2d],
    pub stats: CollisionStats,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Policy {
    kind: BodyKind,
    sensor: bool,
    filter: CollisionFilter2d,
}

struct Proxy {
    id: LocalId,
    body: LocalId,
    shape_revision: u32,
    pose: Pose2d,
    shape: Shape,
    bounds: Aabb,
    policy: Policy,
    leaf: u32,
}

#[derive(Default)]
pub(super) struct Detection {
    slots: Vec<Option<Proxy>>,
    updates: Vec<Proxy>,
    tree: Tree,
    initialized: bool,
    spatial_current: bool,
    // Only explicit edits to existing identities use this bounded set.
    // Structural changes and integration still request a full refresh.
    tracks_edits: bool,
    dirty: Vec<LocalId>,
    candidates: Vec<ColliderPair>,
    contacts: Vec<ContactManifold2d>,
    #[cfg(test)]
    panic_on_refresh: bool,
}

impl PhysicsWorld2d {
    /// Detect against current authoritative poses, without advancing time.
    ///
    /// Mutations require ending the result's shared borrow first.
    ///
    /// ```compile_fail
    /// use gamorama5000_engine::physics::PhysicsWorld2d;
    /// let mut world = PhysicsWorld2d::new().unwrap();
    /// let result = world.detect_collisions().unwrap();
    /// world.reserve_bodies(1).unwrap();
    /// assert!(result.contacts.is_empty());
    /// ```
    pub fn detect_collisions(&mut self) -> Result<CollisionDetection<'_>, PhysicsError> {
        self.detect(false, Limits::default())
            .map(|(result, _)| result)
    }

    /// The same detection operation with stage timing enabled.
    #[cfg(feature = "profiling")]
    pub fn detect_collisions_profiled(
        &mut self,
    ) -> Result<(CollisionDetection<'_>, CollisionTimings), PhysicsError> {
        self.detect(true, Limits::default())
    }

    /// Audit a synchronized index. Call after detection and before editing.
    #[cfg(feature = "profiling")]
    pub fn validate_collision_index(&self) -> Result<(), PhysicsError> {
        self.detection.validate(&self.state)
    }

    fn detect(
        &mut self,
        profile: bool,
        limits: Limits,
    ) -> Result<(CollisionDetection<'_>, CollisionTimings), PhysicsError> {
        let (stats, timings) = self.detect_inner(profile, limits)?;
        Ok((
            CollisionDetection {
                candidates: &self.detection.candidates,
                contacts: &self.detection.contacts,
                stats,
            },
            timings,
        ))
    }

    fn detect_inner(
        &mut self,
        profile: bool,
        limits: Limits,
    ) -> Result<(CollisionStats, CollisionTimings), PhysicsError> {
        let start = profile.then(Instant::now);
        let (stats, mut timings) = self.detection.run(&self.state, profile, limits)?;
        timings.total = elapsed(start);
        Ok((stats, timings))
    }
}

fn elapsed(start: Option<Instant>) -> Duration {
    start.map_or(Duration::ZERO, |t| t.elapsed())
}

impl Detection {
    pub(super) fn invalidate_spatial(&mut self) {
        self.spatial_current = false;
        self.tracks_edits = false;
        self.dirty.clear();
    }

    pub(super) fn invalidate_collider(&mut self, id: LocalId) {
        self.spatial_current = false;
        if self.tracks_edits && !self.dirty.contains(&id) {
            if self.dirty.len() == 16 || self.dirty.try_reserve(1).is_err() {
                self.invalidate_spatial();
            } else {
                self.dirty.push(id);
            }
        }
    }

    /// The current tree is complete when overlaid with these explicit edits.
    pub(super) fn indexed_edits(&self) -> Option<&[LocalId]> {
        self.tracks_edits.then_some(&self.dirty)
    }

    pub(super) fn search_index(
        &self,
        bounds: Aabb,
        limit: usize,
        mut leaf: impl FnMut(LocalId, Shape) -> Result<(), PhysicsError>,
    ) -> Result<usize, PhysicsError> {
        let low = bounds.min();
        let high = bounds.max();
        self.tree.search(
            limit,
            |min, max| low.x <= max.x && min.x <= high.x && low.y <= max.y && min.y <= high.y,
            |id| {
                let entry = proxy(&self.slots, id)?;
                if bounds.overlaps(entry.bounds) {
                    leaf(id, entry.shape)?;
                }
                Ok(())
            },
        )
    }

    pub(super) fn contacts(&self) -> &[ContactManifold2d] {
        &self.contacts
    }

    pub(super) fn cached_shape(&self, id: LocalId) -> Result<Shape, PhysicsError> {
        Ok(proxy(&self.slots, id)?.shape)
    }

    pub(super) fn search_static(
        &self,
        bounds: Aabb,
        limit: usize,
        mut leaf: impl FnMut(LocalId) -> Result<(), PhysicsError>,
    ) -> Result<usize, PhysicsError> {
        let low = bounds.min();
        let high = bounds.max();
        self.tree.search(
            limit,
            |min, max| low.x <= max.x && min.x <= high.x && low.y <= max.y && min.y <= high.y,
            |id| {
                if proxy(&self.slots, id)?.policy.kind == BodyKind::Static {
                    leaf(id)?;
                }
                Ok(())
            },
        )
    }

    pub(super) fn discard_output(&mut self) {
        self.candidates.clear();
        self.contacts.clear();
    }

    pub(super) fn run_for_step(
        &mut self,
        state: &super::WorldState,
        profile: bool,
    ) -> Result<(CollisionStats, CollisionTimings), PhysicsError> {
        let start = profile.then(Instant::now);
        let (stats, mut timings) = self.run(state, profile, Limits::default())?;
        timings.total = elapsed(start);
        Ok((stats, timings))
    }

    fn run(
        &mut self,
        state: &super::WorldState,
        profile: bool,
        limits: Limits,
    ) -> Result<(CollisionStats, CollisionTimings), PhysicsError> {
        self.candidates.clear();
        self.contacts.clear();
        let mut stats = CollisionStats::default();
        let mut timings = CollisionTimings::default();
        let scratch_before = self.scratch_bytes();
        let result = (|| {
            // A collision pass validates the authoritative poses even when
            // no public spatial edit is pending.
            self.synchronize(state, &mut stats, &mut timings, profile, true)?;

            let t = profile.then(Instant::now);
            let traversal = self.tree.traverse(limits, |a, b| {
                let [a, b] = [proxy(&self.slots, a)?, proxy(&self.slots, b)?];
                if eligible(a, b) && a.bounds.overlaps(b.bounds) {
                    let (a, b) = if a.id < b.id {
                        (a.id, b.id)
                    } else {
                        (b.id, a.id)
                    };
                    let needed = self.candidates.len() + 1;
                    reserve_bounded(
                        &mut self.candidates,
                        needed,
                        limits.candidates,
                        "candidate pairs",
                    )?;
                    self.candidates.push(ColliderPair {
                        a: ColliderId {
                            token: state.token,
                            local: a,
                        },
                        b: ColliderId {
                            token: state.token,
                            local: b,
                        },
                    });
                }
                Ok(())
            })?;
            timings.traversal = elapsed(t);
            stats.node_visits = traversal.visits;
            stats.raw_leaf_encounters = traversal.raw;
            stats.traversal_peak = traversal.peak;
            stats.candidates = self.candidates.len();

            let t = profile.then(Instant::now);
            self.candidates.sort_unstable();
            if self.candidates.windows(2).any(|pairs| pairs[0] >= pairs[1]) {
                return Err(PhysicsError::CollisionIntegrity("duplicate candidate pair"));
            }
            timings.ordering = elapsed(t);

            let t = profile.then(Instant::now);
            self.narrow(limits, &mut stats)?;
            timings.narrow_phase = elapsed(t);
            stats.node_slots = self.tree.node_slots();
            stats.live_nodes = self.tree.live_nodes();
            stats.tree_height = self.tree.height();
            stats.storage = self.storage(state.colliders.len());
            stats.scratch_grew = stats.storage.scratch_reserved > scratch_before;
            Ok((stats, timings))
        })();
        if matches!(result, Err(PhysicsError::CollisionIntegrity(_))) {
            *self = Self::default();
        } else if result.is_err() {
            self.candidates.clear();
            self.contacts.clear();
        }
        result
    }

    fn synchronize(
        &mut self,
        state: &super::WorldState,
        stats: &mut CollisionStats,
        timings: &mut CollisionTimings,
        profile: bool,
        check_all: bool,
    ) -> Result<(), PhysicsError> {
        let t = profile.then(Instant::now);
        let full = check_all || !self.tracks_edits;
        if let Err(error) = self.refresh(state, full) {
            *self = Self::default();
            return Err(error);
        }
        timings.geometry_refresh = elapsed(t);
        let t = profile.then(Instant::now);
        if let Err(error) = self.maintain(state, stats, full) {
            *self = Self::default();
            return Err(error);
        }
        timings.tree_maintenance = elapsed(t);
        self.spatial_current = true;
        self.tracks_edits = true;
        self.dirty.clear();
        Ok(())
    }

    fn refresh(&mut self, state: &super::WorldState, full: bool) -> Result<(), PhysicsError> {
        #[cfg(test)]
        if self.panic_on_refresh {
            self.panic_on_refresh = false;
            panic!("injected detection refresh panic");
        }
        if state.colliders.len() > MAX_COLLIDERS {
            return Err(PhysicsError::CollisionLimit("live colliders"));
        }
        self.updates.clear();
        if full {
            for (id, collider) in state.colliders.iter() {
                refresh_proxy(&mut self.slots, &mut self.updates, state, id, collider)?;
            }
        } else if !self.dirty.is_empty() {
            // Preserve the original dense refresh order when moving several leaves.
            self.dirty
                .sort_unstable_by_key(|&id| state.colliders.index(id).unwrap_or(usize::MAX));
            for &id in &self.dirty {
                let collider = state.colliders.get(state.colliders.index(id)?);
                refresh_proxy(&mut self.slots, &mut self.updates, state, id, collider)?;
            }
        }
        Ok(())
    }

    fn maintain(
        &mut self,
        state: &super::WorldState,
        stats: &mut CollisionStats,
        full: bool,
    ) -> Result<(), PhysicsError> {
        stats.geometry_updates = self.updates.len();
        if !self.initialized && !self.updates.is_empty() {
            self.tree.reserve_bulk(self.updates.len())?;
            let mut order = Vec::new();
            order.try_reserve_exact(self.updates.len())?;
            stats.bulk_order_bytes = order.capacity() * size_of::<tree::BulkLeaf>();
            for mut update in self.updates.drain(..) {
                let leaf = self.tree.add_bulk_leaf(update.id, update.bounds)?;
                update.leaf = leaf.node();
                order.push(leaf);
                let slot = update.id.slot() as usize;
                self.slots[slot] = Some(update);
            }
            self.tree.finish_bulk(&mut order);
            stats.initial_build = true;
            stats.tree_inserts = order.len();
            self.initialized = true;
            return Ok(());
        }
        if full {
            for (index, entry) in self.slots.iter_mut().enumerate() {
                if let Some(old) = entry {
                    if old.id.slot() as usize != index {
                        return Err(PhysicsError::CollisionIntegrity(
                            "misplaced cached collider",
                        ));
                    }
                    if state.colliders.index(old.id).is_err() {
                        self.tree.remove(old.leaf, old.id)?;
                        *entry = None;
                        stats.tree_removes += 1;
                    }
                }
            }
        }
        for mut update in self.updates.drain(..) {
            let slot = update.id.slot() as usize;
            update.leaf = if let Some(old) = &self.slots[slot] {
                if old.id != update.id {
                    return Err(PhysicsError::CollisionIntegrity(
                        "unretired collider identity",
                    ));
                }
                match self.tree.update(old.leaf, update.id, update.bounds)? {
                    Update::Retained => stats.retained_bounds += 1,
                    Update::Escaped => stats.escaped_reinsertions += 1,
                    Update::Shrunk => stats.shrink_reinsertions += 1,
                }
                old.leaf
            } else {
                stats.tree_inserts += 1;
                self.tree.insert(update.id, update.bounds)?
            };
            self.slots[slot] = Some(update);
        }
        Ok(())
    }

    fn narrow(&mut self, limits: Limits, stats: &mut CollisionStats) -> Result<(), PhysicsError> {
        for &pair in &self.candidates {
            let [a, b] = [
                proxy(&self.slots, pair.a.local)?,
                proxy(&self.slots, pair.b.local)?,
            ];
            let Some(manifold) = geometry::contact(a.id, a.shape, b.id, b.shape)? else {
                stats.narrow_rejections += 1;
                continue;
            };
            let count = manifold.points().len();
            if count > limits.points.saturating_sub(stats.points) {
                return Err(PhysicsError::CollisionLimit("contact points"));
            }
            let used = self.contacts.len() + 1;
            reserve_bounded(
                &mut self.contacts,
                used,
                limits.manifolds,
                "contact manifolds",
            )?;
            let kind = if a.policy.sensor || b.policy.sensor {
                stats.sensor_manifolds += 1;
                ContactKind::Sensor
            } else {
                stats.physical_manifolds += 1;
                ContactKind::Physical
            };
            self.contacts
                .push(ContactManifold2d::from_geometry(pair, kind, manifold)?);
            stats.points += count;
        }
        Ok(())
    }

    fn scratch_bytes(&self) -> usize {
        self.updates.capacity() * size_of::<Proxy>()
            + self.dirty.capacity() * size_of::<LocalId>()
            + self.tree.scratch_bytes()
    }

    fn storage(&self, live: usize) -> CollisionStorage {
        CollisionStorage {
            geometry_live: live * size_of::<Proxy>(),
            geometry_reserved: self.slots.capacity() * size_of::<Option<Proxy>>(),
            tree_live: self.tree.live_bytes(),
            tree_reserved: self.tree.reserved_bytes(),
            output_live: self.candidates.len() * size_of::<ColliderPair>()
                + self.contacts.len() * size_of::<ContactManifold2d>(),
            output_reserved: self.candidates.capacity() * size_of::<ColliderPair>()
                + self.contacts.capacity() * size_of::<ContactManifold2d>(),
            scratch_reserved: self.scratch_bytes(),
        }
    }

    #[cfg(any(test, feature = "profiling"))]
    fn validate(&self, state: &super::WorldState) -> Result<(), PhysicsError> {
        let bad = || PhysicsError::CollisionIntegrity("stale or incomplete derived geometry");
        let mut mapped = 0;
        for (slot, p) in self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, p.as_ref()?)))
        {
            let collider = state
                .colliders
                .get(state.colliders.index(p.id).map_err(|_| bad())?);
            let body = state
                .bodies
                .get(state.bodies.index(collider.body).map_err(|_| bad())?);
            let expected_shape = geometry::shape(body.pose, collider.desc.shape)?;
            if slot != p.id.slot() as usize
                || p.body != collider.body
                || p.pose != body.pose
                || p.shape_revision != collider.shape_revision
                || p.policy
                    != (Policy {
                        kind: body.kind,
                        sensor: collider.desc.sensor,
                        filter: collider.desc.filter,
                    })
                || p.shape != expected_shape
                || p.bounds != expected_shape.aabb()
            {
                return Err(bad());
            }
            mapped += 1;
        }
        if mapped != state.colliders.len() {
            return Err(bad());
        }
        self.tree.validate(mapped, |id, leaf| {
            let p = proxy(&self.slots, id)?;
            if p.leaf != leaf {
                return Err(bad());
            }
            Ok(p.bounds)
        })
    }
}

// Keep the steady-state scan eligible for the same inlining as the
// original dense loop, while sharing proxy updates with explicit edits.
#[inline]
fn refresh_proxy(
    slots: &mut Vec<Option<Proxy>>,
    updates: &mut Vec<Proxy>,
    state: &super::WorldState,
    id: LocalId,
    collider: &super::Collider,
) -> Result<(), PhysicsError> {
    let index = id.slot() as usize;
    if index >= MAX_SLOTS {
        return Err(PhysicsError::CollisionLimit("collider slot span"));
    }
    if slots.len() <= index {
        reserve_bounded(slots, index + 1, MAX_SLOTS, "collider slot span")?;
        slots.resize_with(index + 1, || None);
    }
    let body = state.bodies.get(state.bodies.index(collider.body)?);
    let policy = Policy {
        kind: body.kind,
        filter: collider.desc.filter,
        sensor: collider.desc.sensor,
    };
    if let Some(cached) = &mut slots[index]
        && cached.id == id
        && cached.pose == body.pose
        && cached.shape_revision == collider.shape_revision
    {
        cached.policy = policy;
    } else {
        let shape = geometry::shape(body.pose, collider.desc.shape)?;
        let count = updates.len() + 1;
        reserve_bounded(updates, count, MAX_COLLIDERS, "geometry refresh scratch")?;
        updates.push(Proxy {
            id,
            body: collider.body,
            pose: body.pose,
            shape_revision: collider.shape_revision,
            shape,
            bounds: shape.aabb(),
            policy,
            leaf: NONE,
        });
    }
    Ok(())
}

fn proxy(slots: &[Option<Proxy>], id: LocalId) -> Result<&Proxy, PhysicsError> {
    slots
        .get(id.slot() as usize)
        .and_then(Option::as_ref)
        .filter(|p| p.id == id)
        .ok_or(PhysicsError::CollisionIntegrity(
            "stale collider generation in tree",
        ))
}

fn eligible(a: &Proxy, b: &Proxy) -> bool {
    a.id != b.id
        && a.body != b.body
        && a.policy.filter.allows_pair(b.policy.filter)
        && (a.policy.kind == BodyKind::Dynamic
            || b.policy.kind == BodyKind::Dynamic
            || ((a.policy.sensor || b.policy.sensor)
                && (a.policy.kind == BodyKind::Kinematic || b.policy.kind == BodyKind::Kinematic)))
}

fn reserve_bounded<T>(
    vec: &mut Vec<T>,
    needed: usize,
    limit: usize,
    name: &'static str,
) -> Result<(), PhysicsError> {
    if needed > limit {
        return Err(PhysicsError::CollisionLimit(name));
    }
    if needed > vec.capacity() {
        let new_capacity = needed.max(vec.capacity().saturating_mul(2)).min(limit);
        vec.try_reserve_exact(new_capacity - vec.len())?;
    }
    Ok(())
}
