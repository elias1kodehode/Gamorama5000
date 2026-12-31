use std::mem::size_of;
use std::time::Instant;

use super::super::constraints::{Budget, Constraints, MAX_ROWS, contact_coefficients};
use super::super::detail::point_motion;
use super::super::execution::ActiveExecution;
use super::super::{StepConfig2d, validate_velocity};
use super::budget::ImpactGroups;
use super::sweep::{Motion, Sweeps, count_leaf, pair, search};
use super::{
    CONTACT_SKIN, CcdImpact2d, CcdStats, CcdTimings, MAX_BODIES, MAX_IMPACTS, MAX_TESTS,
    MAX_VISITS, elapsed, reserve,
};
use crate::physics::collision::Detection;
use crate::physics::events::{EffectiveContactMaterial2d, SolvedContactImpulse2d};
use crate::physics::geometry::{self, Shape};
use crate::physics::storage::LocalId;
use crate::physics::{
    BodyId, BodyKind, ColliderPair, ContactKind, ContactManifold2d, PhysicsError,
    RestitutionCombine2d, WorldState,
};

#[derive(Default)]
pub(super) struct ImpactSolver {
    // Marks are indexed by stable dense rows for the duration of a tick.
    marks: Vec<Mark>,
    queue: Vec<LocalId>,
    pub(super) manifolds: Vec<ContactManifold2d>,
    padded: Vec<ColliderPair>,
    constraints: Constraints,
    pub affected: Vec<LocalId>,
}

#[derive(Clone, Copy, Default)]
enum Mark {
    #[default]
    Outside,
    Queued,
    Finished,
}

