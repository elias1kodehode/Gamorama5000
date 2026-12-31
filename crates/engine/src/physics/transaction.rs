//! Localized, in-place transactions for existing bodies and colliders.

use std::{error::Error, fmt};

use super::collision::query::{shapes_overlap, shapes_penetrate};
use super::geometry::{self, Shape, Vec2};
use super::snapshot::copy_slice;
use super::storage::LocalId;
use super::{
    Body, BodyId, BodyKind, Collider, ColliderDesc2d, ColliderId, Force2d, MassProperties2d,
    PhysicsError, PhysicsWorld2d, Pose2d, Velocity2d, effective_inertia, next_revision,
};

const MAX_OPERATIONS: usize = 16_384;
const MAX_CLEARANCE_CHECKS: usize = 1_000_000;

/// Replace selected body properties. Pose, velocity, and force are each
/// replaced as a unit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct BodyPatch2d {
    pub pose: Option<Pose2d>,
    pub velocity: Option<Velocity2d>,
    pub force: Option<Force2d>,
    pub mass: Option<MassProperties2d>,
    pub ccd: Option<bool>,
    pub user_data: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ColliderPatch2d {
    pub desc: Option<ColliderDesc2d>,
    pub continuous_sensor: Option<bool>,
    pub user_data: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum PhysicsEdit2d {
    Body(BodyId, BodyPatch2d),
    Collider(ColliderId, ColliderPatch2d),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClearancePolicy2d {
    #[default]
    Ignore,
    /// Require clearance for changed poses or shapes in the final world.
    Require {
        allow_touching: bool,
        include_sensors: bool,
        respect_filters: bool,
    },
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PhysicsEditError2d {
    /// Invalid handle or final state. Operation indices are zero based.
    Operation {
        index: usize,
        cause: PhysicsError,
    },
    Blocked {
        edited: ColliderId,
        blocker: ColliderId,
    },
    Work(PhysicsError),
}

impl fmt::Display for PhysicsEditError2d {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operation { index, cause } => write!(f, "physics edit {index} failed: {cause}"),
            Self::Blocked { edited, blocker } => {
                write!(f, "physics edit of {edited:?} blocked by {blocker:?}")
            }
            Self::Work(cause) => cause.fmt(f),
        }
    }
}

impl Error for PhysicsEditError2d {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Operation { cause, .. } | Self::Work(cause) => Some(cause),
            Self::Blocked { .. } => None,
        }
    }
}

