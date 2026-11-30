use std::time::Duration;

const TICKS_PER_SECOND: u128 = 60;
const NANOS_PER_SECOND: u128 = 1_000_000_000;
const MAX_CATCH_UP: u128 = 4;
const GRAVITY: f64 = -9.81;
const INITIAL: Motion = Motion {
    position: 5.0,
    velocity: 1.25,
};
const SECONDS: u32 = 2;
const RATES: [u32; 4] = [30, 60, 120, 240];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    position: f64,
    velocity: f64,
}

impl Motion {
    fn explicit(&mut self, dt: f64) {
        self.position += self.velocity * dt;
        self.velocity += GRAVITY * dt;
    }

    fn semi_implicit(&mut self, dt: f64) {
        self.velocity += GRAVITY * dt;
        self.position += self.velocity * dt;
    }

    fn analytical(t: f64) -> Self {
        Self {
            position: INITIAL.position + INITIAL.velocity * t + GRAVITY * t * t / 2.0,
            velocity: INITIAL.velocity + GRAVITY * t,
        }
    }
}

fn integrate(rate: u32) -> (Motion, Motion) {
    let dt = 1.0 / f64::from(rate);
    let mut explicit = INITIAL;
    let mut semi_implicit = INITIAL;
    for _ in 0..SECONDS * rate {
        explicit.explicit(dt);
        semi_implicit.semi_implicit(dt);
    }
    (explicit, semi_implicit)
}

#[derive(Default)]
struct Clock {
    // Count elapsed nanoseconds multiplied by TICKS_PER_SECOND. A full
    // tick has NANOS_PER_SECOND such units, even though 1/60 s is fractional.
    remainder: u128,
}

#[derive(Debug, PartialEq, Eq)]
struct Budget {
    steps: u32,
    discarded_ticks: u128,
    remainder: u128,
}

impl Clock {
    fn advance(&mut self, elapsed: Duration) -> Budget {
        // Duration's maximum nanosecond count times 60 fits in u128
        // with room for the fractional remainder.
        let total = self.remainder + elapsed.as_nanos() * TICKS_PER_SECOND;
        let due = total / NANOS_PER_SECOND;
        let steps = due.min(MAX_CATCH_UP);
        self.remainder = total % NANOS_PER_SECOND;
        Budget {
            steps: steps as u32,
            discarded_ticks: due - steps,
            remainder: self.remainder,
        }
    }
}

fn uniform_frames(frames_per_second: u64) -> impl Iterator<Item = Duration> {
    (1..=frames_per_second).map(move |frame| {
        let elapsed = |n| n * NANOS_PER_SECOND as u64 / frames_per_second;
        Duration::from_nanos(elapsed(frame) - elapsed(frame - 1))
    })
}

fn irregular_frames() -> impl Iterator<Item = Duration> {
    [7, 19, 13, 11]
        .into_iter()
        .cycle()
        .take(80)
        .map(Duration::from_millis)
}

fn run_frames(frames: impl Iterator<Item = Duration>) -> (u32, u128, u128, Motion) {
    let mut clock = Clock::default();
    let mut state = INITIAL;
    let mut steps = 0;
    let mut discarded = 0;
    for elapsed in frames {
        let budget = clock.advance(elapsed);
        steps += budget.steps;
        discarded += budget.discarded_ticks;
        for _ in 0..budget.steps {
            state.semi_implicit(1.0 / TICKS_PER_SECOND as f64);
        }
    }
    (steps, discarded, clock.remainder, state)
}

#[cfg(not(test))]
pub(super) fn report() {
    let exact = Motion::analytical(f64::from(SECONDS));
    println!(
        "A | duration {SECONDS} s | analytical position {:+.12} m | velocity {:+.12} m/s",
        exact.position, exact.velocity
    );
    for rate in RATES {
        let (explicit, semi) = integrate(rate);
        println!(
            "A | {rate} Hz | explicit pos_error {:+.12e} m vel_error {:+.12e} m/s | semi_implicit pos_error {:+.12e} m vel_error {:+.12e} m/s",
            explicit.position - exact.position,
            explicit.velocity - exact.velocity,
            semi.position - exact.position,
            semi.velocity - exact.velocity,
        );
    }
    for rate in [30, 60, 120] {
        println!(
            "A | 1 s uniform {rate} application frames | {:?}",
            run_frames(uniform_frames(rate))
        );
    }
    println!(
        "A | 1 s irregular application frames [7,19,13,11] ms repeated 20 times | {:?}",
        run_frames(irregular_frames())
    );
    let mut clock = Clock::default();
    for elapsed in [8, 100, 250, 9] {
        println!(
            "A | long-frame trace delivered {elapsed} ms | {:?}",
            clock.advance(Duration::from_millis(elapsed))
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_acceleration_matches_signed_euler_errors() {
        let t = f64::from(SECONDS);
        let exact = Motion::analytical(t);
        for rate in RATES {
            let (explicit, semi) = integrate(rate);
            let error = GRAVITY * t / (2.0 * f64::from(rate));
            // A numerical test tolerance for these bounded f64 fixtures.
            let tolerance = 1e-11;
            assert!((explicit.position - exact.position + error).abs() < tolerance);
            assert!((semi.position - exact.position - error).abs() < tolerance);
            assert!((explicit.velocity - exact.velocity).abs() < tolerance);
            assert!((semi.velocity - exact.velocity).abs() < tolerance);
        }
    }

    #[test]
    fn equal_elapsed_time_without_overload_produces_equal_ticks_and_state() {
        let expected = run_frames(uniform_frames(60));
        assert_eq!(expected.0, 60);
        assert_eq!(expected.1, 0);
        assert_eq!(expected.2, 0);
        for rate in [30, 120] {
            assert_eq!(run_frames(uniform_frames(rate)), expected);
        }
        assert_eq!(run_frames(irregular_frames()), expected);
    }

    #[test]
    fn one_nanosecond_spanning_the_boundary_consumes_exactly_one_tick() {
        let mut clock = Clock::default();
        let before = clock.advance(Duration::from_nanos(16_666_666));
        assert_eq!(
            (before.steps, before.discarded_ticks, before.remainder),
            (0, 0, 999_999_960)
        );
        let after = clock.advance(Duration::from_nanos(1));
        assert_eq!(
            (after.steps, after.discarded_ticks, after.remainder),
            (1, 0, 20)
        );
        assert_eq!(clock.advance(Duration::ZERO).steps, 0);
    }

    #[test]
    fn catch_up_discards_whole_ticks_and_preserves_only_the_fraction() {
        let mut clock = Clock::default();
        assert_eq!(
            clock.advance(Duration::from_millis(8)),
            Budget {
                steps: 0,
                discarded_ticks: 0,
                remainder: 480_000_000
            }
        );
        assert_eq!(
            clock.advance(Duration::from_millis(100)),
            Budget {
                steps: 4,
                discarded_ticks: 2,
                remainder: 480_000_000
            }
        );
        assert_eq!(
            clock.advance(Duration::from_millis(250)),
            Budget {
                steps: 4,
                discarded_ticks: 11,
                remainder: 480_000_000
            }
        );
        assert_eq!(
            clock.advance(Duration::from_millis(9)),
            Budget {
                steps: 1,
                discarded_ticks: 0,
                remainder: 20_000_000
            }
        );
        let longest = clock.advance(Duration::MAX);
        assert_eq!(longest.steps, 4);
        assert!(longest.remainder < NANOS_PER_SECOND);
    }
}
