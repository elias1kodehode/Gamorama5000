use std::collections::TryReserveError;
use std::error::Error;
use std::f64::consts::{PI, TAU};
use std::fmt;
use std::mem::size_of;

use super::schedule::UNITS_PER_TICK;
use super::{BodyId, Entity, PhysicsRuntime2d, PhysicsWorld2d, Pose2d, PresentationPose2d};

const MAX_ROWS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoseSampling2d {
    Latest,
    Interpolated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PoseHistoryStatus {
    #[default]
    Disabled,
    Enabled,
    StorageUnavailable,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PoseHistoryError {
    RowLimit,
    Reservation(TryReserveError),
}

impl fmt::Display for PoseHistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RowLimit => write!(f, "pose history supports at most {MAX_ROWS} binding rows"),
            Self::Reservation(error) => write!(f, "reserving pose history: {error}"),
        }
    }
}

impl Error for PoseHistoryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Reservation(error) => Some(error),
            Self::RowLimit => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PoseHistoryStats {
    pub status: PoseHistoryStatus,
    pub live_rows: usize,
    pub row_capacity: usize,
    pub live_payload_bytes: usize,
    /// Actual vector capacity times pair size. Allocator overhead is excluded.
    pub reserved_payload_bytes: usize,
    /// Scheduler fraction in billionths of a tick, including during pause.
    pub remainder: u32,
    /// New endpoints recorded at successful tick boundaries.
    pub captures: u64,
    /// Binding rows initialized or collapsed to a single authoritative pose.
    pub reseeds: u64,
    /// History rows invalidated by binding removal or storage release.
    pub removals: u64,
    pub storage_failures: u64,
}

#[derive(Clone, Copy)]
pub(super) struct PosePair {
    pub(super) previous: Pose2d,
    pub(super) current: Pose2d,
}

impl PosePair {
    fn seed(pose: Pose2d) -> Self {
        Self {
            previous: pose,
            current: pose,
        }
    }

    pub(super) fn sample(self, alpha: f64) -> Pose2d {
        debug_assert!((0.0..=1.0).contains(&alpha));
        if alpha == 0.0 {
            return self.previous;
        }
        if alpha == 1.0 {
            return self.current;
        }
        if self.previous == self.current {
            return self.previous;
        }
        let [x, y] = self.previous.position;
        let [end_x, end_y] = self.current.position;
        let mut arc = (self.current.angle - self.previous.angle).rem_euclid(TAU);
        if arc >= PI {
            arc -= TAU;
        }
        Pose2d {
            position: [x + alpha * (end_x - x), y + alpha * (end_y - y)],
            angle: self.previous.angle + alpha * arc,
        }
    }
}

#[derive(Default)]
pub(super) struct PoseHistory {
    pub(super) rows: Option<Vec<PosePair>>,
    stats: PoseHistoryStats,
    #[cfg(test)]
    pub(super) fail_next_reservation: bool,
    #[cfg(test)]
    pub(super) panic_next_reservation: bool,
}

fn reserve_rows(
    rows: &mut Vec<PosePair>,
    needed: usize,
    #[cfg(test)] fail_next_reservation: &mut bool,
    #[cfg(test)] panic_next_reservation: &mut bool,
) -> Result<(), PoseHistoryError> {
    if needed > MAX_ROWS {
        return Err(PoseHistoryError::RowLimit);
    }
    if needed > rows.capacity() {
        #[cfg(test)]
        if *panic_next_reservation {
            *panic_next_reservation = false;
            panic!("injected pose history reservation panic");
        }
        #[cfg(test)]
        if std::mem::take(fail_next_reservation) {
            return Err(PoseHistoryError::Reservation(
                rows.try_reserve_exact(usize::MAX).unwrap_err(),
            ));
        }
        let capacity = needed.max(rows.capacity().saturating_mul(2)).min(MAX_ROWS);
        rows.try_reserve_exact(capacity - rows.len())
            .map_err(PoseHistoryError::Reservation)?;
    }
    Ok(())
}

impl PoseHistory {
    fn reserve(&mut self, rows: &mut Vec<PosePair>, needed: usize) -> Result<(), PoseHistoryError> {
        reserve_rows(
            rows,
            needed,
            #[cfg(test)]
            &mut self.fail_next_reservation,
            #[cfg(test)]
            &mut self.panic_next_reservation,
        )
    }

    fn disable(&mut self, status: PoseHistoryStatus) {
        if let Some(rows) = self.rows.take() {
            self.stats.removals = self.stats.removals.saturating_add(rows.len() as u64);
        }
        self.stats.status = status;
    }

    pub(super) fn push(&mut self, pose: Pose2d) {
        let Some(rows) = &mut self.rows else {
            return;
        };
        let needed = rows.len() + 1;
        let reserved = reserve_rows(
            rows,
            needed,
            #[cfg(test)]
            &mut self.fail_next_reservation,
            #[cfg(test)]
            &mut self.panic_next_reservation,
        );
        if reserved.is_ok() {
            rows.push(PosePair::seed(pose));
            self.stats.reseeds = self.stats.reseeds.saturating_add(1);
        } else {
            self.stats.storage_failures = self.stats.storage_failures.saturating_add(1);
            self.disable(PoseHistoryStatus::StorageUnavailable);
        }
    }

    pub(super) fn remove(&mut self, row: usize) {
        if let Some(rows) = &mut self.rows {
            rows.swap_remove(row);
            self.stats.removals = self.stats.removals.saturating_add(1);
        }
    }

