//! Owned scratch for ordered velocity sweeps over disjoint dynamic bodies.

#[cfg(test)]
mod tests;

use std::mem::size_of;
use std::time::{Duration, Instant};

use super::constraints::{Constraints, Row, VelocityKernel};
use super::elapsed;
use crate::physics::storage::Dense;
use crate::physics::{Body, BodyId, MAX_WORKERS, PhysicsError, PhysicsWorld2d, Velocity2d};

const NO_INDEX: usize = usize::MAX;
const MIN_TOTAL_WORK: usize = 2048;
const MIN_WORK_PER_BATCH: usize = 1024;

/// One dynamic participant in the most recently inspected solver stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolverIslandBody2d {
    pub body: BodyId,
    /// Ordinal of the island in the prepared constraint order for this stage.
    pub island: usize,
}

/// A prepared contact group in canonical solver order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolverIslandContact2d {
    pub bodies: [BodyId; 2],
    pub dynamic: [bool; 2],
    pub island: usize,
    pub points: usize,
}

/// Work summed over executed solver stages. Sizes are maxima over those stages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParallelSolverStats2d {
    pub inspections: usize,
    pub islands: usize,
    pub largest_island_bodies: usize,
    pub largest_island_points: usize,
    pub batches: usize,
    pub fallbacks: usize,
    pub parallel_points: usize,
    pub peak_batch_points: usize,
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct ParallelSolverTimings2d {
    pub graph: Duration,
    pub gather: Duration,
    pub dispatch: Duration,
    pub wait: Duration,
    pub worker_sum: Duration,
    pub worker_peak: Duration,
    pub scatter: Duration,
}

#[derive(Default)]
pub(super) struct IslandWorkspace {
    nodes: Vec<Node>,
    islands: Vec<Island>,
    schedule: Vec<usize>,
    immovable_slots: Vec<[usize; MAX_WORKERS]>,
    pub(super) records: Vec<SolverIslandBody2d>,
    pub(super) contacts: Vec<SolverIslandContact2d>,
    pub(super) inspect: bool,
    #[cfg(test)]
    pub(super) delay: bool,
    #[cfg(test)]
    pub(super) fail: bool,
}

#[derive(Clone, Copy)]
struct Node {
    parent: usize,
    size: usize,
    island: usize,
    worker: usize,
    slot: usize,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            parent: NO_INDEX,
            size: 0,
            island: NO_INDEX,
            worker: NO_INDEX,
            slot: NO_INDEX,
        }
    }
}

#[derive(Default)]
struct Island {
    points: usize,
    bodies: usize,
    batch: usize,
}

impl IslandWorkspace {
    fn admit(&mut self, row: usize) {
        if self.nodes[row].parent == NO_INDEX {
            self.nodes[row].parent = row;
            self.nodes[row].size = 1;
        }
    }

    fn root(&mut self, mut row: usize) -> usize {
        while self.nodes[row].parent != row {
            let parent = self.nodes[row].parent;
            self.nodes[row].parent = self.nodes[parent].parent;
            row = parent;
        }
        row
    }

    fn link(&mut self, a: usize, b: usize) {
        let (mut a, mut b) = (self.root(a), self.root(b));
        if a == b {
            return;
        }
        if self.nodes[b].size > self.nodes[a].size {
            std::mem::swap(&mut a, &mut b);
        }
        self.nodes[b].parent = a;
        self.nodes[a].size += self.nodes[b].size;
    }

