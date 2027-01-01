use std::time::{Duration, Instant};

/// Default fixed update interval (60 Hz), rounded up to the nearest nanosecond
/// (`16_666_667 ns`) so a 60 Hz update tick always meets or exceeds a 60 Hz
/// `FixedStepScheduler` step on tick 0.
pub(crate) const UPDATE_INTERVAL: Duration = Duration::from_nanos(1_000_000_000_u64.div_ceil(60));
const MIN_UPDATE_RATE_HZ: u16 = 1;
const MAX_UPDATE_RATE_HZ: u16 = 1000;
const MIN_UPDATE_INTERVAL: Duration = Duration::from_millis(1);
const MAX_UPDATE_INTERVAL: Duration = Duration::from_secs(1);
const MAX_DELTA: Duration = Duration::from_millis(100);

pub(crate) fn update_interval_from_hz(hz: u16) -> Result<Duration, &'static str> {
    if !(MIN_UPDATE_RATE_HZ..=MAX_UPDATE_RATE_HZ).contains(&hz) {
        return Err("update rate must be between 1 and 1000 Hz");
    }
    Ok(Duration::from_nanos(
        1_000_000_000_u64.div_ceil(u64::from(hz)),
    ))
}

pub(crate) fn validate_update_interval(interval: Duration) -> Result<Duration, &'static str> {
    if interval.is_zero() {
        return Err("update interval must be greater than zero");
    }
    if interval < MIN_UPDATE_INTERVAL || interval > MAX_UPDATE_INTERVAL {
        return Err("update interval must be between 1 ms and 1 s");
    }
    Ok(interval)
}

/// Ceiling for timer-driven redraw requests. OS redraws and successful
/// presentations have their own cadence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RedrawRate(u16);

impl RedrawRate {
    pub fn new(hz: u16) -> Option<Self> {
        (1..=240).contains(&hz).then_some(Self(hz))
    }

    pub fn hz(self) -> u16 {
        self.0
    }

    fn interval(self) -> Duration {
        Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(self.0)))
    }
}

pub(crate) struct RedrawTiming {
    interval: Duration,
    deadline: Option<Instant>,
    pending: bool,
}

impl RedrawTiming {
    pub(crate) fn new(rate: RedrawRate) -> Self {
        Self {
            interval: rate.interval(),
            deadline: None,
            pending: false,
        }
    }

    pub(crate) fn request_if_due(&mut self, now: Instant, drawable: bool) -> bool {
        if !drawable {
            self.deadline = None;
            self.pending = false;
            return false;
        }
        if !self.pending && self.deadline.is_none_or(|deadline| now >= deadline) {
            self.pending = true;
            self.deadline = Some(now + self.interval);
            return true;
        }
        false
    }

    pub(crate) fn observed_redraw(&mut self, now: Instant) {
        if !self.pending {
            // An OS redraw already serviced this draw opportunity.
            self.deadline = Some(now + self.interval);
        }
        self.pending = false;
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        if self.pending { None } else { self.deadline }
    }
}

pub(crate) struct UpdateTiming {
    interval: Duration,
    max_delta: Duration,
    last_update: Instant,
    next_deadline: Instant,
}

impl UpdateTiming {
    #[cfg(test)]
    pub(crate) fn new(ready_at: Instant) -> Self {
        Self::with_interval(ready_at, UPDATE_INTERVAL)
    }

    pub(crate) fn with_interval(ready_at: Instant, interval: Duration) -> Self {
        debug_assert!(!interval.is_zero());
        Self {
            interval,
            max_delta: MAX_DELTA.max(interval),
            last_update: ready_at,
            next_deadline: ready_at + interval,
        }
    }

    pub(crate) fn next_deadline(&self) -> Instant {
        self.next_deadline
    }

    pub(crate) fn update_if_due(&mut self, now: Instant) -> Option<Duration> {
        if now < self.next_deadline {
            return None;
        }

        let elapsed = now.duration_since(self.last_update);
        self.last_update = now;
        self.next_deadline += self.interval;
        self.skip_missed_deadline(now);
        Some(elapsed.min(self.max_delta))
    }

