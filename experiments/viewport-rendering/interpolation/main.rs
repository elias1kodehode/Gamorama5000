//! Deterministic presentation experiment against the production integer scheduler.
use std::f64::consts::{PI, TAU};
use std::time::Duration;

// Include the exact source so the experiment exercises the production accumulator.
mod schedule {
    include!("../../../crates/engine/src/physics/runtime/schedule.rs");
}
use schedule::{FixedStepScheduler, ScheduleReport};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    x: f64,
    y: f64,
    angle: f64,
}

#[derive(Clone, Copy, Debug)]
struct History {
    previous: Pose,
    current: Pose,
}

impl History {
    fn at(pose: Pose) -> Self {
        Self {
            previous: pose,
            current: pose,
        }
    }

    fn commit(&mut self, pose: Pose) {
        self.previous = self.current;
        self.current = pose;
    }

    fn between(&self, fraction: f64) -> Pose {
        let a = self.previous;
        let b = self.current;
        let arc = (b.angle - a.angle + PI).rem_euclid(TAU) - PI;
        Pose {
            x: a.x + fraction * (b.x - a.x),
            y: a.y + fraction * (b.y - a.y),
            angle: a.angle + fraction * arc,
        }
    }

    fn sample(&self, report: ScheduleReport, paused: bool) -> [Pose; 3] {
        if paused {
            return [self.current; 3];
        }
        let fraction = f64::from(report.remainder) / 1_000_000_000.0;
        [
            self.current,
            self.between(fraction),
            self.between(1.0 + fraction),
        ]
    }
}

// This constant-velocity fixture is deliberately independent of the physics solver.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Authoritative {
    ticks: u32,
    pose: Pose,
}

impl Authoritative {
    fn step(&mut self) {
        self.ticks += 1;
        self.pose.x += 2.0;
        self.pose.y -= 0.5;
        self.pose.angle = (self.pose.angle + 0.05).rem_euclid(TAU);
    }
}

fn deadlines(rate: u64) -> Vec<u64> {
    (1..=2 * rate).map(|n| n * 1_000_000_000 / rate).collect()
}

fn irregular() -> Vec<u64> {
    let mut at = 0;
    let mut times = Vec::new();
    for gap in [3, 21, 6, 39, 9, 2, 13, 7].into_iter().cycle() {
        at = (at + gap * 1_000_000).min(2_000_000_000);
        times.push(at);
        if at == 2_000_000_000 {
            break;
        }
    }
    times
}

fn trial(label: &str, times: &[u64], emit: bool) -> Authoritative {
    let mut scheduler = FixedStepScheduler::new(60, 4).unwrap();
    let mut world = Authoritative::default();
    let mut history = History::at(world.pose);
    let mut last = 0;
    for &at in times {
        let (report, failure) = scheduler
            .execute(Duration::from_nanos(at - last), false, || {
                world.step();
                history.commit(world.pose);
                Ok::<_, ()>(())
            })
            .unwrap();
        assert_eq!(failure, None);
        assert_eq!(report.discarded, 0);
        let saved = world;
        let [latest, interpolated, predicted] = history.sample(report, scheduler.is_paused());
        assert_eq!(world, saved);
        let analytic = 120.0 * at as f64 / 1_000_000_000.0;
        if world.ticks > 0 {
            assert!((interpolated.x - (analytic - 2.0)).abs() < 1e-10);
            assert!((predicted.x - analytic).abs() < 1e-10);
        }
        if emit {
            println!(
                "{label},{at},{},{},{},{:.9},{:.9},{:.9},{analytic:.9}",
                report.completed,
                world.ticks,
                report.remainder,
                latest.x,
                interpolated.x,
                predicted.x
            );
        }
        last = at;
    }
    world
}