    pub(super) fn plan(
        &mut self,
        world: &PhysicsWorld2d,
        constraints: &Constraints,
        iterations: usize,
        workers: usize,
        profile: bool,
        (stats, timings): (&mut ParallelSolverStats2d, &mut ParallelSolverTimings2d),
    ) -> Result<usize, PhysicsError> {
        let work = constraints.rows.len() * iterations;
        if constraints.groups.is_empty()
            || (!self.inspect && (work < MIN_TOTAL_WORK || workers < 2))
        {
            stats.fallbacks += usize::from(!constraints.groups.is_empty());
            return Ok(0);
        }
        let started = profile.then(Instant::now);
        self.nodes.clear();
        self.nodes.try_reserve(world.body_count())?;
        self.nodes.resize(world.body_count(), Node::default());
        self.islands.clear();
        self.islands.try_reserve(constraints.groups.len())?;
        for group in &constraints.groups {
            let [a, b] = group.indices;
            let [u, v] = group.inverse.map(|mass| mass.mass > 0.0);
            if !u && !v {
                return Err(PhysicsError::CollisionIntegrity(
                    "solver pair has no dynamic participant",
                ));
            }
            if u {
                self.admit(a);
            }
            if v {
                self.admit(b);
            }
            if u && v {
                self.link(a, b);
            }
        }
        for group in &constraints.groups {
            let endpoint = usize::from(group.inverse[0].mass == 0.0);
            let root = self.root(group.indices[endpoint]);
            if self.nodes[root].island == NO_INDEX {
                self.nodes[root].island = self.islands.len();
                self.islands.push(Island {
                    bodies: self.nodes[root].size,
                    ..Island::default()
                });
            }
            self.islands[self.nodes[root].island].points += group.len;
        }
        stats.inspections += 1;
        stats.islands += self.islands.len();
        stats.largest_island_points = stats
            .largest_island_points
            .max(self.islands.iter().map(|i| i.points).max().unwrap_or(0));
        stats.largest_island_bodies = stats
            .largest_island_bodies
            .max(self.islands.iter().map(|i| i.bodies).max().unwrap_or(0));
        if self.inspect {
            self.records.clear();
            self.contacts.clear();
            self.records.try_reserve(world.body_count())?;
            self.contacts.try_reserve(constraints.groups.len())?;
            for (row, (local, _)) in world.bodies.iter().enumerate() {
                if self.nodes[row].parent != NO_INDEX {
                    let root = self.root(row);
                    self.records.push(SolverIslandBody2d {
                        body: BodyId {
                            token: world.token,
                            local,
                        },
                        island: self.nodes[root].island,
                    });
                }
            }
            for group in &constraints.groups {
                let dynamic = group.inverse.map(|mass| mass.mass > 0.0);
                let root = self.root(group.indices[usize::from(!dynamic[0])]);
                self.contacts.push(SolverIslandContact2d {
                    bodies: group.stamps.map(|stamp| BodyId {
                        token: world.token,
                        local: stamp.owner,
                    }),
                    dynamic,
                    island: self.nodes[root].island,
                    points: group.len,
                });
            }
        }
        let largest = self
            .islands
            .iter()
            .map(|island| island.points)
            .max()
            .unwrap_or(0);
        let batches = workers
            .min(self.islands.len())
            .min(work / MIN_WORK_PER_BATCH);
        if batches < 2 || largest * 4 > constraints.rows.len() * 3 {
            stats.fallbacks += 1;
            timings.graph += elapsed(started);
            return Ok(0);
        }
        self.schedule.clear();
        self.schedule.try_reserve(self.islands.len())?;
        self.schedule.extend(0..self.islands.len());
        self.schedule
            .sort_unstable_by_key(|&id| (std::cmp::Reverse(self.islands[id].points), id));
        let mut loads = [0; MAX_WORKERS];
        let loads = &mut loads[..batches];
        for &island in &self.schedule {
            let (batch, load) = loads
                .iter_mut()
                .enumerate()
                .min_by_key(|(_, load)| **load)
                .expect("at least two solver batches");
            self.islands[island].batch = batch;
            *load += self.islands[island].points;
        }
        stats.batches += batches;
        stats.parallel_points += constraints.rows.len();
        stats.peak_batch_points = stats.peak_batch_points.max(*loads.iter().max().unwrap());
        timings.graph += elapsed(started);
        Ok(batches)
    }