    // Rebase once the following deadline has already passed, including when
    // application code takes longer than the time left before that deadline.
    pub(crate) fn skip_missed_deadline(&mut self, now: Instant) {
        if self.next_deadline <= now {
            self.next_deadline = now + self.interval;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RedrawRate, RedrawTiming, UPDATE_INTERVAL, UpdateTiming};
    use std::time::{Duration, Instant};

    #[test]
    fn early_and_repeated_checks_do_not_trigger_extra_updates() {
        let ready = Instant::now();
        let mut timing = UpdateTiming::new(ready);
        let first_deadline = ready + UPDATE_INTERVAL;

        assert_eq!(timing.next_deadline(), first_deadline);
        assert_eq!(timing.update_if_due(ready), None);
        assert_eq!(timing.update_if_due(ready + UPDATE_INTERVAL / 2), None);
        assert_eq!(timing.next_deadline(), first_deadline);
        assert_eq!(timing.update_if_due(first_deadline), Some(UPDATE_INTERVAL));
        assert_eq!(timing.update_if_due(first_deadline), None);
    }

    #[test]
    fn a_slightly_late_update_measures_elapsed_time_without_shifting_the_deadline() {
        let ready = Instant::now();
        let mut timing = UpdateTiming::new(ready);
        let lateness = Duration::from_millis(4);
        let first_update = ready + UPDATE_INTERVAL + lateness;
        let second_deadline = ready + UPDATE_INTERVAL * 2;

        assert_eq!(
            timing.update_if_due(first_update),
            Some(UPDATE_INTERVAL + lateness)
        );
        timing.skip_missed_deadline(first_update + Duration::from_millis(1));
        assert_eq!(timing.next_deadline(), second_deadline);
        assert_eq!(
            timing.update_if_due(second_deadline),
            Some(UPDATE_INTERVAL - lateness)
        );
    }

    #[test]
    fn a_long_stall_clamps_delta_and_discards_expired_updates() {
        let ready = Instant::now();
        let mut timing = UpdateTiming::new(ready);
        let late = ready + Duration::from_secs(2);

        assert_eq!(timing.update_if_due(late), Some(Duration::from_millis(100)));
        assert_eq!(timing.next_deadline(), late + UPDATE_INTERVAL);
        assert_eq!(timing.update_if_due(late), None);
        assert_eq!(
            timing.update_if_due(late + UPDATE_INTERVAL),
            Some(UPDATE_INTERVAL)
        );
    }

    #[test]
    fn a_callback_that_reaches_the_next_deadline_defers_the_next_update() {
        let ready = Instant::now();
        let mut timing = UpdateTiming::new(ready);
        let started = ready + UPDATE_INTERVAL;
        let finished = started + UPDATE_INTERVAL;

        assert_eq!(timing.update_if_due(started), Some(UPDATE_INTERVAL));
        timing.skip_missed_deadline(finished);
        assert_eq!(timing.next_deadline(), finished + UPDATE_INTERVAL);
        assert_eq!(timing.update_if_due(finished), None);
        assert_eq!(
            timing.update_if_due(finished + UPDATE_INTERVAL),
            Some(UPDATE_INTERVAL * 2)
        );
    }

    #[test]
    fn redraw_timer_coalesces_and_skips_expired_deadlines() {
        assert!(RedrawRate::new(0).is_none());
        assert!(RedrawRate::new(241).is_none());
        assert_eq!(
            RedrawRate::new(1).unwrap().interval(),
            Duration::from_secs(1)
        );
        assert_eq!(
            RedrawRate::new(240).unwrap().interval(),
            Duration::from_nanos(4_166_667)
        );
        let now = Instant::now();
        let rate = RedrawRate::new(200).unwrap();
        let mut timing = RedrawTiming::new(rate);
        let mut updates = UpdateTiming::new(now);
        assert!(!timing.request_if_due(now, false));
        assert!(timing.request_if_due(now, true));
        assert!(!timing.request_if_due(now + rate.interval(), true));
        assert_eq!(timing.next_deadline(), None);
        timing.observed_redraw(now + rate.interval());
        assert!(timing.request_if_due(now + rate.interval(), true));
        // These opportunities leave update admission unchanged.
        assert_eq!(updates.update_if_due(now + rate.interval() * 2), None);
        let late = now + Duration::from_secs(1);
        timing.observed_redraw(late);
        assert!(timing.request_if_due(late, true));
        timing.observed_redraw(late);
        assert!(!timing.request_if_due(late, true));
        assert_eq!(timing.next_deadline(), Some(late + rate.interval()));
        timing.observed_redraw(late + rate.interval() / 2);
        assert!(!timing.request_if_due(late + rate.interval(), true));
        assert!(!timing.request_if_due(late + rate.interval(), false));
        assert_eq!(timing.next_deadline(), None);
        assert!(timing.request_if_due(late + rate.interval(), true));
    }

    #[test]
    fn update_cadence_validation_and_custom_interval_timing() {
        use super::{update_interval_from_hz, validate_update_interval};

        assert!(update_interval_from_hz(0).is_err());
        assert!(update_interval_from_hz(1001).is_err());
        assert_eq!(update_interval_from_hz(60), Ok(UPDATE_INTERVAL));
        assert_eq!(update_interval_from_hz(1), Ok(Duration::from_secs(1)));
        assert_eq!(update_interval_from_hz(1000), Ok(Duration::from_millis(1)));
        assert_eq!(
            update_interval_from_hz(120),
            Ok(Duration::from_nanos(1_000_000_000_u64.div_ceil(120)))
        );

        assert!(validate_update_interval(Duration::ZERO).is_err());
        assert!(validate_update_interval(Duration::from_micros(999)).is_err());
        assert!(validate_update_interval(Duration::from_millis(1001)).is_err());
        assert_eq!(
            validate_update_interval(Duration::from_millis(1)),
            Ok(Duration::from_millis(1))
        );
        assert_eq!(
            validate_update_interval(UPDATE_INTERVAL),
            Ok(UPDATE_INTERVAL)
        );
        assert_eq!(
            validate_update_interval(Duration::from_secs(1)),
            Ok(Duration::from_secs(1))
        );

        // Fast 120 Hz cadence steps at ~8.33 ms and still clamps stalls to 100 ms.
        let ready = Instant::now();
        let fast = update_interval_from_hz(120).unwrap();
        let mut timing = UpdateTiming::with_interval(ready, fast);
        assert_eq!(timing.update_if_due(ready + fast / 2), None);
        assert_eq!(timing.update_if_due(ready + fast), Some(fast));
        assert_eq!(
            timing.update_if_due(ready + Duration::from_secs(2)),
            Some(Duration::from_millis(100))
        );

        // Low 5 Hz (200 ms) cadence delivers its full 200 ms interval without truncating to 100 ms.
        let slow = update_interval_from_hz(5).unwrap();
        let mut slow_timing = UpdateTiming::with_interval(ready, slow);
        assert_eq!(slow_timing.update_if_due(ready + slow), Some(slow));
        assert_eq!(
            slow_timing.update_if_due(ready + Duration::from_secs(2)),
            Some(slow)
        );
    }
}
