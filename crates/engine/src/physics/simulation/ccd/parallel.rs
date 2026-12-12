//! Dedicated angular geometry workers. No world or solver state crosses a channel.

#[cfg(test)]
#[path = "tests_parallel.rs"]
mod tests;

use std::io;
use std::mem::size_of;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::angular::{self, AngularPair, Prediction, Window};
use super::{CcdStats, PhysicsError, elapsed};
use crate::physics::PhysicsWorld2d;
use crate::physics::simulation::constraints::Constraints;
use crate::physics::simulation::islands::{
    IslandBatch, IslandWorkspace, ParallelSolverStats2d, ParallelSolverTimings2d,
};

const STACK_BYTES: usize = 1024 * 1024;
const MAX_WORKERS: usize = 24;
pub(super) const WAVE_SIZE: usize = 256;
pub(super) const MIN_PAIRS: usize = 48;
pub(super) const MAX_WORKER_SAMPLES: usize = angular::TICK_SAMPLES;
const MIN_WORKER_PAIRS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParallelGeometryStats2d {
    pub waves: usize,
    pub tasks: usize,
    /// Executed worker separation samples, including speculative work.
    pub worker_samples: usize,
    /// Worker samples delivered to the authoritative serial reduction.
    pub applied_samples: usize,
    pub repeated_on_caller: usize,
    /// Remaining search ranges left on the caller after costly reconciliation.
    pub unstable_ranges: usize,
    /// Across waves, the number of workers that had an assigned range.
    pub worker_batches: usize,
    pub peak_worker_samples: usize,
}

impl ParallelGeometryStats2d {
    pub(super) fn stable_wave(&self) -> bool {
        self.repeated_on_caller <= self.tasks / 4
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct ParallelGeometryTimings2d {
    pub dispatch: Duration,
    pub wait: Duration,
    pub reduction: Duration,
    /// Sum of worker elapsed intervals. Workers can execute simultaneously.
    pub worker_sum: Duration,
    pub worker_peak: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GeometryExecutorStorage2d {
    pub configured_workers: usize,
    pub spawned_workers: usize,
    /// Retained payload of all reusable work and result vectors.
    pub reserved_bytes: usize,
    pub requested_stack_bytes: usize,
}

/// Persistent threads dedicated to immutable angular-pair evaluation.
/// An executor can be reused across worlds. A world never owns the executor.
pub struct GeometryExecutor2d {
    configured: usize,
    workers: Vec<Worker>,
    pub(super) tasks: Vec<AngularPair>,
    pub(super) output: Vec<Evaluation>,
    pub(in crate::physics::simulation) islands: IslandWorkspace,
    #[cfg(test)]
    pub(super) disturb: bool,
    #[cfg(test)]
    pub(super) fail_next: bool,
}

impl GeometryExecutor2d {
    /// Configure 1 through 24 workers. A count of one uses the caller
    /// without spawning an OS thread. The count is fixed until replacement.
    pub fn new(workers: usize) -> io::Result<Self> {
        if !(1..=MAX_WORKERS).contains(&workers) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "geometry worker count",
            ));
        }
        let mut executor = Self {
            configured: workers,
            workers: Vec::new(),
            tasks: Vec::new(),
            output: Vec::new(),
            islands: IslandWorkspace::default(),
            #[cfg(test)]
            disturb: false,
            #[cfg(test)]
            fail_next: false,
        };
        if workers > 1 {
            executor
                .workers
                .try_reserve_exact(workers)
                .map_err(io::Error::other)?;
            for index in 0..workers {
                executor.workers.push(Worker::start(index)?);
            }
        }
        Ok(executor)
    }

    pub fn storage(&self) -> GeometryExecutorStorage2d {
        GeometryExecutorStorage2d {
            configured_workers: self.configured,
            spawned_workers: self.workers.len(),
            reserved_bytes: self.tasks.capacity() * size_of::<AngularPair>()
                + self.output.capacity() * size_of::<Evaluation>()
                + self
                    .workers
                    .iter()
                    .map(|worker| {
                        worker.chunk.input.capacity() * size_of::<AngularPair>()
                            + worker.chunk.output.capacity() * size_of::<Evaluation>()
                    })
                    .sum::<usize>(),
            requested_stack_bytes: self.workers.len() * STACK_BYTES,
        }
    }

    pub(super) fn can_dispatch(&self) -> bool {
        !self.workers.is_empty()
    }

