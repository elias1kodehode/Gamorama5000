use std::time::Duration;

#[test]
fn cli_controls_reject_invalid_sizes_and_ticks() {
    use crate::runner::{Config, Mode};
    let parse = |args: &str| {
        Config::parse(
            &args
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(parse("").unwrap().mode, Mode::Verify(None));
    assert_eq!(
        parse("verify mixed 100 8 1 fixed 0").unwrap().mode,
        Mode::Verify(Some(0))
    );
    assert_eq!(
        parse("observe mixed 100 8 1 expanding 12").unwrap().mode,
        Mode::Observe(12)
    );
    for bad in [
        "verify other 100 8 1",
        "inspect dense 257 8 1",
        "verify mixed 100001 8 1",
        "verify mixed 100 0 1",
        "verify mixed 100 121 1",
        "verify mixed 100 8 -1",
        "verify mixed 100 8 1 expanding 9",
        "inspect mixed 100 8 1 fixed 0",
        "observe mixed 100 8 1 fixed 0",
        "observe mixed 100 8 1 fixed 13",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn preflight_counts_all_reference_passes_without_overflow() {
    use crate::runner::{Mode, reference_work};
    assert_eq!(
        reference_work(Mode::Verify(None), true, [4, 5].into_iter()),
        Ok(32)
    );
    assert_eq!(
        reference_work(Mode::Verify(Some(1)), true, [100_000, 4].into_iter()),
        Ok(12)
    );
    assert_eq!(
        reference_work(Mode::Observe(3), true, [4, 5].into_iter()),
        Ok(50)
    );
    assert_eq!(
        reference_work(Mode::Inspect, true, [100_000].into_iter()),
        Ok(0)
    );
    assert_eq!(
        reference_work(Mode::Verify(None), true, [100_000].into_iter()),
        Err(Error::Limit("reference examinations for complete run"))
    );
    assert!(reference_work(Mode::Verify(None), true, [usize::MAX].into_iter()).is_err());
}

#[test]
fn latency_aggregation_uses_nearest_rank_with_minimum_sample_counts() {
    use crate::timing::aggregate;
    assert_eq!(aggregate(&mut []), None);
    let even = aggregate(&mut [9, 0, 1, 7]).unwrap();
    assert_eq!(
        (even.n, even.min, even.max, even.mean, even.median),
        (4, 0, 9, 4.25, 4.0)
    );
    assert_eq!((even.p95, even.p99), (None, None));
    let one = aggregate(&mut [5]).unwrap();
    assert_eq!((one.mean, one.median), (5.0, 5.0));
    let lower = aggregate(&mut (1..=20).rev().collect::<Vec<_>>()).unwrap();
    assert_eq!((lower.p95, lower.p99), (Some(19), None));
    let long = aggregate(&mut (1..=100).rev().collect::<Vec<_>>()).unwrap();
    assert_eq!(
        (long.median, long.p95, long.p99),
        (50.5, Some(95), Some(99))
    );
}

#[test]
fn complete_tick_includes_enumeration_after_all_change_groups() {
    use crate::timing::measure_tick;
    let trace = Trace::generate(recipe(Family::ChurnPulse, 100), &deadline()).unwrap();
    let mut candidate = Reference::build(&trace.initial).unwrap();
    let output = &mut Output::default();
    for (i, tick) in trace.ticks.iter().enumerate() {
        let (times, counts) = measure_tick(&mut candidate, tick, output, &deadline()).unwrap();
        assert_eq!(counts.considered, unordered_pairs(tick.live as u64));
        assert!(times[5] >= times[4]);
        assert_eq!(counts.accepted, output.as_slice().len());
        if i >= 7 {
            assert_eq!(times[..4], [0; 4]);
        }
    }
}

use crate::contract::{
    BodyId,
    BodyKind::{self, Dynamic, Kinematic, Static},
    Candidate, Change, Counts, Deadline, Error, MAX_DENSE, MAX_OPERATIONS, MAX_PAIRS, Output, Pair,
    Policy, Proxy, eligible, unordered_pairs,
};
use crate::math::Vec2;
use crate::reference::{self, Reference};
use crate::shapes::{Circle, Shape};
use crate::state::State;
use crate::trace::{Density, Family, Recipe, Trace, take_op};
use crate::verify::compare;

fn deadline() -> Deadline {
    Deadline::new(Duration::from_secs(10))
}

fn policy(kind: BodyKind, sensor: bool) -> Policy {
    Policy {
        kind,
        sensor,
        category: 1,
        mask: 1,
    }
}

fn shape(x: f64, r: f64) -> Shape {
    Shape::Circle(Circle::new(Vec2::new(x, 0.0), r).unwrap())
}

fn spawn(state: &mut State, body: u32, x: f64) -> Proxy {
    state
        .spawn(BodyId(body), policy(Dynamic, false), shape(x, 0.5))
        .unwrap()
}

#[test]
fn eligibility_matches_truth_table_in_both_orders() {
    let kinds = [Static, Kinematic, Dynamic];
    let solids = [
        [false, false, true],
        [false, false, true],
        [true, true, true],
    ];
    let sensors = [[false, true, true], [true, true, true], [true, true, true]];
    let mut state = State::default();
    let a = spawn(&mut state, 0, 0.0);
    let b = spawn(&mut state, 1, 0.0);
    for (i, k1) in kinds.into_iter().enumerate() {
        for (j, k2) in kinds.into_iter().enumerate() {
            for (s1, s2) in [(false, false), (true, false), (false, true), (true, true)] {
                let a = Proxy {
                    policy: policy(k1, s1),
                    ..a
                };
                let b = Proxy {
                    policy: policy(k2, s2),
                    ..b
                };
                let expected = if s1 || s2 {
                    sensors[i][j]
                } else {
                    solids[i][j]
                };
                assert_eq!(eligible(a, b), expected);
                assert_eq!(eligible(b, a), expected);
                assert!(!eligible(a, a));
                assert!(!eligible(a, Proxy { body: a.body, ..b }));
            }
        }
    }

    let special = Proxy {
        policy: Policy {
            category: 2,
            mask: 1,
            ..b.policy
        },
        ..b
    };
    assert!(!eligible(a, special));
    let a = Proxy {
        policy: Policy {
            mask: 2,
            ..a.policy
        },
        ..a
    };
    assert!(eligible(a, special));
    let special = Proxy {
        policy: Policy {
            mask: 0,
            ..special.policy
        },
        ..special
    };
    assert!(!eligible(a, special));
}

#[test]
fn signed_coordinates_exact_bound_touch_and_containment_have_known_counts() {
    let mut state = State::default();
    let a = spawn(&mut state, 0, -2.0_f64.next_up());
    let b = spawn(&mut state, 1, -1.0);
    let c = state
        .spawn(BodyId(2), policy(Dynamic, false), shape(-1.2, 0.15))
        .unwrap();
    let mut off = policy(Dynamic, false);
    off.mask = 0;
    let d = state.spawn(BodyId(3), off, shape(2.0, 0.5)).unwrap();
    assert_eq!(a.bounds.max().x, b.bounds.min().x);
    assert!(a.bounds.overlaps(b.bounds));
    assert!(b.bounds.contains(c.bounds.min()) && b.bounds.contains(c.bounds.max()));
    assert!(!a.bounds.overlaps(c.bounds) && !d.bounds.overlaps(b.bounds));

    let mut output = Output::default();
    let counts = reference::enumerate(&[a, b, c, d], &mut output, &deadline()).unwrap();
    assert_eq!(output.as_slice(), [Pair(a.id, b.id), Pair(b.id, c.id)]);
    assert_eq!(
        counts,
        Counts {
            raw: 2,
            accepted: 2,
            considered: Some(6),
            ineligible: Some(3),
            disjoint: Some(1)
        }
    );
}

#[test]
fn empty_and_single_scene_emit_no_pairs() {
    let mut state = State::default();
    let proxy = spawn(&mut state, 0, 0.0);
    for scene in [&[][..], &[proxy][..]] {
        let mut output = Output::default();
        let counts = reference::enumerate(scene, &mut output, &deadline()).unwrap();
        assert_eq!(counts.considered, Some(0));
        assert!(output.as_slice().is_empty());
    }
}

#[test]
fn reused_slot_gets_new_identity_and_old_operations_fail() {
    let mut state = State::default();
    let a = spawn(&mut state, 0, 0.0);
    let b = spawn(&mut state, 1, 0.0);
    let mut reference = Reference::build(&[a, b]).unwrap();
    let remove = Change::Remove(a.id);
    state.apply(remove).unwrap();
    reference.apply(remove).unwrap();
    assert!(state.get(a.id).is_none());
    assert_eq!(
        state.apply(Change::Insert(a)),
        Err(Error::UnexpectedInsert(a.id))
    );
    let next = spawn(&mut state, 0, 0.1);
    reference.apply(Change::Insert(next)).unwrap();
    assert_eq!(next.id.slot, a.id.slot);
    assert_eq!(next.id.generation, a.id.generation + 1);
    assert_ne!(Pair::canonical(a.id, b.id), Pair::canonical(next.id, b.id));
    for change in [
        Change::Remove(a.id),
        Change::Bounds(a.id, a.bounds),
        Change::Policy(a.id, a.policy),
    ] {
        assert_eq!(state.apply(change), Err(Error::Missing(a.id)));
        assert_eq!(reference.apply(change), Err(Error::Missing(a.id)));
    }
    let change = Change::Bounds(next.id, shape(5.0, 0.5).aabb());
    state.apply(change).unwrap();
    reference.apply(change).unwrap();
    let mut output = Output::default();
    let counts = reference.enumerate(&mut output, &deadline()).unwrap();
    assert_eq!(counts.disjoint, Some(1));
    assert!(output.as_slice().is_empty());
}

#[test]
fn faulty_final_pairs_are_rejected_for_each_reason() {
    let mut state = State::default();
    let a = spawn(&mut state, 0, 0.0);
    let b = spawn(&mut state, 1, 0.0);
    let c = spawn(&mut state, 0, 0.0);
    let d = spawn(&mut state, 2, 20.0);
    let old = spawn(&mut state, 3, 0.0);
    state.apply(Change::Remove(old.id)).unwrap();
    let new = spawn(&mut state, 3, 20.0);
    assert_eq!(new.id.slot, old.id.slot);
    let expected = [Pair(a.id, b.id), Pair(b.id, c.id), Pair(d.id, new.id)];
    let inspect = |actual: &[Pair]| {
        compare(
            &state,
            &expected,
            actual,
            Counts {
                raw: actual.len() as u64,
                accepted: actual.len(),
                ..Counts::default()
            },
        )
    };

    assert!(inspect(&[expected[2], expected[0], expected[1]]).clean());
    assert_eq!(inspect(&expected[..2]).missing.example, Some(expected[2]));
    let reversed = Pair(b.id, a.id);
    let bad = inspect(&[expected[0], expected[1], expected[2], reversed]);
    assert_eq!(bad.duplicate.count, 1);
    assert_eq!(bad.noncanonical.example, Some(reversed));
    let mut extra = expected.to_vec();
    let same_body = Pair(a.id, c.id);
    let far = Pair(a.id, d.id);
    let stale = Pair(a.id, old.id);
    let self_pair = Pair(a.id, a.id);
    extra.extend([same_body, far, stale, self_pair]);
    let bad = inspect(&extra);
    assert_eq!(bad.unexpected.count, 4);
    assert_eq!(bad.invalid.example, Some(stale));
    assert_eq!(bad.ineligible.count, 2);
    assert_eq!(bad.disjoint.example, Some(far));
    assert_eq!(bad.noncanonical.example, Some(self_pair));
    assert!(compare(&state, &expected, &expected, Counts::default()).count_mismatch);
}

fn recipe(family: Family, count: usize) -> Recipe {
    Recipe {
        family,
        count,
        ticks: 8,
        seed: 12345,
        density: Density::Expanding,
    }
}

#[test]
fn every_workload_replays_identically_and_passes_the_reference() {
    for family in Family::ALL[..13].iter().copied() {
        let config = recipe(family, 100);
        let trace = Trace::generate(config, &deadline()).unwrap();
        assert_eq!(trace, Trace::generate(config, &deadline()).unwrap());
        let mut state = State::from_initial(&trace.initial).unwrap();
        let mut reference = Reference::build(&trace.initial).unwrap();
        let (mut expected, mut actual) = (Output::default(), Output::default());
        assert_eq!(state.digest(), trace.initial_digest);
        for (i, tick) in trace.ticks.iter().enumerate() {
            assert_eq!(tick.ops.len(), tick.groups.iter().sum::<usize>());
            for &change in &tick.ops {
                state.apply(change).unwrap();
                reference.apply(change).unwrap();
            }
            assert_eq!(state.digest(), tick.digest);
            assert_eq!(state.len(), tick.live);
            let live = state.iter().collect::<Vec<_>>();
            expected.clear();
            actual.clear();
            let counts = reference::enumerate(&live, &mut expected, &deadline()).unwrap();
            let observed = reference.enumerate(&mut actual, &deadline()).unwrap();
            assert_eq!(observed, counts);
            assert!(compare(&state, expected.as_slice(), actual.as_slice(), observed).clean());
            if i == 7 {
                assert!(tick.ops.is_empty());
            }
            match family {
                Family::Horizontal | Family::Vertical => assert_eq!(counts.accepted, 0),
                Family::Boundaries => assert_eq!(counts.accepted, 50),
                Family::Dense => assert_eq!(counts.accepted, 4950),
                Family::ChurnPulse if (1..4).contains(&i) => assert_eq!(tick.live, 75),
                _ => assert_eq!(tick.live, 100),
            }
        }
    }
}

#[test]
fn lifecycle_and_motion_recipes_produce_real_changes() {
    let trace = Trace::generate(recipe(Family::ChurnStable, 100), &deadline()).unwrap();
    assert_eq!(trace.ticks[0].groups, [3, 3, 100, 0]);
    assert_ne!(trace.initial_digest, trace.ticks[0].digest);
    assert!(trace.ticks[2].groups[3] > 0);
    let trace = Trace::generate(recipe(Family::Teleports, 100), &deadline()).unwrap();
    let mut state = State::from_initial(&trace.initial).unwrap();
    for &change in &trace.ticks[0].ops {
        state.apply(change).unwrap();
    }
    assert!(trace.ticks[1].ops.iter().any(|&change| match change {
        Change::Bounds(id, bounds) =>
            (state.get(id).unwrap().bounds.min() - bounds.min()).length() > 1.0,
        _ => false,
    }));
    let trace = Trace::generate(recipe(Family::Coherent, 100), &deadline()).unwrap();
    assert_eq!(trace.ticks[0].groups[2], 100);
    assert_eq!(trace.ticks[1].groups[2], 25);
    assert_eq!(trace.ticks[6].digest, trace.ticks[7].digest);
}

#[test]
fn output_limits_and_count_overflow_are_explicit() {
    let mut state = State::default();
    let pair = Pair(spawn(&mut state, 0, 0.0).id, spawn(&mut state, 1, 0.0).id);
    let mut output = Output::default();
    for _ in 0..MAX_PAIRS {
        output.push(pair).unwrap();
    }
    assert_eq!(output.push(pair), Err(Error::Limit("final output pairs")));
    let bytes = output.reserved_bytes();
    output.clear();
    output.push(pair).unwrap();
    assert_eq!(bytes, output.reserved_bytes());

    let mut count = MAX_OPERATIONS - 1;
    take_op(&mut count).unwrap();
    assert_eq!(take_op(&mut count), Err(Error::Limit("trace operations")));
    assert_eq!(count, MAX_OPERATIONS);
    assert_eq!(unordered_pairs(0), Some(0));
    assert_eq!(unordered_pairs(100_000), Some(4_999_950_000));
    assert_eq!(unordered_pairs(u64::MAX), None);
    assert_eq!(
        recipe(Family::Dense, MAX_DENSE + 1).validate(),
        Err(Error::Limit("recipe population"))
    );
    assert_eq!(Deadline::new(Duration::ZERO).check(), Err(Error::Deadline));
}
