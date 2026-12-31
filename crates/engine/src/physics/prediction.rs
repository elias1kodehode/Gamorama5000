//! Bounded background execution of independent, serial physics worlds.

use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::io;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{BodyId, MAX_WORKERS, PhysicsBranch2d, PhysicsError, PhysicsWorldSnapshot2d, Pose2d};

const MAX_QUEUED: usize = 64;
const MAX_HORIZON: u16 = 4096;
const STACK_BYTES: usize = 1024 * 1024;

/// Application tags are delivered unchanged. Compare them with the live
/// scene before using a prediction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PredictionRequest2d {
    pub horizon: u16,
    pub scene_revision: u64,
    pub input_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PredictionJob2d {
    /// Monotonic within the executor that accepted this job.
    pub id: u64,
    pub source_tick: u64,
    pub request: PredictionRequest2d,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PredictionTimings2d {
    pub queued: Duration,
    pub fork: Duration,
    pub inputs: Duration,
    pub simulation: Duration,
    pub total: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PredictionStage2d {
    Fork,
    Inputs,
    Tracking,
    Step,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PredictionFailure2d {
    Cancelled,
    ExecutorClosed,
    WorkerPanicked,
    Physics {
        stage: PredictionStage2d,
        completed: u16,
        error: PhysicsError,
    },
}

impl fmt::Display for PredictionFailure2d {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("prediction cancelled"),
            Self::ExecutorClosed => f.write_str("prediction executor closed"),
            Self::WorkerPanicked => f.write_str("prediction job panicked"),
            Self::Physics { stage, error, .. } => write!(f, "prediction {stage:?} failed: {error}"),
        }
    }
}

impl Error for PredictionFailure2d {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Physics { error, .. } => Some(error),
            _ => None,
        }
    }
}

pub struct PredictionResult2d {
    pub job: PredictionJob2d,
    pub timings: PredictionTimings2d,
    /// Only a fully committed prediction returns a branch.
    pub outcome: Result<PredictedBranch2d, PredictionFailure2d>,
}

pub struct PredictedBranch2d {
    pub branch: PhysicsBranch2d,
    /// Initial pose followed by each committed tick, or empty when no
    /// body was selected for tracking.
    pub trajectory: Vec<Pose2d>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PredictionSubmitError2d {
    InvalidHorizon,
    QueueFull,
    JobIdsExhausted,
}

impl fmt::Display for PredictionSubmitError2d {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidHorizon => "prediction horizon must be 1 through 4096 ticks",
            Self::QueueFull => "prediction queue is full",
            Self::JobIdsExhausted => "prediction job identities exhausted",
        })
    }
}

impl Error for PredictionSubmitError2d {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PredictionStorage2d {
    pub workers: usize,
    pub active: usize,
    pub queued: usize,
    pub queue_limit: usize,
    /// Queue vector payload. Snapshot, callback and branch allocations are separate.
    pub queue_reserved_bytes: usize,
    /// Sum of requested stack sizes. Actual reservation is platform-dependent.
    pub requested_stack_bytes: usize,
}

/// A single, bounded result slot. Poll or wait to consume the outcome.
/// Dropping the ticket requests cancellation without waiting for a worker.
pub struct PredictionTicket2d {
    job: PredictionJob2d,
    queue: Weak<Queue>,
    cancelled: Arc<AtomicBool>,
    result: Receiver<PredictionResult2d>,
}

impl PredictionTicket2d {
    pub fn job(&self) -> PredictionJob2d {
        self.job
    }

    /// Remove a queued job or ask a running job to stop at a tick boundary.
    /// A result that is already completing can still arrive successfully.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Some(queue) = self.queue.upgrade() {
            let removed = {
                let mut state = queue.state.lock().unwrap_or_else(PoisonError::into_inner);
                state
                    .pending
                    .iter()
                    .position(|job| job.job.id == self.job.id)
                    .and_then(|index| state.pending.remove(index))
            };
            if let Some(job) = removed {
                job.stop(PredictionFailure2d::Cancelled);
            }
        }
    }

    /// Returns `Ok(None)` while work is pending. After consuming the only
    /// result, another poll returns `Disconnected`.
    pub fn try_take(&self) -> Result<Option<PredictionResult2d>, mpsc::RecvError> {
        match self.result.try_recv() {
            Ok(result) => Ok(Some(result)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(mpsc::RecvError),
        }
    }

    pub fn wait(self) -> Result<PredictionResult2d, mpsc::RecvError> {
        self.result.recv()
    }
}