    pub(super) fn evaluate(
        &mut self,
        window: Window,
        limit: usize,
        profile: bool,
        stats: &mut ParallelGeometryStats2d,
        timings: &mut ParallelGeometryTimings2d,
    ) -> Result<(), PhysicsError> {
        let begin = profile.then(Instant::now);
        self.output.clear();
        self.output.try_reserve_exact(self.tasks.len())?;
        let workers = self
            .workers
            .len()
            .min(self.tasks.len().div_ceil(MIN_WORKER_PAIRS));
        let width = self.tasks.len().div_ceil(workers);
        let ranges = self.tasks.chunks(width);
        let active = ranges.len();
        let workers = &mut self.workers[..active];
        // Reserve all memory before sending the first chunk. A dispatch can
        // always drain the ranges that were accepted before a channel error.
        for (index, (worker, chunk)) in workers.iter_mut().zip(ranges).enumerate() {
            worker.chunk.input.clear();
            worker.chunk.output.clear();
            worker.chunk.input.try_reserve_exact(chunk.len())?;
            worker.chunk.output.try_reserve_exact(chunk.len())?;
            worker.chunk.input.extend_from_slice(chunk);
            worker.chunk.window = window;
            worker.chunk.limit = limit;
            worker.chunk.profile = profile;
            worker.chunk.failed = false;
            #[cfg(test)]
            {
                worker.chunk.delay = self.disturb && index.is_multiple_of(2);
                worker.chunk.fail = self.fail_next && index == 0;
            }
            #[cfg(not(test))]
            let _ = index;
        }
        #[cfg(test)]
        {
            self.fail_next = false;
        }

        let mut sent = 0;
        for worker in workers.iter_mut() {
            if worker
                .send
                .as_ref()
                .unwrap()
                .send(Task::Geometry(std::mem::take(&mut worker.chunk)))
                .is_err()
            {
                break;
            }
            sent += 1;
        }
        timings.dispatch += elapsed(begin);
        let begin = profile.then(Instant::now);
        let mut failed = sent != active;
        for worker in &mut workers[..sent] {
            match worker.receive.recv() {
                Ok(Task::Geometry(mut chunk)) => {
                    failed |= chunk.failed;
                    stats.peak_worker_samples = stats.peak_worker_samples.max(chunk.samples);
                    timings.worker_sum += chunk.elapsed;
                    timings.worker_peak = timings.worker_peak.max(chunk.elapsed);
                    stats.worker_samples += chunk.samples;
                    stats.tasks += chunk.output.len();
                    self.output.append(&mut chunk.output);
                    worker.chunk = chunk;
                }
                _ => failed = true,
            }
        }
        timings.wait += elapsed(begin);
        stats.waves += 1;
        stats.worker_batches += sent;
        if failed {
            return Err(PhysicsError::GeometryWorkerFailed);
        }
        Ok(())
    }

    pub(in crate::physics::simulation) fn solver_reserved_bytes(&self) -> usize {
        self.islands.reserved_bytes()
            + self
                .workers
                .iter()
                .map(|worker| worker.island.reserved_bytes())
                .sum::<usize>()
    }

    #[cfg(test)]
    pub(in crate::physics::simulation) fn close_worker(&mut self, index: usize) {
        self.workers[index].send.take();
    }

    pub(in crate::physics::simulation) fn solve(
        &mut self,
        world: &mut PhysicsWorld2d,
        constraints: &mut Constraints,
        iterations: usize,
        profile: bool,
        enabled: bool,
        (stats, timings): (&mut ParallelSolverStats2d, &mut ParallelSolverTimings2d),
    ) -> Result<bool, PhysicsError> {
        let count = self.islands.plan(
            world,
            constraints,
            iterations,
            if enabled { self.workers.len() } else { 0 },
            profile,
            (stats, timings),
        )?;
        if count == 0 {
            return Ok(false);
        }
        let workers = &mut self.workers[..count];
        let started = profile.then(Instant::now);
        self.islands.gather(
            world,
            constraints,
            workers.iter_mut().map(|worker| &mut worker.island),
            iterations,
        )?;
        timings.gather += elapsed(started);

        let started = profile.then(Instant::now);
        let mut sent = 0;
        for worker in workers.iter_mut() {
            let work = Task::Solve(std::mem::take(&mut worker.island), profile);
            if !worker
                .send
                .as_ref()
                .is_some_and(|send| send.send(work).is_ok())
            {
                break;
            }
            sent += 1;
        }
        timings.dispatch += elapsed(started);
        let started = profile.then(Instant::now);
        let mut failed = sent != count;
        let mut error = None;
        for worker in &mut workers[..sent] {
            match worker.receive.recv() {
                Ok(Task::Solve(mut batch, _)) => {
                    failed |= batch.panicked;
                    if let Some(candidate) = batch.error.take()
                        && error
                            .as_ref()
                            .is_none_or(|&(i, row, _)| (candidate.0, candidate.1) < (i, row))
                    {
                        error = Some(candidate);
                    }
                    timings.worker_sum += batch.time;
                    timings.worker_peak = timings.worker_peak.max(batch.time);
                    worker.island = batch;
                }
                _ => failed = true,
            }
        }
        timings.wait += elapsed(started);
        if failed {
            return Err(PhysicsError::SolverWorkerFailed);
        }
        if let Some((_, _, error)) = error {
            return Err(error);
        }
        let started = profile.then(Instant::now);
        for worker in workers {
            worker.island.scatter(&mut world.bodies, constraints);
        }
        timings.scatter += elapsed(started);
        Ok(true)
    }
}