impl From<PhysicsError> for PhysicsEditError2d {
    fn from(cause: PhysicsError) -> Self {
        Self::Work(cause)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhysicsEditReport2d {
    pub changed_bodies: usize,
    pub changed_colliders: usize,
    /// Target records examined during proposed-state clearance.
    pub clearance_checks: usize,
    /// Dense target checks ruled out by cached final-state bounds.
    pub bounds_rejections: usize,
    /// Reserved payload of temporary operation, draft and bounds vectors.
    pub temporary_bytes: usize,
}

#[derive(Default)]
struct Patches {
    pose: Option<(usize, Pose2d)>,
    velocity: Option<(usize, Velocity2d)>,
    force: Option<(usize, Force2d)>,
    mass: Option<(usize, MassProperties2d)>,
    ccd: Option<(usize, bool)>,
    body_user_data: Option<(usize, u64)>,
    desc: Option<(usize, ColliderDesc2d)>,
    continuous: Option<(usize, bool)>,
    collider_user_data: Option<(usize, u64)>,
}

struct Draft {
    owner: LocalId,
    body_row: usize,
    body: Body,
    collider: Option<(LocalId, usize, Collider)>,
    geometric_change: bool,
    index_change: bool,
    ccd_change: bool,
    sensor_change: bool,
}

fn operation<T>(index: usize, result: Result<T, PhysicsError>) -> Result<T, PhysicsEditError2d> {
    result.map_err(|cause| PhysicsEditError2d::Operation { index, cause })
}

fn assign<T>(entry: &mut Option<(usize, T)>, value: Option<T>, index: usize) {
    if let Some(value) = value {
        *entry = Some((index, value));
    }
}

impl Patches {
    fn add(&mut self, index: usize, edit: PhysicsEdit2d) {
        match edit {
            PhysicsEdit2d::Body(_, p) => {
                assign(&mut self.pose, p.pose, index);
                assign(&mut self.velocity, p.velocity, index);
                assign(&mut self.force, p.force, index);
                assign(&mut self.mass, p.mass, index);
                assign(&mut self.ccd, p.ccd, index);
                assign(&mut self.body_user_data, p.user_data, index);
            }
            PhysicsEdit2d::Collider(_, p) => {
                assign(&mut self.desc, p.desc, index);
                assign(&mut self.continuous, p.continuous_sensor, index);
                assign(&mut self.collider_user_data, p.user_data, index);
            }
        }
    }

    fn draft(&self, world: &PhysicsWorld2d, owner: LocalId) -> Result<Draft, PhysicsEditError2d> {
        let body_row = world.state.bodies.index(owner)?;
        let before = *world.state.bodies.get(body_row);
        let mut body = before;
        let mut motion_operation = 0;
        if let Some((i, pose)) = self.pose {
            operation(i, pose.validate())?;
            body.pose = pose;
            motion_operation = i;
        }
        if let Some((i, velocity)) = self.velocity {
            if body.kind == BodyKind::Static {
                operation(i, Err(PhysicsError::BodyKindMismatch))?;
            }
            operation(i, velocity.validate())?;
            body.velocity = velocity;
            motion_operation = motion_operation.max(i);
        }
        let moved = before.pose != body.pose;
        body.motion_revision = operation(
            motion_operation,
            next_revision(
                before.motion_revision,
                moved || body.velocity != before.velocity,
            ),
        )?;
        if moved {
            body.teleport_revision = body.motion_revision;
        }
        if let Some((i, force)) = self.force {
            if body.kind != BodyKind::Dynamic {
                operation(i, Err(PhysicsError::BodyKindMismatch))?;
            }
            operation(i, force.validate())?;
            body.force = force;
        }
        if let Some((i, mass)) = self.mass {
            if body.kind != BodyKind::Dynamic {
                operation(i, Err(PhysicsError::BodyKindMismatch))?;
            }
            operation(i, mass.validate())?;
            body.mass = Some(mass);
            body.mass_revision = operation(
                i,
                next_revision(before.mass_revision, body.mass != before.mass),
            )?;
        }
        if let Some((_, user_data)) = self.body_user_data {
            body.user_data = user_data;
        }
        let mut shaped = false;
        let mut indexed_policy = false;
        let collider = if let Some(id) = body.collider {
            let row = world.state.colliders.index(id)?;
            let mut collider = *world.state.colliders.get(row);
            if let Some((i, desc)) = self.desc {
                operation(i, desc.validate())?;
                shaped = collider.desc.shape != desc.shape;
                indexed_policy =
                    collider.desc.sensor != desc.sensor || collider.desc.filter != desc.filter;
                collider.shape_revision =
                    operation(i, next_revision(collider.shape_revision, shaped))?;
                collider.policy_revision = operation(
                    i,
                    next_revision(
                        collider.policy_revision,
                        indexed_policy || collider.desc.material != desc.material,
                    ),
                )?;
                collider.desc = desc;
            }
            if let Some((tag_index, user_data)) = self.collider_user_data
                && self
                    .desc
                    .is_none_or(|(desc_index, _)| tag_index > desc_index)
            {
                collider.desc.user_data = user_data;
            }
            Some((id, row, collider))
        } else {
            None
        };
        if self.mass.is_some() || shaped {
            let index = self
                .mass
                .map_or(0, |(i, _)| i)
                .max(self.desc.map_or(0, |(i, _)| i));
            body.inertia = operation(
                index,
                effective_inertia(body.mass, collider.map(|(_, _, c)| c.desc.shape)),
            )?;
        }
        if let Some((i, _)) = self.ccd
            && body.kind != BodyKind::Dynamic
        {
            operation(i, Err(PhysicsError::BodyKindMismatch))?;
        }
        if let Some((i, true)) = self.continuous
            && !collider.is_some_and(|(_, _, c)| c.desc.sensor)
        {
            operation(i, Err(PhysicsError::BodyKindMismatch))?;
        }
        let geometric_change = collider.is_some() && (moved || shaped);
        Ok(Draft {
            owner,
            body_row,
            body,
            collider,
            geometric_change,
            index_change: geometric_change || indexed_policy,
            ccd_change: false,
            sensor_change: false,
        })
    }
}

// Clone a feature's small identity set only when the batch changes it.
// A failed reservation leaves all authoritative state and buffers untouched.
fn toggle(
    staged: &mut Option<Vec<LocalId>>,
    current: &[LocalId],
    id: LocalId,
    enabled: bool,
) -> Result<bool, PhysicsError> {
    if current.binary_search(&id).is_ok() == enabled {
        return Ok(false);
    }
    if staged.is_none() {
        *staged = Some(copy_slice(current)?);
    }
    let ids = staged.as_mut().expect("staged ID list");
    match ids.binary_search(&id) {
        Ok(i) => {
            ids.remove(i);
        }
        Err(i) => {
            ids.try_reserve(1)?;
            ids.insert(i, id);
        }
    }
    Ok(true)
}

impl PhysicsWorld2d {
    /// Apply edits to existing identities atomically. The last supplied value
    /// for each property wins. All handles are checked, then surviving values
    /// are validated together with the final shape, mass, and feature flags.
    /// Velocity and force persist unless explicitly edited.
    pub fn apply_edits(
        &mut self,
        edits: &[PhysicsEdit2d],
        clearance: ClearancePolicy2d,
    ) -> Result<PhysicsEditReport2d, PhysicsEditError2d> {
        if edits.is_empty() {
            return Ok(PhysicsEditReport2d::default());
        }
        if edits.len() > MAX_OPERATIONS {
            return Err(PhysicsError::SimulationLimit("physics edit operations").into());
        }
        let mut ordered = Vec::new();
        ordered
            .try_reserve_exact(edits.len())
            .map_err(PhysicsError::from)?;
        for (index, &edit) in edits.iter().enumerate() {
            let owner = match edit {
                PhysicsEdit2d::Body(id, _) => {
                    operation(index, self.body_index(id))?;
                    id.local
                }
                PhysicsEdit2d::Collider(id, _) => {
                    self.state
                        .colliders
                        .get(operation(index, self.collider_index(id))?)
                        .body
                }
            };
            ordered.push((owner, index, edit));
        }
        ordered.sort_unstable_by_key(|&(owner, index, _)| (owner, index));
        let mut drafts = Vec::new();
        drafts
            .try_reserve_exact(ordered.len())
            .map_err(PhysicsError::from)?;
        let mut ccd = None;
        let mut sensors = None;
        for group in ordered.chunk_by(|a, b| a.0 == b.0) {
            let owner = group[0].0;
            let mut patch = Patches::default();
            for &(_, index, edit) in group {
                patch.add(index, edit);
            }
            let mut draft = patch.draft(self, owner)?;
            if let Some((i, enabled)) = patch.ccd {
                draft.ccd_change = operation(
                    i,
                    toggle(
                        &mut ccd,
                        self.simulation
                            .ccd
                            .as_ref()
                            .map_or(&[], |s| s.enabled.as_slice()),
                        owner,
                        enabled,
                    ),
                )?;
            }
            if let Some((id, _, collider)) = draft.collider
                && let Some((i, enabled)) = patch.continuous.or_else(|| {
                    (!collider.desc.sensor)
                        .then_some((patch.desc.map_or(group[0].1, |(i, _)| i), false))
                })
            {
                draft.sensor_change = operation(
                    i,
                    toggle(
                        &mut sensors,
                        self.simulation
                            .sensors
                            .as_ref()
                            .map_or(&[], |s| s.enabled()),
                        id,
                        enabled,
                    ),
                )?;
            }
            drafts.push(draft);
        }
        if ccd
            .as_ref()
            .is_some_and(|ids| ids.len() > super::simulation::MAX_BODIES)
            || sensors
                .as_ref()
                .is_some_and(|ids| ids.len() > super::simulation::sensors::MAX_CANDIDATES)
        {
            return Err(PhysicsError::SimulationLimit("physics edit feature flags").into());
        }
        let validation = self.check_clearance(&drafts, clearance, true);
        #[cfg(test)]
        if drafts.len() >= 8 {
            let reference = self.check_clearance(&drafts, clearance, false);
            assert_eq!(
                format!("{:?}", validation.as_ref().map(|v| v.0)),
                format!("{:?}", reference.as_ref().map(|v| v.0))
            );
        }
        let (clearance_checks, bounds_rejections, scratch) = validation?;
        let mut report = PhysicsEditReport2d {
            clearance_checks,
            bounds_rejections,
            temporary_bytes: scratch
                + ordered.capacity() * std::mem::size_of::<(LocalId, usize, PhysicsEdit2d)>()
                + drafts.capacity() * std::mem::size_of::<Draft>(),
            ..Default::default()
        };
        for draft in drafts {
            let old = self.state.bodies.get_mut(draft.body_row);
            if *old != draft.body || draft.ccd_change {
                *old = draft.body;
                report.changed_bodies += 1;
            }
            if let Some((id, row, collider)) = draft.collider {
                let old = self.state.colliders.get_mut(row);
                if *old != collider || draft.sensor_change {
                    *old = collider;
                    report.changed_colliders += 1;
                }
                if draft.index_change {
                    self.detection.invalidate_collider(id);
                }
            }
        }
        if let Some(ids) = ccd {
            self.simulation
                .ccd
                .get_or_insert_with(Default::default)
                .enabled = ids;
        }
        if let Some(ids) = sensors {
            self.simulation
                .sensors
                .get_or_insert_with(Default::default)
                .set_enabled_list(ids);
        }
        Ok(report)
    }

    fn check_clearance(
        &self,
        drafts: &[Draft],
        policy: ClearancePolicy2d,
        accelerate: bool,
    ) -> Result<(usize, usize, usize), PhysicsEditError2d> {
        let ClearancePolicy2d::Require {
            allow_touching,
            include_sensors,
            respect_filters,
        } = policy
        else {
            return Ok((0, 0, 0));
        };
        let mut checks = 0;
        let mut visits = 0;
        // Near the scan limit, keep the previous scan order so both the
        // limit rejection and its precedence over any blocker are preserved.
        let indexed = self.detection.indexed_edits().filter(|_| {
            drafts
                .len()
                .saturating_mul(self.state.colliders.len().saturating_sub(1))
                <= MAX_CLEARANCE_CHECKS
        });
        let draft_for = |owner| {
            drafts
                .binary_search_by_key(&owner, |d| d.owner)
                .ok()
                .map(|i| &drafts[i])
        };
        let proposed = |original: &Collider| -> Result<_, PhysicsError> {
            if let Some(draft) = draft_for(original.body) {
                Ok((
                    draft.body.pose,
                    draft.collider.expect("live draft collider").2,
                ))
            } else {
                Ok((
                    self.state
                        .bodies
                        .get(self.state.bodies.index(original.body)?)
                        .pose,
                    *original,
                ))
            }
        };
        // A cold batch used to resolve every target through a binary search
        // for every mover. Cache only the exact AABB used by narrow phase.
        // On allocation or shape error fall back to preserve error precedence.
        let mut cache = Vec::new();
        if accelerate
            && indexed.is_none()
            && drafts.iter().filter(|d| d.geometric_change).take(8).count() == 8
            && self.state.colliders.len() <= 16384
            && cache.try_reserve_exact(self.state.colliders.len()).is_ok()
        {
            for (_, original) in self.state.colliders.iter() {
                let Ok(target) =
                    proposed(original).and_then(|(pose, c)| geometry::shape(pose, c.desc.shape))
                else {
                    cache.clear();
                    break;
                };
                cache.push(target.aabb());
            }
        }
        let mut ruled_out = 0;
        for a in drafts.iter().filter(|d| d.geometric_change) {
            let (id, _, changed) = a.collider.expect("geometric drafts have a collider");
            if !include_sensors && changed.desc.sensor {
                continue;
            }
            let shape = geometry::shape(a.body.pose, changed.desc.shape)?;
            let bounds = shape.aabb();
            let mut blocker = None::<(usize, LocalId)>;
            let mut consider = |checks: &mut usize, row, other, collider: Collider, geometry| {
                *checks += 1;
                if *checks > MAX_CLEARANCE_CHECKS {
                    return Err(PhysicsError::SimulationLimit(
                        "physics edit clearance checks",
                    ));
                }
                if (!include_sensors && collider.desc.sensor)
                    || (respect_filters && !changed.desc.filter.allows_pair(collider.desc.filter))
                    || blocker.is_some_and(|(earlier, _)| earlier < row)
                {
                    return Ok(false);
                }
                let target = match geometry {
                    TargetGeometry::Cached(shape) => shape,
                    TargetGeometry::Proposed(pose) => {
                        // Cheap outward bounds reject distant records during a
                        // cold scan without rebuilding their oriented axes.
                        let radius = match collider.desc.shape {
                            super::Shape2d::Circle { radius } => radius,
                            super::Shape2d::Box {
                                half_extents: [x, y],
                            } => ((x + y) * (1.0 + 8.0 * f64::EPSILON)).next_up(),
                        };
                        let p = Vec2::from(pose.position);
                        let [low, high] = [bounds.min(), bounds.max()];
                        if p.x < (low.x - radius).next_down()
                            || p.x > (high.x + radius).next_up()
                            || p.y < (low.y - radius).next_down()
                            || p.y > (high.y + radius).next_up()
                        {
                            return Ok(false);
                        }
                        geometry::shape(pose, collider.desc.shape)?
                    }
                };
                if bounds.overlaps(target.aabb())
                    && if allow_touching {
                        shapes_penetrate(shape, target)
                    } else {
                        shapes_overlap(shape, target)
                    }
                {
                    blocker = Some((row, other));
                    return Ok(true);
                }
                Ok(false)
            };
            if let Some(dirty) = indexed {
                let limit = (MAX_CLEARANCE_CHECKS + drafts.len()) * 2 - visits;
                visits += self
                    .detection
                    .search_index(bounds, limit, |other, cached| {
                        if other != id && !dirty.contains(&other) {
                            let row = self.state.colliders.index(other)?;
                            let collider = *self.state.colliders.get(row);
                            if draft_for(collider.body).is_none() {
                                consider(
                                    &mut checks,
                                    row,
                                    other,
                                    collider,
                                    TargetGeometry::Cached(cached),
                                )?;
                            }
                        }
                        Ok(())
                    })?;
                for other in dirty.iter().copied().filter(|other| *other != id) {
                    let row = self.state.colliders.index(other)?;
                    let collider = *self.state.colliders.get(row);
                    if draft_for(collider.body).is_none() {
                        let pose = self
                            .state
                            .bodies
                            .get(self.state.bodies.index(collider.body)?)
                            .pose;
                        consider(
                            &mut checks,
                            row,
                            other,
                            collider,
                            TargetGeometry::Proposed(pose),
                        )?;
                    }
                }
                for draft in drafts {
                    if let Some((other, row, collider)) = draft.collider
                        && other != id
                    {
                        consider(
                            &mut checks,
                            row,
                            other,
                            collider,
                            TargetGeometry::Proposed(draft.body.pose),
                        )?;
                    }
                }
            } else {
                // Cold and structurally dirty worlds keep the original dense
                // order and use authoritative poses throughout.
                for (row, (other, original)) in self.state.colliders.iter().enumerate() {
                    if other == id {
                        continue;
                    }
                    if !cache.is_empty() && !bounds.overlaps(cache[row]) {
                        checks += 1;
                        if checks > MAX_CLEARANCE_CHECKS {
                            return Err(PhysicsError::SimulationLimit(
                                "physics edit clearance checks",
                            )
                            .into());
                        }
                        ruled_out += 1;
                        continue;
                    }
                    let (pose, collider) = proposed(original)?;
                    // The probe tracks the lowest dense row in the indexed
                    // path. A cold scan can stop at the first blocker.
                    if consider(
                        &mut checks,
                        row,
                        other,
                        collider,
                        TargetGeometry::Proposed(pose),
                    )? {
                        break;
                    }
                }
            }
            if let Some((_, blocker)) = blocker {
                return Err(PhysicsEditError2d::Blocked {
                    edited: ColliderId {
                        token: self.state.token,
                        local: id,
                    },
                    blocker: ColliderId {
                        token: self.state.token,
                        local: blocker,
                    },
                });
            }
        }
        Ok((
            checks,
            ruled_out,
            cache.capacity() * std::mem::size_of::<geometry::Aabb>(),
        ))
    }
}

enum TargetGeometry {
    Cached(Shape),
    Proposed(Pose2d),
}