impl Drop for PredictionTicket2d {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Owns a fixed worker set. All submitted branches use the ordinary serial
/// step. Dropping the executor closes the queue, asks running jobs to stop,
/// and joins the workers. Application input callbacks must return promptly.
pub struct PredictionExecutor2d {
    queue: Arc<Queue>,
    workers: Vec<JoinHandle<()>>,
    next_id: u64,
}

impl PredictionExecutor2d {
    /// Start 1 through 24 workers and reserve 1 through 64 waiting jobs.
    /// The requested worker count is explicit and is never increased by the executor.
    pub fn new(workers: usize, queued: usize) -> io::Result<Self> {
        if !(1..=MAX_WORKERS).contains(&workers) || !(1..=MAX_QUEUED).contains(&queued) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "prediction worker or queue limit",
            ));
        }
        let mut pending = VecDeque::new();
        pending
            .try_reserve_exact(queued)
            .map_err(io::Error::other)?;
        let mut executor = Self {
            queue: Arc::new(Queue {
                state: Mutex::new(State { pending, active: 0 }),
                ready: Condvar::new(),
                closing: AtomicBool::new(false),
                limit: queued,
            }),
            workers: Vec::new(),
            next_id: 0,
        };
        executor
            .workers
            .try_reserve_exact(workers)
            .map_err(io::Error::other)?;
        for index in 0..workers {
            let queue = Arc::clone(&executor.queue);
            executor.workers.push(
                thread::Builder::new()
                    .name(format!("physics-prediction-{index}"))
                    .stack_size(STACK_BYTES)
                    .spawn(move || work(&queue))?,
            );
        }
        Ok(executor)
    }

    pub fn storage(&self) -> PredictionStorage2d {
        let state = self.queue.state.lock().unwrap();
        PredictionStorage2d {
            workers: self.workers.len(),
            active: state.active,
            queued: state.pending.len(),
            queue_limit: self.queue.limit,
            queue_reserved_bytes: state.pending.capacity() * size_of::<Job>(),
            requested_stack_bytes: self.workers.len() * STACK_BYTES,
        }
    }

    /// Transfer a prepared branch to a worker. Submission consumes the
    /// supplied branch, including when admission fails.
    pub fn submit_branch(
        &mut self,
        branch: PhysicsBranch2d,
        request: PredictionRequest2d,
        tracked: Option<BodyId>,
    ) -> Result<PredictionTicket2d, PredictionSubmitError2d> {
        self.submit(branch.world.completed_ticks(), request, || {
            Source::Prepared(Box::new(branch), tracked)
        })
    }

    /// Fork an immutable snapshot on a worker and apply hypothetical inputs
    /// once before advancing. Source handles must be translated via the
    /// branch's handle map. Return a branch body to track its trajectory.
    /// The closure may capture owned Send inputs.
    pub fn submit_snapshot(
        &mut self,
        snapshot: Arc<PhysicsWorldSnapshot2d>,
        request: PredictionRequest2d,
        prepare: impl FnOnce(&mut PhysicsBranch2d) -> Result<Option<BodyId>, PhysicsError>
        + Send
        + 'static,
    ) -> Result<PredictionTicket2d, PredictionSubmitError2d> {
        self.submit(snapshot.info().tick, request, || {
            Source::Snapshot(snapshot, Box::new(prepare))
        })
    }

    fn submit(
        &mut self,
        source_tick: u64,
        request: PredictionRequest2d,
        source: impl FnOnce() -> Source,
    ) -> Result<PredictionTicket2d, PredictionSubmitError2d> {
        if !(1..=MAX_HORIZON).contains(&request.horizon) {
            return Err(PredictionSubmitError2d::InvalidHorizon);
        }
        let mut state = self.queue.state.lock().unwrap();
        if state.pending.len() == self.queue.limit {
            return Err(PredictionSubmitError2d::QueueFull);
        }
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(PredictionSubmitError2d::JobIdsExhausted)?;
        let job = PredictionJob2d {
            id: self.next_id,
            source_tick,
            request,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let (send, result) = mpsc::sync_channel(1);
        state.pending.push_back(Job {
            job,
            source: source(),
            submitted: Instant::now(),
            result: send,
            cancelled: Arc::clone(&cancelled),
        });
        self.queue.ready.notify_one();
        Ok(PredictionTicket2d {
            job,
            queue: Arc::downgrade(&self.queue),
            cancelled,
            result,
        })
    }
}