impl ImpactSolver {
    pub fn resolve(
        &mut self,
        (state, detection): (&mut WorldState, &Detection),
        sweeps: &Sweeps,
        (step, rule): (StepConfig2d, RestitutionCombine2d),
        (fraction, work_left): (f64, usize),
        (stats, records): (&mut CcdStats, &mut Vec<CcdImpact2d>),
        (profile, execution, timings): (bool, Option<&mut ActiveExecution<'_>>, &mut CcdTimings),
    ) -> Result<usize, PhysicsError> {
        let started = profile.then(Instant::now);
        let budget = Budget {
            rows: MAX_ROWS,
            operations: work_left,
            geometry: 0,
        };
        let config = StepConfig2d {
            warm_start: false,
            position_iterations: 0,
            ..step
        };
        let work = self
            .constraints
            .prepare_contacts(state, &self.manifolds, config, rule, budget, |pair| {
                sweeps.selected.binary_search(&pair).is_ok()
            })?
            .velocity;
        stats.velocity_work += work;
        timings.constraint_preparation += elapsed(started);

        let started = profile.then(Instant::now);
        let first = records.len();
        reserve(
            records,
            first + sweeps.selected.len(),
            MAX_IMPACTS,
            "CCD impact records",
        )?;
        for (&manifold, group) in self.manifolds.iter().zip(&self.constraints.groups) {
            if sweeps.selected.binary_search(&manifold.pair).is_err() {
                continue;
            }
            let bodies = std::array::from_fn(|i| BodyId {
                token: state.token,
                local: group.stamps[i].owner,
            });
            let a = state.collider(manifold.pair.a)?;
            let b = state.collider(manifold.pair.b)?;
            let (friction, restitution) =
                contact_coefficients(a.desc.material, b.desc.material, rule);
            records.push(CcdImpact2d {
                fraction,
                sequence: stats.advances,
                manifold,
                bodies,
                poses: group.indices.map(|row| state.bodies.get(row).pose),
                material: EffectiveContactMaterial2d {
                    friction,
                    restitution,
                },
                rotational: sweeps
                    .motion(state, detection, manifold.pair.a.local)?
                    .angular
                    != 0.0
                    || sweeps
                        .motion(state, detection, manifold.pair.b.local)?
                        .angular
                        != 0.0,
                recovered_geometry: self.padded.binary_search(&manifold.pair).is_ok(),
                motion: point_motion(manifold, group.indices.map(|row| state.bodies.get(row))),
            });
        }

        timings.impact_observations += elapsed(started);
        let started = profile.then(Instant::now);
        self.constraints.solve_velocity(
            state,
            step.velocity_iterations,
            execution,
            profile,
            (&mut stats.solver, &mut timings.solver),
        )?;
        timings.velocity_solve += elapsed(started);

        let started = profile.then(Instant::now);
        for &local in &self.queue {
            let motion = sweeps.motion(state, detection, local)?;
            let row = motion.row;
            validate_velocity(state.bodies.get(row).velocity)?;
        }
        for record in &mut records[first..] {
            let index = self
                .manifolds
                .binary_search_by_key(&record.manifold.pair, |m| m.pair)
                .expect("impact has a manifold");
            let group = &self.constraints.groups[index];
            for (point, row) in record
                .motion
                .iter_mut()
                .zip(&self.constraints.rows[group.first..group.first + group.len])
            {
                point.solved_impulse = Some(SolvedContactImpulse2d {
                    normal: row.impulse.normal,
                    tangent: row.impulse.tangent,
                    target_normal_speed: row.target,
                });
            }
        }
        let mut kept = first;
        for i in first..records.len() {
            if records[i]
                .point_motion()
                .iter()
                .any(|p| p.solved_impulse.is_some_and(|j| j.normal > 0.0))
            {
                records[kept] = records[i];
                kept += 1;
            }
        }
        records.truncate(kept);
        timings.impact_observations += elapsed(started);
        if kept == first {
            return Err(PhysicsError::SimulationNumerical(
                "CCD impact without a resolved normal impulse",
            ));
        }
        // A body may occur in several islands during a tick. Keep at most one
        // entry per dense row before the next cache publication.
        let needed = self.affected.len() + self.queue.len();
        reserve(
            &mut self.affected,
            needed,
            2 * MAX_BODIES,
            "CCD affected bodies",
        )?;
        for &local in &self.queue {
            let collider = state.colliders.get(state.colliders.index(local)?);
            self.affected.push(collider.body);
        }
        self.affected.sort_unstable();
        self.affected.dedup();
        Ok(work)
    }

    pub(super) fn gather(
        &mut self,
        state: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        stats: &mut CcdStats,
    ) -> Result<(), PhysicsError> {
        self.marks.clear();
        reserve(
            &mut self.marks,
            state.body_count(),
            MAX_BODIES,
            "CCD island marks",
        )?;
        self.marks.resize(state.body_count(), Mark::Outside);
        self.queue.clear();
        self.manifolds.clear();
        self.padded.clear();
        for &pair in &sweeps.selected {
            let a = sweeps.motion(state, detection, pair.a.local)?;
            let b = sweeps.motion(state, detection, pair.b.local)?;
            let shapes = [a.current_shape(state)?, b.current_shape(state)?];
            let (manifold, padded) = impact_manifold(pair, shapes)?;
            if padded {
                let needed = self.padded.len() + 1;
                reserve(
                    &mut self.padded,
                    needed,
                    MAX_ROWS,
                    "CCD recovered manifolds",
                )?;
                self.padded.push(pair);
            }
            push_manifold(&mut self.manifolds, manifold)?;
            enqueue(&mut self.marks, &mut self.queue, a)?;
            enqueue(&mut self.marks, &mut self.queue, b)?;
        }
        let mut head = 0;
        while let Some(&id) = self.queue.get(head) {
            head += 1;
            let a = sweeps.motion(state, detection, id)?;
            let shape = a.current_shape(state)?;
            let bounds = shape.aabb();
            self.marks[a.row] = Mark::Finished;
            let limit = MAX_VISITS - stats.tree_visits;
            let visits = search(detection, &sweeps.tree, bounds, limit, |id| {
                count_leaf(stats)?;
                let b = sweeps.motion(state, detection, id)?;
                if !a.can_hit(b) || matches!(self.marks[b.row], Mark::Finished) {
                    return Ok(());
                }
                let pair = pair(a.id, b.id);
                if sweeps.selected.binary_search(&pair).is_ok() {
                    return Ok(());
                }
                let other = b.current_shape(state)?;
                if !bounds.overlaps(other.aabb()) {
                    return Ok(());
                }
                if stats.island_checks == MAX_TESTS {
                    return Err(PhysicsError::SimulationLimit("CCD island contact checks"));
                }
                stats.island_checks += 1;
                let shapes = if pair.a == a.id {
                    [shape, other]
                } else {
                    [other, shape]
                };
                if let Some(manifold) =
                    geometry::contact(pair.a.local, shapes[0], pair.b.local, shapes[1])?
                {
                    push_manifold(
                        &mut self.manifolds,
                        ContactManifold2d::from_geometry(pair, ContactKind::Physical, manifold)?,
                    )?;
                    enqueue(&mut self.marks, &mut self.queue, b)?;
                }
                Ok(())
            })?;
            stats.tree_visits += visits;
        }
        self.manifolds
            .sort_unstable_by_key(|manifold| manifold.pair);
        Ok(())
    }

    pub(super) fn charge_groups(
        &self,
        state: &WorldState,
        detection: &Detection,
        sweeps: &Sweeps,
        groups: &mut ImpactGroups,
        maximum: u8,
        stats: &mut CcdStats,
    ) -> Result<(), PhysicsError> {
        // Only dynamic bodies can communicate a change in velocity.
        // Static and prescribed kinematic geometry can touch several groups
        // in the same batch without linking their degrees of freedom.
        for &local in &self.queue {
            groups.admit(sweeps.motion(state, detection, local)?.row);
        }
        for manifold in &self.manifolds {
            let a = sweeps.motion(state, detection, manifold.pair.a.local)?;
            let b = sweeps.motion(state, detection, manifold.pair.b.local)?;
            if a.kind == BodyKind::Dynamic && b.kind == BodyKind::Dynamic {
                groups.link(a.row, b.row, stats);
            }
        }
        // Every link is applied before charging the current batch.
        for &local in &self.queue {
            groups.charge(sweeps.motion(state, detection, local)?.row, maximum, stats)?;
        }
        Ok(())
    }

    pub fn reserved_bytes(&self) -> usize {
        self.marks.capacity() * size_of::<Mark>()
            + (self.queue.capacity() + self.affected.capacity()) * size_of::<LocalId>()
            + self.manifolds.capacity() * size_of::<ContactManifold2d>()
            + self.padded.capacity() * size_of::<ColliderPair>()
            + self.constraints.reserved_bytes()
    }
}

fn enqueue(
    marks: &mut [Mark],
    queue: &mut Vec<LocalId>,
    motion: Motion,
) -> Result<(), PhysicsError> {
    if motion.kind == BodyKind::Dynamic && matches!(marks[motion.row], Mark::Outside) {
        let needed = queue.len() + 1;
        reserve(queue, needed, MAX_BODIES, "CCD contact island")?;
        marks[motion.row] = Mark::Queued;
        queue.push(motion.id.local);
    }
    Ok(())
}

fn push_manifold(
    manifolds: &mut Vec<ContactManifold2d>,
    manifold: ContactManifold2d,
) -> Result<(), PhysicsError> {
    let needed = manifolds.len() + 1;
    reserve(manifolds, needed, MAX_ROWS, "CCD impact manifolds")?;
    manifolds.push(manifold);
    Ok(())
}

fn impact_manifold(
    pair: ColliderPair,
    [a, b]: [Shape; 2],
) -> Result<(ContactManifold2d, bool), PhysicsError> {
    let build = |a, b| geometry::contact(pair.a.local, a, pair.b.local, b);
    match build(a, b) {
        Ok(Some(manifold)) => {
            return Ok((
                ContactManifold2d::from_geometry(pair, ContactKind::Physical, manifold)?,
                false,
            ));
        }
        Ok(None) | Err(geometry::ShapeError::UnusableManifold) => {}
        Err(error) => return Err(error.into()),
    }
    let manifold = build(a.padded(CONTACT_SKIN), b.padded(CONTACT_SKIN))?.ok_or(
        PhysicsError::SimulationNumerical("CCD impact manifold outside contact skin"),
    )?;
    Ok((
        ContactManifold2d::from_geometry(pair, ContactKind::Physical, manifold)?,
        true,
    ))
}
