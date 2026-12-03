use std::error::Error;
use std::fmt;
use std::time::Duration;

pub(super) const UNITS_PER_TICK: u128 = 1_000_000_000;

/// Attempts to admit time or request a manual tick can fail before any tick runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    Frequency,
    CatchUpLimit,
    ManualWhileRunning,
    ElapsedOverflow,
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Frequency => "frequency must be between 30 and 240 Hz",
            Self::CatchUpLimit => "catch-up limit must be between 1 and 32 ticks",
            Self::ManualWhileRunning => "manual steps require a paused scheduler",
            Self::ElapsedOverflow => "elapsed time produces more than u64::MAX whole ticks",
        })
    }
}

impl Error for ScheduleError {}

/// Accounting for one scheduling call. Whole ticks removed from the accumulator
/// are either discarded by the budget or planned for execution. Planned ticks
/// are partitioned into completed, failed and unexecuted ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleReport {
    pub admitted: Duration,
    pub ignored_while_paused: Duration,
    pub discarded: u64,
    pub planned: u8,
    pub completed: u8,
    pub failed: u8,
    pub unexecuted: u8,
    pub manual: bool,
    /// Fraction of one tick, in billionths of a tick.
    pub remainder: u32,
}

/// Integer fixed-step time accounting with no wall-clock source.
pub struct FixedStepScheduler {
    frequency: u32,
    limit: u8,
    remainder: u32,
    paused: bool,
}

impl Default for FixedStepScheduler {
    fn default() -> Self {
        Self {
            frequency: 60,
            limit: 4,
            remainder: 0,
            paused: false,
        }
    }
}

impl FixedStepScheduler {
    pub fn new(frequency: u32, limit: u8) -> Result<Self, ScheduleError> {
        if !(30..=240).contains(&frequency) {
            return Err(ScheduleError::Frequency);
        }
        if !(1..=32).contains(&limit) {
            return Err(ScheduleError::CatchUpLimit);
        }
        Ok(Self {
            frequency,
            limit,
            ..Self::default()
        })
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub(super) fn remainder(&self) -> u32 {
        self.remainder
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Clear the fraction and resume, retaining the configured rate and limit.
    pub fn reset(&mut self) {
        self.remainder = 0;
        self.paused = false;
    }

    /// Admit the caller's elapsed duration, then execute at most the selected
    /// number of ticks. A callback error stops execution and drops all remaining
    /// planned ticks. Paused elapsed time and manual ticks leave the fraction alone.
    pub fn execute<E>(
        &mut self,
        elapsed: Duration,
        manual: bool,
        mut tick: impl FnMut() -> Result<(), E>,
    ) -> Result<(ScheduleReport, Option<E>), ScheduleError> {
        if manual && !self.paused {
            return Err(ScheduleError::ManualWhileRunning);
        }
        let mut report = ScheduleReport {
            remainder: self.remainder,
            manual,
            ..ScheduleReport::default()
        };
        if self.paused {
            report.ignored_while_paused = elapsed;
            report.planned = u8::from(manual);
        } else {
            let total = elapsed
                .as_nanos()
                .checked_mul(u128::from(self.frequency))
                .and_then(|scaled| scaled.checked_add(u128::from(self.remainder)))
                .ok_or(ScheduleError::ElapsedOverflow)?;
            let due = u64::try_from(total / UNITS_PER_TICK)
                .map_err(|_| ScheduleError::ElapsedOverflow)?;
            report.admitted = elapsed;
            report.planned = due.min(u64::from(self.limit)) as u8;
            report.discarded = due - u64::from(report.planned);
            self.remainder = (total % UNITS_PER_TICK) as u32;
            report.remainder = self.remainder;
        }
        for _ in 0..report.planned {
            if let Err(error) = tick() {
                report.failed = 1;
                report.unexecuted = report.planned - report.completed - 1;
                return Ok((report, Some(error)));
            }
            report.completed += 1;
        }
        Ok((report, None))
    }
}