    pub(super) fn gather<'a>(
        &mut self,
        world: &PhysicsWorld2d,
        constraints: &Constraints,
        batches: impl Iterator<Item = &'a mut IslandBatch>,
        iterations: usize,
    ) -> Result<(), PhysicsError> {
        let mut targets = [const { None }; MAX_WORKERS];
        self.immovable_slots.clear();
        for (index, batch) in batches.enumerate() {
            batch.clear(iterations);
            #[cfg(test)]
            {
                batch.delay = self.delay && index.is_multiple_of(2);
                batch.fail = self.fail && index == 0;
            }
            targets[index] = Some(batch);
        }
        #[cfg(test)]
        {
            self.fail = false;
        }
        for (index, group) in constraints.groups.iter().enumerate() {
            let endpoint = usize::from(group.inverse[0].mass == 0.0);
            let root = self.root(group.indices[endpoint]);
            let worker = self.islands[self.nodes[root].island].batch;
            let target = targets[worker]
                .as_deref_mut()
                .expect("planned solver batch");
            let mut slots = [0; 2];
            for (i, row) in group.indices.into_iter().enumerate() {
                if group.inverse[i].mass > 0.0 {
                    let node = &mut self.nodes[row];
                    if node.worker != worker {
                        node.worker = worker;
                        node.slot = target.velocities.len();
                        target.velocities.try_reserve(1)?;
                        target.velocities.push(world.bodies.get(row).velocity);
                        target.scatter_bodies.try_reserve(1)?;
                        target.scatter_bodies.push((row, node.slot));
                    }
                    slots[i] = node.slot;
                } else {
                    let node = &mut self.nodes[row];
                    if node.slot == NO_INDEX {
                        node.slot = self.immovable_slots.len();
                        self.immovable_slots.try_reserve(1)?;
                        self.immovable_slots.push([NO_INDEX; MAX_WORKERS]);
                    }
                    let worker_slot = &mut self.immovable_slots[node.slot][worker];
                    if *worker_slot == NO_INDEX {
                        *worker_slot = target.velocities.len();
                        target.velocities.try_reserve(1)?;
                        target.velocities.push(world.bodies.get(row).velocity);
                    }
                    slots[i] = *worker_slot;
                }
            }
            target.groups.try_reserve(1)?;
            target.groups.push(LocalGroup {
                slots,
                index,
                first: target.rows.len(),
                len: group.len,
                kernel: group.velocity_kernel(),
            });
            target.rows.try_reserve(group.len)?;
            target
                .rows
                .extend_from_slice(&constraints.rows[group.first..group.first + group.len]);
        }
        Ok(())
    }

    pub(super) fn reserved_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>()
            + self.islands.capacity() * size_of::<Island>()
            + self.schedule.capacity() * size_of::<usize>()
            + self.immovable_slots.capacity() * size_of::<[usize; MAX_WORKERS]>()
            + self.records.capacity() * size_of::<SolverIslandBody2d>()
            + self.contacts.capacity() * size_of::<SolverIslandContact2d>()
    }
}

struct LocalGroup {
    slots: [usize; 2],
    index: usize,
    first: usize,
    len: usize,
    kernel: VelocityKernel,
}

#[derive(Default)]
pub(super) struct IslandBatch {
    velocities: Vec<Velocity2d>,
    scatter_bodies: Vec<(usize, usize)>,
    groups: Vec<LocalGroup>,
    rows: Vec<Row>,
    iterations: usize,
    pub(super) error: Option<(usize, usize, PhysicsError)>,
    pub(super) panicked: bool,
    pub(super) time: Duration,
    #[cfg(test)]
    delay: bool,
    #[cfg(test)]
    fail: bool,
}

impl IslandBatch {
    fn clear(&mut self, iterations: usize) {
        self.velocities.clear();
        self.scatter_bodies.clear();
        self.groups.clear();
        self.rows.clear();
        self.iterations = iterations;
        self.error = None;
        self.panicked = false;
    }

    pub(super) fn solve(&mut self, profile: bool) {
        let started = profile.then(Instant::now);
        self.panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            {
                if self.delay {
                    std::thread::sleep(Duration::from_micros(40));
                }
                assert!(!self.fail, "injected solver worker panic");
            }
            for iteration in 0..self.iterations {
                for group in &self.groups {
                    let velocities = self
                        .velocities
                        .get_disjoint_mut(group.slots)
                        .expect("disjoint prepared solver endpoints");
                    if let Err(error) = group.kernel.solve(
                        velocities,
                        &mut self.rows[group.first..group.first + group.len],
                    ) {
                        self.error = Some((iteration, group.index, error));
                        return;
                    }
                }
            }
        }))
        .is_err();
        self.time = elapsed(started);
    }

    pub(super) fn scatter(&self, bodies: &mut Dense<Body>, constraints: &mut Constraints) {
        for &(index, slot) in &self.scatter_bodies {
            bodies.get_mut(index).velocity = self.velocities[slot];
        }
        for local in &self.groups {
            let group = &constraints.groups[local.index];
            for (dst, src) in constraints.rows[group.first..group.first + group.len]
                .iter_mut()
                .zip(&self.rows[local.first..local.first + local.len])
            {
                dst.impulse = src.impulse;
            }
        }
    }

    pub(super) fn reserved_bytes(&self) -> usize {
        self.velocities.capacity() * size_of::<Velocity2d>()
            + self.scatter_bodies.capacity() * size_of::<(usize, usize)>()
            + self.groups.capacity() * size_of::<LocalGroup>()
            + self.rows.capacity() * size_of::<Row>()
    }
}
