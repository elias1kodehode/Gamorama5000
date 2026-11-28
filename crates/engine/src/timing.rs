use std::time::{Duration, Instant};

const UPDATE_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 60);
const MAX_DELTA: Duration = Duration::from_millis(100);

pub(crate) struct UpdateTiming {
    last_update: Instant,
    next_deadline: Instant,
}

impl UpdateTiming {
    pub(crate) fn new(ready_at: Instant) -> Self {
        Self {
            last_update: ready_at,
            next_deadline: ready_at + UPDATE_INTERVAL,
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
        self.next_deadline += UPDATE_INTERVAL;
        self.skip_missed_deadline(now);
        Some(elapsed.min(MAX_DELTA))
    }

    // Rebase once the following deadline has already passed, including when
    // application code takes longer than the time left before that deadline.
    pub(crate) fn skip_missed_deadline(&mut self, now: Instant) {
        if self.next_deadline <= now {
            self.next_deadline = now + UPDATE_INTERVAL;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{UPDATE_INTERVAL, UpdateTiming};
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
}