    pub(super) fn seed_row(&mut self, row: usize, pose: Pose2d) {
        if let Some(rows) = &mut self.rows {
            rows[row] = PosePair::seed(pose);
            self.stats.reseeds = self.stats.reseeds.saturating_add(1);
        }
    }

    pub(super) fn capture(&mut self, physics: &PhysicsWorld2d, bindings: &[(Entity, BodyId)]) {
        let Some(rows) = &mut self.rows else { return };
        debug_assert_eq!(rows.len(), bindings.len());
        for (pair, &(_, body)) in rows.iter_mut().zip(bindings) {
            *pair = PosePair {
                previous: pair.current,
                current: physics.body(body).expect("binding owns a live body").pose,
            };
        }
        self.stats.captures = self.stats.captures.saturating_add(rows.len() as u64);
    }
}

/// Read-only view of the runtime and one admitted interpolation phase.
pub struct PoseSampler2d<'a> {
    runtime: &'a PhysicsRuntime2d,
    alpha: Option<f64>,
}

impl PoseSampler2d<'_> {
    /// The admitted interpolation factor, or 1 while paused.
    /// Latest and storage fallback return `None`.
    pub fn alpha(&self) -> Option<f64> {
        self.alpha
    }

    /// Read a live binding in presentation coordinates. A stale, foreign
    /// or unbound entity returns `None`.
    pub fn pose(&self, entity: Entity) -> Option<PresentationPose2d> {
        let runtime = self.runtime;
        let &row = runtime.entities.get(&entity)?;
        if !runtime.ecs.is_alive(entity) {
            return None;
        }
        let body = runtime.physics.body(runtime.bindings[row].1).ok()?;
        let pose = match self.alpha {
            Some(alpha) => runtime.pose_history.rows.as_ref()?[row].sample(alpha),
            None => body.pose,
        };
        Some(runtime.scale.pose(pose))
    }
}

impl PhysicsRuntime2d {
    /// Enable and seed history for existing bindings, or release its storage.
    /// An explicit enable failure leaves the prior selection intact.
    pub fn set_pose_history_enabled(&mut self, enabled: bool) -> Result<(), PoseHistoryError> {
        let history = &mut self.pose_history;
        if !enabled {
            history.disable(PoseHistoryStatus::Disabled);
        } else if history.rows.is_none() {
            let mut rows = Vec::new();
            if let Err(error) = history.reserve(&mut rows, self.bindings.len()) {
                history.stats.storage_failures = history.stats.storage_failures.saturating_add(1);
                return Err(error);
            }
            for &(_, body) in &self.bindings {
                rows.push(PosePair::seed(
                    self.physics
                        .body(body)
                        .expect("binding owns a live body")
                        .pose,
                ));
            }
            history.stats.reseeds = history.stats.reseeds.saturating_add(rows.len() as u64);
            history.stats.status = PoseHistoryStatus::Enabled;
            history.rows = Some(rows);
        }
        Ok(())
    }

    /// Reseed after a caller-owned time-scale or presentation discontinuity.
    /// The authoritative scheduler and its remainder are preserved.
    pub fn reset_pose_history(&mut self) {
        let history = &mut self.pose_history;
        let Some(rows) = &mut history.rows else {
            return;
        };
        debug_assert_eq!(rows.len(), self.bindings.len());
        for (pair, &(_, body)) in rows.iter_mut().zip(&self.bindings) {
            *pair = PosePair::seed(
                self.physics
                    .body(body)
                    .expect("binding owns a live body")
                    .pose,
            );
        }
        history.stats.reseeds = history.stats.reseeds.saturating_add(rows.len() as u64);
    }

    /// Sample committed or interpolated poses without altering runtime state.
    /// Running interpolation uses only admitted scheduler time.
    ///
    /// ```
    /// use gamorama5000_engine::physics::{BodyDesc2d, BodyMode2d, Pose2d, StepConfig2d};
    /// use gamorama5000_engine::physics::runtime::{
    ///     PhysicsRuntime2d, PoseSampling2d, PresentationScale2d,
    /// };
    /// let mut runtime = PhysicsRuntime2d::new(
    ///     StepConfig2d::default(), PresentationScale2d::default(), 4,
    /// )?;
    /// runtime.set_pose_history_enabled(true)?;
    /// let (entity, _) = runtime.spawn_bound(BodyDesc2d {
    ///     pose: Pose2d::default(), mode: BodyMode2d::Static,
    /// }, None)?;
    /// let sampler = runtime.presentation_sampler(PoseSampling2d::Interpolated);
    /// assert_eq!(sampler.pose(entity).unwrap().position(), [0.0; 2]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn presentation_sampler(&self, mode: PoseSampling2d) -> PoseSampler2d<'_> {
        let alpha = (mode == PoseSampling2d::Interpolated && self.pose_history.rows.is_some())
            .then(|| {
                if self.scheduler.is_paused() {
                    1.0
                } else {
                    f64::from(self.scheduler.remainder()) / UNITS_PER_TICK as f64
                }
            });
        PoseSampler2d {
            runtime: self,
            alpha,
        }
    }

    pub fn pose_history_stats(&self) -> PoseHistoryStats {
        let mut stats = self.pose_history.stats;
        stats.remainder = self.scheduler.remainder();
        if let Some(rows) = &self.pose_history.rows {
            stats.live_rows = rows.len();
            stats.row_capacity = rows.capacity();
            stats.live_payload_bytes = rows.len() * size_of::<PosePair>();
            stats.reserved_payload_bytes = rows.capacity() * size_of::<PosePair>();
        }
        stats
    }
}