impl Drop for GeometryExecutor2d {
    fn drop(&mut self) {
        for worker in &mut self.workers {
            worker.send.take();
        }
        for worker in self.workers.drain(..) {
            let _ = worker.thread.join();
        }
    }
}

enum Task {
    Geometry(Chunk),
    Solve(IslandBatch, bool),
}

struct Worker {
    send: Option<SyncSender<Task>>,
    receive: Receiver<Task>,
    chunk: Chunk,
    island: IslandBatch,
    thread: JoinHandle<()>,
}

impl Worker {
    fn start(index: usize) -> io::Result<Self> {
        let (send, commands) = mpsc::sync_channel::<Task>(1);
        let (results, receive) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .stack_size(STACK_BYTES)
            .name(format!("physics-worker-{index}"))
            .spawn(move || {
                while let Ok(mut task) = commands.recv() {
                    match &mut task {
                        Task::Geometry(chunk) => chunk.evaluate(),
                        Task::Solve(batch, profile) => batch.solve(*profile),
                    }
                    if results.send(task).is_err() {
                        return;
                    }
                }
            })?;
        Ok(Self {
            send: Some(send),
            receive,
            chunk: Chunk::default(),
            island: IslandBatch::default(),
            thread,
        })
    }
}

#[derive(Default)]
struct Chunk {
    input: Vec<AngularPair>,
    output: Vec<Evaluation>,
    window: Window,
    limit: usize,
    profile: bool,
    failed: bool,
    samples: usize,
    elapsed: Duration,
    #[cfg(test)]
    delay: bool,
    #[cfg(test)]
    fail: bool,
}

impl Chunk {
    fn evaluate(&mut self) {
        let started = self.profile.then(Instant::now);
        self.samples = 0;
        self.failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            {
                if self.delay {
                    thread::sleep(Duration::from_micros(30));
                }
                assert!(!self.fail, "injected geometry worker failure");
            }
            for &pair in &self.input {
                let mut stats = CcdStats::default();
                let result = angular::predict(pair, self.window, &mut stats, self.limit);
                self.samples += stats.angular_samples;
                self.output.push(Evaluation {
                    result,
                    samples: stats.angular_samples,
                    searched: stats.angular_tests != 0,
                    checked_prefix: stats.angular_prefix_checks != 0,
                    excluded: stats.angular_prefix_exclusions != 0,
                    initial_overlap: stats.initial_overlaps != 0,
                });
            }
        }))
        .is_err();
        self.elapsed = elapsed(started);
    }
}

pub(super) struct Evaluation {
    result: Result<Prediction, PhysicsError>,
    samples: usize,
    searched: bool,
    checked_prefix: bool,
    excluded: bool,
    initial_overlap: bool,
}

impl Evaluation {
    pub fn ordered(
        self,
        pair: AngularPair,
        window: Window,
        worker_prefix: Option<f64>,
        stats: &mut CcdStats,
    ) -> Result<Prediction, PhysicsError> {
        let remaining = angular::TICK_SAMPLES - stats.angular_samples;
        let samples = self.samples;
        let exhausted = matches!(
            self.result,
            Err(PhysicsError::SimulationLimit(
                "CCD angular samples per tick"
            ))
        );
        if window.prefix != worker_prefix
            || samples > remaining
            || (exhausted && samples != remaining)
        {
            stats.parallel.repeated_on_caller += 1;
            return angular::predict(pair, window, stats, angular::TICK_SAMPLES);
        }
        stats.angular_samples += samples;
        stats.toi_tests += usize::from(self.searched);
        stats.angular_tests += usize::from(self.searched);
        stats.angular_prefix_checks += usize::from(self.checked_prefix);
        stats.angular_prefix_exclusions += usize::from(self.excluded);
        stats.initial_overlaps += usize::from(self.initial_overlap);
        stats.parallel.applied_samples += samples;
        self.result
    }
}