impl Drop for PredictionExecutor2d {
    fn drop(&mut self) {
        let remaining = {
            let mut state = self
                .queue
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.queue.closing.store(true, Ordering::Relaxed);
            let remaining = std::mem::take(&mut state.pending);
            self.queue.ready.notify_all();
            remaining
        };
        for job in remaining {
            job.stop(PredictionFailure2d::ExecutorClosed);
        }
        for worker in self.workers.drain(..) {
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

type Prepare = Box<dyn FnOnce(&mut PhysicsBranch2d) -> Result<Option<BodyId>, PhysicsError> + Send>;

enum Source {
    Prepared(Box<PhysicsBranch2d>, Option<BodyId>),
    Snapshot(Arc<PhysicsWorldSnapshot2d>, Prepare),
}

struct Job {
    job: PredictionJob2d,
    source: Source,
    submitted: Instant,
    result: SyncSender<PredictionResult2d>,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    fn stop(self, failure: PredictionFailure2d) {
        let Self {
            source,
            job,
            result,
            submitted,
            ..
        } = self;
        let total = submitted.elapsed();
        // Keep caller-owned callback and world destruction outside the queue lock.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(source)));
        let _ = result.send(PredictionResult2d {
            job,
            timings: PredictionTimings2d {
                queued: total,
                total,
                ..Default::default()
            },
            outcome: Err(failure),
        });
    }
}

struct State {
    pending: VecDeque<Job>,
    active: usize,
}

struct Queue {
    state: Mutex<State>,
    ready: Condvar,
    closing: AtomicBool,
    limit: usize,
}

fn work(queue: &Queue) {
    loop {
        let job = {
            let mut state = queue.state.lock().unwrap();
            while state.pending.is_empty() && !queue.closing.load(Ordering::Relaxed) {
                state = queue.ready.wait(state).unwrap();
            }
            let Some(job) = state.pending.pop_front() else {
                return;
            };
            state.active += 1;
            job
        };
        let Job {
            job,
            source,
            submitted,
            result,
            cancelled,
        } = job;
        let mut timings = PredictionTimings2d {
            queued: submitted.elapsed(),
            ..Default::default()
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            predict(source, job.request.horizon, queue, &cancelled, &mut timings)
        }))
        .unwrap_or(Err(PredictionFailure2d::WorkerPanicked));
        timings.total = submitted.elapsed();
        queue.state.lock().unwrap().active -= 1;
        let _ = result.send(PredictionResult2d {
            job,
            timings,
            outcome,
        });
    }
}

fn predict(
    source: Source,
    horizon: u16,
    queue: &Queue,
    cancelled: &AtomicBool,
    timings: &mut PredictionTimings2d,
) -> Result<PredictedBranch2d, PredictionFailure2d> {
    let boundary = || {
        if queue.closing.load(Ordering::Relaxed) {
            Err(PredictionFailure2d::ExecutorClosed)
        } else if cancelled.load(Ordering::Relaxed) {
            Err(PredictionFailure2d::Cancelled)
        } else {
            Ok(())
        }
    };
    boundary()?;
    let (mut branch, tracked) = match source {
        Source::Prepared(branch, tracked) => (*branch, tracked),
        Source::Snapshot(snapshot, prepare) => {
            let start = Instant::now();
            let branch = snapshot.fork();
            timings.fork = start.elapsed();
            let mut branch = branch.map_err(|error| PredictionFailure2d::Physics {
                stage: PredictionStage2d::Fork,
                completed: 0,
                error,
            })?;
            boundary()?;
            let start = Instant::now();
            let prepared = prepare(&mut branch);
            timings.inputs = start.elapsed();
            let tracked = prepared.map_err(|error| PredictionFailure2d::Physics {
                stage: PredictionStage2d::Inputs,
                completed: 0,
                error,
            })?;
            (branch, tracked)
        }
    };
    let mut trajectory = Vec::new();
    let tracking_error = |error| PredictionFailure2d::Physics {
        stage: PredictionStage2d::Tracking,
        completed: 0,
        error,
    };
    if let Some(body) = tracked {
        trajectory
            .try_reserve_exact(usize::from(horizon) + 1)
            .map_err(|error| tracking_error(error.into()))?;
        trajectory.push(branch.world.body(body).map_err(tracking_error)?.pose);
    }
    let start = Instant::now();
    let result = (|| {
        for completed in 0..horizon {
            boundary()?;
            branch
                .world
                .step()
                .map_err(|error| PredictionFailure2d::Physics {
                    stage: PredictionStage2d::Step,
                    completed,
                    error,
                })?;
            if let Some(body) = tracked {
                let state =
                    branch
                        .world
                        .body(body)
                        .map_err(|error| PredictionFailure2d::Physics {
                            stage: PredictionStage2d::Tracking,
                            completed: completed + 1,
                            error,
                        })?;
                trajectory.push(state.pose);
            }
        }
        boundary()?;
        Ok(PredictedBranch2d { branch, trajectory })
    })();
    timings.simulation = start.elapsed();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::PhysicsWorld2d;

    #[test]
    fn dropping_ticket_and_executor_with_poisoned_queue_mutex_does_not_abort() {
        let mut executor = PredictionExecutor2d::new(1, 4).unwrap();
        let world = PhysicsWorld2d::new().unwrap();
        let branch = world.fork().unwrap();
        let ticket = executor
            .submit_branch(
                branch,
                PredictionRequest2d {
                    horizon: 1,
                    scene_revision: 1,
                    input_revision: 1,
                },
                None,
            )
            .unwrap();

        let queue = Arc::clone(&executor.queue);
        let poison = thread::spawn(move || {
            let _guard = queue.state.lock().unwrap();
            panic!("intentional poison for drop regression test");
        });
        assert!(poison.join().is_err());
        assert!(executor.queue.state.is_poisoned());

        // Dropping both during normal execution and during unwinding must not panic or abort.
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ticket = ticket;
            let _executor = executor;
            panic!("unwind while queue mutex is poisoned");
        }));
        assert!(unwound.is_err());
    }
}