fn main() {
    println!(
        "cadence,elapsed_ns,completed_in_frame,committed_ticks,remainder_billionths,latest_x,interpolated_x,predicted_x,analytic_x"
    );
    for rate in [30, 60, 90, 120, 144] {
        trial(&rate.to_string(), &deadlines(rate), true);
    }
    trial("irregular", &irregular(), true);
    // Exercise pause and scene-replacement APIs in the production scheduler.
    let mut scheduler = FixedStepScheduler::default();
    scheduler.set_paused(true);
    scheduler.reset();
    assert!(!scheduler.is_paused());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f64, degrees: f64) -> Pose {
        Pose {
            x,
            y: 0.0,
            angle: degrees.to_radians(),
        }
    }

    fn step(
        scheduler: &mut FixedStepScheduler,
        world: &mut Authoritative,
        history: &mut History,
        ms: u64,
        manual: bool,
    ) -> ScheduleReport {
        let (report, failure) = scheduler
            .execute(Duration::from_millis(ms), manual, || {
                world.step();
                history.commit(world.pose);
                Ok::<_, ()>(())
            })
            .unwrap();
        assert_eq!(failure, None);
        report
    }

    #[test]
    fn all_cadences_match_independent_authority_and_analytic_position() {
        let mut reference = Authoritative::default();
        for _ in 0..120 {
            reference.step();
        }
        for rate in [30, 60, 90, 120, 144] {
            assert_eq!(trial("test", &deadlines(rate), false), reference);
        }
        assert_eq!(trial("irregular", &irregular(), false), reference);
    }

    #[test]
    fn zero_tick_preserves_pair_and_multiple_ticks_keep_only_last_two() {
        let mut scheduler = FixedStepScheduler::default();
        let mut world = Authoritative::default();
        let mut history = History::at(world.pose);
        let report = step(&mut scheduler, &mut world, &mut history, 50, false);
        assert_eq!(report.completed, 3);
        assert_eq!((history.previous.x, history.current.x), (4.0, 6.0));
        let report = step(&mut scheduler, &mut world, &mut history, 10, false);
        assert_eq!(report.completed, 0);
        assert_eq!(report.remainder, 600_000_000);
        assert_eq!(history.sample(report, false)[1].x, 5.2);
    }

    #[test]
    fn shortest_arc_crosses_seam_and_has_deterministic_half_turn_tie() {
        let mut history = History::at(pose(0.0, 359.0));
        history.commit(pose(0.0, 1.0));
        assert!((history.between(0.5).angle - TAU).abs() < 1e-12);
        history = History::at(pose(0.0, 1.0));
        history.commit(pose(0.0, 359.0));
        assert!(history.between(0.5).angle.abs() < 1e-12);
        history = History::at(pose(0.0, 0.0));
        history.commit(pose(0.0, 180.0));
        assert_eq!(history.between(0.5).angle, -PI / 2.0);
    }

    #[test]
    fn teleport_birth_and_slot_reuse_seed_both_samples() {
        let mut slot = Some(History::at(pose(4.0, 0.0)));
        slot.as_mut().unwrap().commit(pose(5.0, 0.0));
        let teleport = pose(-900.0, 88.0);
        slot = Some(History::at(teleport));
        assert_eq!(slot.unwrap().between(0.75), teleport);
        slot.take(); // Despawn invalidates both samples.
        assert!(slot.is_none());
        let spawn = pose(1.5, 10.0);
        slot = Some(History::at(spawn));
        assert_eq!(slot.unwrap().between(0.125), spawn);
    }

    #[test]
    fn pause_manual_step_resume_and_scene_replacement_do_not_rewind() {
        let mut scheduler = FixedStepScheduler::default();
        let mut world = Authoritative::default();
        let mut history = History::at(world.pose);
        step(&mut scheduler, &mut world, &mut history, 25, false);
        scheduler.set_paused(true);
        history = History::at(world.pose);
        let idle = step(&mut scheduler, &mut world, &mut history, 500, false);
        assert_eq!(idle.ignored_while_paused, Duration::from_millis(500));
        assert_eq!(idle.remainder, 500_000_000);
        let manual = step(&mut scheduler, &mut world, &mut history, 0, true);
        assert_eq!(history.sample(manual, true), [world.pose; 3]);
        history = History::at(world.pose);
        scheduler.set_paused(false);
        let resume = step(&mut scheduler, &mut world, &mut history, 2, false);
        assert_eq!(history.sample(resume, false), [world.pose; 3]);
        scheduler.reset();
        world = Authoritative::default();
        history = History::at(world.pose);
        let scene = step(&mut scheduler, &mut world, &mut history, 0, false);
        assert_eq!(scene.remainder, 0);
        assert_eq!(history.sample(scene, false), [world.pose; 3]);
    }

    #[test]
    fn failed_tick_keeps_last_success_and_dropped_time_is_observable() {
        let mut scheduler = FixedStepScheduler::new(60, 4).unwrap();
        let mut world = Authoritative::default();
        let mut history = History::at(world.pose);
        let (report, failure) = scheduler
            .execute(Duration::from_millis(205), false, || {
                if world.ticks == 2 {
                    return Err("injected precommit failure");
                }
                world.step();
                history.commit(world.pose);
                Ok(())
            })
            .unwrap();
        assert_eq!(failure, Some("injected precommit failure"));
        assert_eq!(
            (
                report.completed,
                report.failed,
                report.unexecuted,
                report.discarded
            ),
            (2, 1, 1, 8)
        );
        assert_eq!(report.remainder, 300_000_000);
        // Re-anchor after a discontinuity. No presentation of an uncommitted candidate.
        assert_eq!(history.current, world.pose);
        history = History::at(world.pose);
        assert_eq!(history.sample(report, false), [world.pose; 3]);
    }

    #[test]
    fn extrapolation_can_overshoot_an_unobserved_reversal() {
        let mut history = History::at(pose(2.0, 0.0));
        history.commit(pose(4.0, 0.0));
        let interpolated = history.between(0.5);
        let predicted = history.between(1.5);
        let actual_after_reversal = 3.0;
        assert_eq!(interpolated.x, 3.0);
        assert_eq!(predicted.x, 5.0);
        assert_eq!(predicted.x - actual_after_reversal, 2.0);
    }
}
