use std::time::Duration;

use crate::contract::{
    BodyId, BodyKind, Candidate, Change, Counts, Deadline, Error, Memory, Output, Pair, Policy,
    Proxy,
};
use crate::grid::{Grid, GridSettings};
use crate::math::Vec2;
use crate::reference::{self, Reference};
use crate::runner::{Config, Mode, neighborhood_work, reference_work, verify_run};
use crate::shapes::{Box2, Circle, Shape};
use crate::state::State;
use crate::sweep::{AxisPolicy, Sweep, SweepSettings};
use crate::trace::{Density, Family, Recipe, Tick, Trace};
use crate::verify::{self, compare};

fn timer() -> Deadline {
    Deadline::new(Duration::from_secs(10))
}

fn disk(x: f64, y: f64, r: f64) -> Shape {
    Shape::Circle(Circle::new(Vec2::new(x, y), r).unwrap())
}

fn rect(x: f64, y: f64, hx: f64, hy: f64, angle: f64) -> Shape {
    Shape::Box(Box2::new(Vec2::new(x, y), Vec2::new(hx, hy), angle).unwrap())
}

fn policy() -> Policy {
    Policy {
        kind: BodyKind::Dynamic,
        category: 1,
        mask: 1,
        sensor: false,
    }
}

fn spawn(state: &mut State, body: usize, shape: Shape) -> Proxy {
    state.spawn(BodyId(body as u32), policy(), shape).unwrap()
}

fn run_boundary<C: Candidate>(
    c: &mut C,
    state: &State,
    output: &mut Output,
    deadline: &Deadline,
) -> Counts {
    output.clear();
    let counts = c.enumerate(output, deadline).unwrap();
    assert_eq!(c.validate(state), Ok(()));
    let mut expected = Output::default();
    let live: Vec<_> = state.iter().collect();
    reference::enumerate(&live, &mut expected, deadline).unwrap();
    let faults = compare(state, expected.as_slice(), output.as_slice(), counts);
    assert!(faults.clean(), "{faults:?}");
    counts
}

fn exercise<C: Candidate>(recipe: Recipe, settings: C::Settings) -> u64 {
    let deadline = timer();
    let trace = Trace::generate(recipe, &deadline).unwrap();
    let mut state = State::from_initial(&trace.initial).unwrap();
    let mut c = C::configured(&trace.initial, settings).unwrap();
    let mut output = Output::default();
    run_boundary(&mut c, &state, &mut output, &deadline);
    for (index, tick) in trace.ticks.iter().enumerate() {
        for &change in &tick.ops {
            state.apply(change).unwrap();
            c.apply(change)
                .unwrap_or_else(|err| panic!("{recipe:?} tick {}: {err:?}", index + 1));
        }
        assert_eq!(state.digest(), tick.digest);
        run_boundary(&mut c, &state, &mut output, &deadline);
    }
    trace.operations as u64
}

#[test]
fn original_and_supplemental_traces_match_exactly_with_index_checks() {
    for family in Family::ALL {
        for (seed, density) in [(12345, Density::Expanding), (77123, Density::Fixed)] {
            let recipe = Recipe {
                family,
                count: 100,
                ticks: 16,
                seed,
                density,
            };
            for settings in [
                GridSettings::default(),
                GridSettings {
                    cell: 0.65,
                    large: 8,
                },
            ] {
                exercise::<Grid>(recipe, settings);
            }
            for axis in [AxisPolicy::X, AxisPolicy::Y, AxisPolicy::Adaptive] {
                exercise::<Sweep>(recipe, SweepSettings { axis, repair: 4 });
            }
        }
    }
}

#[test]
fn sustained_static_preserving_motion_and_lifecycle_reuse() {
    let mut real = Recipe {
        family: Family::Realistic,
        count: 192,
        ticks: 96,
        seed: 12345,
        density: Density::Expanding,
    };
    let trace = Trace::generate(real, &timer()).unwrap();
    assert!(trace.operations > 2000);
    for (i, tick) in trace.ticks.iter().enumerate() {
        for &op in &tick.ops {
            if let Change::Bounds(id, _) = op {
                assert_ne!(
                    trace.initial[id.slot as usize].policy.kind,
                    BodyKind::Static
                );
            }
        }
        if (i + 1) % 8 == 0 {
            assert!(tick.ops.is_empty());
        }
    }
    for family in [Family::Realistic, Family::LongChurn, Family::Coherent] {
        real.family = family;
        assert!(exercise::<Grid>(real, GridSettings::default()) > 2000);
        assert!(exercise::<Sweep>(real, SweepSettings::default()) > 2000);
    }
}

fn lifecycle<C: Candidate>() {
    let deadline = timer();
    let mut state = State::default();
    let mut candidate = C::build(&[]).unwrap();
    let mut output = Output::default();
    run_boundary(&mut candidate, &state, &mut output, &deadline);
    let p = spawn(&mut state, 0, disk(0.0, 0.0, 1.0));
    let mut candidate = C::build(&[p]).unwrap();
    assert_eq!(
        candidate.apply(Change::Insert(p)),
        Err(Error::UnexpectedInsert(p.id))
    );
    run_boundary(&mut candidate, &state, &mut output, &deadline);
    let change = Change::Remove(p.id);
    state.apply(change).unwrap();
    candidate.apply(change).unwrap();
    run_boundary(&mut candidate, &state, &mut output, &deadline);
    let q = spawn(&mut state, 0, rect(0.0, 0.0, 3.0, 3.0, 0.23));
    let b = spawn(&mut state, 1, disk(0.0, 0.0, 1.0));
    for proxy in [q, b] {
        candidate.apply(Change::Insert(proxy)).unwrap();
    }
    assert_eq!(p.id.slot, q.id.slot);
    assert_ne!(p.id, q.id);
    assert_eq!(
        run_boundary(&mut candidate, &state, &mut output, &deadline).accepted,
        1
    );
    let off = Policy {
        mask: 0,
        ..policy()
    };
    for change in [
        Change::Bounds(p.id, p.bounds),
        Change::Policy(p.id, off),
        Change::Remove(p.id),
    ] {
        assert_eq!(candidate.apply(change), Err(Error::Missing(p.id)));
        assert_eq!(
            run_boundary(&mut candidate, &state, &mut output, &deadline).accepted,
            1
        );
    }
    let missing = crate::contract::ColliderId {
        slot: 10_000,
        generation: 1,
    };
    for change in [
        Change::Remove(missing),
        Change::Bounds(missing, p.bounds),
        Change::Policy(missing, off),
    ] {
        assert_eq!(candidate.apply(change), Err(Error::Missing(missing)));
    }
    let change = Change::Policy(q.id, off);
    state.apply(change).unwrap();
    candidate.apply(change).unwrap();
    assert_eq!(
        run_boundary(&mut candidate, &state, &mut output, &deadline).accepted,
        0
    );
}

#[test]
fn lifecycle_rejects_old_generations_and_preserves_live_state() {
    lifecycle::<Grid>();
    lifecycle::<Sweep>();
}

fn metric<C: Candidate>(c: &C, name: &str) -> u64 {
    c.diagnostics()
        .iter()
        .find(|(key, _)| *key == name)
        .unwrap()
        .1
}

#[test]
fn grid_owns_one_shared_cell_and_fallback_covers_both_kinds_of_pairs() {
    let mut state = State::default();
    let a = spawn(&mut state, 0, disk(-2.0, 0.0, 1.75));
    spawn(&mut state, 1, disk(-1.5, 0.0, 1.75));
    let huge = spawn(&mut state, 2, disk(0.0, 0.0, 100.0));
    spawn(&mut state, 3, rect(0.0, 0.0, 50.0, 0.25, 0.0));
    spawn(&mut state, 0, disk(-2.0, 0.0, 1.75)); // same-body ineligible
    let initial: Vec<_> = state.iter().collect();
    let dl = timer();
    let mut grid = Grid::configured(
        &initial,
        GridSettings {
            cell: 1.0,
            large: 25,
        },
    )
    .unwrap();
    let mut output = Output::default();
    let counts = run_boundary(&mut grid, &state, &mut output, &dl);
    assert_eq!(counts.accepted, 9);
    assert_eq!(metric(&grid, "grid_oversized"), 2);
    assert_eq!(metric(&grid, "grid_oversized_examinations"), 7);
    let duplicates = metric(&grid, "grid_duplicate_encounters");
    assert!(duplicates > 0);
    assert_eq!(
        counts.raw,
        duplicates + counts.ineligible.unwrap() + counts.disjoint.unwrap() + counts.accepted as u64
    );
    run_boundary(&mut grid, &state, &mut output, &dl);
    assert_eq!(metric(&grid, "grid_rebuilds_pass"), 1);
    for change in [
        Change::Bounds(huge.id, disk(-2.0, 0.0, 0.5).aabb()),
        Change::Bounds(a.id, disk(-2.0, 0.0, 100.0).aabb()),
        Change::Policy(
            a.id,
            Policy {
                mask: 0,
                ..policy()
            },
        ),
        Change::Remove(a.id),
        Change::Remove(huge.id),
    ] {
        state.apply(change).unwrap();
        grid.apply(change).unwrap();
        run_boundary(&mut grid, &state, &mut output, &dl);
    }
    let p = spawn(&mut state, 5, disk(-999_999.0, 999_999.0, 1e-4));
    grid.apply(Change::Insert(p)).unwrap();
    run_boundary(&mut grid, &state, &mut output, &dl);
}

#[test]
fn inclusive_cell_and_sweep_endpoints_with_represented_gap() {
    let mut state = State::default();
    let a = spawn(&mut state, 0, disk(-2.0_f64.next_up(), 0.0, 0.5));
    let b = spawn(&mut state, 1, disk(-1.0, 0.0, 0.5));
    assert_eq!(a.bounds.max().x, b.bounds.min().x);
    let dl = timer();
    let mut grid = Grid::configured(
        &[a, b],
        GridSettings {
            cell: a.bounds.max().x.abs(),
            large: 64,
        },
    )
    .unwrap();
    let mut sweep = Sweep::configured(
        &[a, b],
        SweepSettings {
            axis: AxisPolicy::X,
            repair: 2,
        },
    )
    .unwrap();
    let mut output = Output::default();
    assert_eq!(
        run_boundary(&mut grid, &state, &mut output, &dl).accepted,
        1
    );
    assert_eq!(
        run_boundary(&mut sweep, &state, &mut output, &dl).accepted,
        1
    );
    let change = Change::Bounds(a.id, disk(-2.0_f64.next_up().next_up(), 0.0, 0.5).aabb());
    assert!(matches!(change,Change::Bounds(_,bounds) if bounds.max().x < b.bounds.min().x));
    state.apply(change).unwrap();
    grid.apply(change).unwrap();
    sweep.apply(change).unwrap();
    assert_eq!(
        run_boundary(&mut grid, &state, &mut output, &dl).accepted,
        0
    );
    assert_eq!(
        run_boundary(&mut sweep, &state, &mut output, &dl).accepted,
        0
    );
}

#[test]
fn sweep_long_interval_reverse_order_and_teleport_fallback() {
    let mut state = State::default();
    let long = spawn(&mut state, 1000, rect(0.0, 0.0, 500.0, 2.0, 0.0));
    let mut small = Vec::new();
    for i in 0..100 {
        small.push(spawn(&mut state, i, disk(i as f64 * 2.0 - 100.0, 0.0, 0.3)));
    }
    spawn(&mut state, 1000, rect(0.0, 0.0, 500.0, 2.0, 0.0)); // equal bounds and same body
    let isolated = spawn(&mut state, 1001, disk(0.0, 25.0, 1.0));
    let all: Vec<_> = state.iter().collect();
    let mut sweep = Sweep::configured(
        &all,
        SweepSettings {
            axis: AxisPolicy::X,
            repair: 1,
        },
    )
    .unwrap();
    let dl = timer();
    let mut output = Output::default();
    let counts = run_boundary(&mut sweep, &state, &mut output, &dl);
    assert_eq!(counts.accepted, 200);
    assert!(counts.disjoint.unwrap() > 0);
    assert!(
        !output
            .as_slice()
            .contains(&Pair::canonical(long.id, isolated.id))
    );
    for (i, p) in small.into_iter().enumerate() {
        let change = Change::Bounds(p.id, disk(100.0 - i as f64 * 2.0, 0.0, 0.3).aabb());
        state.apply(change).unwrap();
        sweep.apply(change).unwrap();
    }
    run_boundary(&mut sweep, &state, &mut output, &dl);
    assert_eq!(metric(&sweep, "sweep_fallbacks_pass"), 1);
    assert_eq!(metric(&sweep, "sweep_swaps_tick"), 103);
    run_boundary(&mut sweep, &state, &mut output, &dl);
    assert_eq!(metric(&sweep, "sweep_full_sorts_pass"), 2);
    assert_eq!(metric(&sweep, "sweep_swaps_tick"), 0);
}

#[test]
fn adaptive_switches_axes_with_equal_spread_using_deterministic_initial_tie() {
    let dl = timer();
    let recipe = Recipe {
        family: Family::AxisTransition,
        count: 120,
        ticks: 20,
        seed: 12345,
        density: Density::Expanding,
    };
    let trace = Trace::generate(recipe, &dl).unwrap();
    let mut state = State::from_initial(&trace.initial).unwrap();
    let mut sweep = Sweep::build(&trace.initial).unwrap();
    let mut output = Output::default();
    run_boundary(&mut sweep, &state, &mut output, &dl);
    assert_eq!(metric(&sweep, "sweep_axis"), 0);
    for tick in trace.ticks {
        for change in tick.ops {
            state.apply(change).unwrap();
            sweep.apply(change).unwrap();
        }
        run_boundary(&mut sweep, &state, &mut output, &dl);
    }
    assert_eq!(metric(&sweep, "sweep_switches_pass"), 2);
    assert_eq!(metric(&sweep, "sweep_axis"), 0);

    let mut isotropic = State::default();
    for (i, (x, y)) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)]
        .into_iter()
        .enumerate()
    {
        spawn(&mut isotropic, i, disk(x, y, 1.0));
    }
    let mut sweep = Sweep::build(&isotropic.iter().collect::<Vec<_>>()).unwrap();
    run_boundary(&mut sweep, &isotropic, &mut output, &dl);
    assert_eq!(metric(&sweep, "sweep_axis"), 0);
}

#[test]
fn index_validation_catches_a_missing_proxy_even_with_zero_pairs() {
    let mut state = State::default();
    let first = spawn(&mut state, 0, disk(0.0, 0.0, 0.5));
    spawn(&mut state, 1, disk(10.0, 0.0, 0.5));
    let mut grid = Grid::build(&[first]).unwrap();
    let mut sweep = Sweep::build(&[first]).unwrap();
    let mut result = Output::default();
    assert_eq!(grid.enumerate(&mut result, &timer()).unwrap().accepted, 0);
    assert_eq!(sweep.enumerate(&mut result, &timer()).unwrap().accepted, 0);
    assert_eq!(grid.validate(&state), Err(Error::Integrity("live count")));
    assert_eq!(sweep.validate(&state), Err(Error::Integrity("live count")));
}

#[test]
fn memory_work_and_final_output_limits_fail_distinctly() {
    fn scene(n: usize, radius: f64, mask: u16) -> Vec<Proxy> {
        let mut state = State::default();
        for i in 0..n {
            state
                .spawn(
                    BodyId(i as u32),
                    Policy { mask, ..policy() },
                    disk(0.125, 0.125, radius),
                )
                .unwrap();
        }
        state.iter().collect()
    }
    let mut output = Output::default();
    assert_eq!(
        Grid::configured(
            &scene(4000, 8.0, 0),
            GridSettings {
                cell: 1.0,
                large: 300
            }
        )
        .unwrap()
        .enumerate(&mut output, &timer()),
        Err(Error::Limit("grid memberships"))
    );
    assert_eq!(
        Grid::build(&scene(3000, 1000.0, 0))
            .unwrap()
            .enumerate(&mut output, &timer()),
        Err(Error::Limit("grid oversized work"))
    );
    let crowded = scene(3200, 0.01, 0);
    assert_eq!(
        Grid::build(&crowded)
            .unwrap()
            .enumerate(&mut output, &timer()),
        Err(Error::Limit("grid raw encounters"))
    );
    assert_eq!(
        Sweep::build(&crowded)
            .unwrap()
            .enumerate(&mut output, &timer()),
        Err(Error::Limit("sweep raw encounters"))
    );
    let dense = scene(730, 0.01, 1);
    assert_eq!(
        Grid::build(&dense)
            .unwrap()
            .enumerate(&mut output, &timer()),
        Err(Error::Limit("final output pairs"))
    );
    output.clear();
    assert_eq!(
        Sweep::build(&dense)
            .unwrap()
            .enumerate(&mut output, &timer()),
        Err(Error::Limit("final output pairs"))
    );
    output.clear();
    assert_eq!(
        Sweep::build(&dense)
            .unwrap()
            .enumerate(&mut output, &Deadline::new(Duration::ZERO)),
        Err(Error::Deadline)
    );
}

#[test]
fn sampled_neighborhood_audit_finds_omission_independently() {
    let mut state = State::default();
    for i in 0..10 {
        spawn(&mut state, i, disk(1.0, i as f64 * 0.3, 0.5));
    }
    let dl = timer();
    let mut candidate = Grid::build(&state.iter().collect::<Vec<_>>()).unwrap();
    let mut output = Output::default();
    let counts = candidate.enumerate(&mut output, &dl).unwrap();
    let (mut keys, faults) = verify::inspect(&state, output.as_slice(), counts);
    assert!(faults.clean());
    let ids = verify::select(&state, 3, 167);
    assert_eq!(ids, verify::select(&state, 3, 167));
    assert_eq!(ids.len(), 3);
    let (comparisons, covered, faults) =
        verify::check_neighborhoods(&state, &ids, &keys, &dl).unwrap();
    assert_eq!(comparisons, 27);
    assert!(faults.clean() && covered > 0);
    let remove = keys
        .iter()
        .position(|p| ids.contains(&p.0) || ids.contains(&p.1))
        .unwrap();
    let omitted = keys.remove(remove);
    let (_, _, faults) = verify::check_neighborhoods(&state, &ids, &keys, &dl).unwrap();
    assert_eq!(faults.missing.example, Some(omitted));
}

struct History {
    reference: Reference,
    pending: bool,
}
impl Candidate for History {
    type Settings = ();
    fn configured(initial: &[Proxy], (): ()) -> Result<Self, Error> {
        Ok(Self {
            reference: Reference::build(initial)?,
            pending: false,
        })
    }
    fn apply(&mut self, change: Change) -> Result<(), Error> {
        if self.pending {
            return Err(Error::Integrity("skipped intervening enumeration"));
        }
        self.pending = true;
        self.reference.apply(change)
    }
    fn enumerate(&mut self, output: &mut Output, deadline: &Deadline) -> Result<Counts, Error> {
        self.pending = false;
        self.reference.enumerate(output, deadline)
    }
    fn validate(&self, state: &State) -> Result<(), Error> {
        self.reference.validate(state)
    }
    fn memory(&self) -> Memory {
        self.reference.memory()
    }
}

#[test]
fn selected_tick_replays_all_intervening_normal_enumerations() {
    let mut state = State::default();
    let p = spawn(&mut state, 0, disk(0., 0., 1.));
    let initial_digest = state.digest();
    let mut ticks = Vec::new();
    for i in 1..=3 {
        let change = Change::Bounds(p.id, disk(f64::from(i), 0., 1.).aabb());
        state.apply(change).unwrap();
        ticks.push(Tick {
            ops: vec![change],
            groups: [0, 0, 1, 0],
            digest: state.digest(),
            live: 1,
        });
    }
    let trace = Trace {
        initial: vec![p],
        initial_digest,
        ticks,
        operations: 3,
    };
    assert!(verify_run::<History>(&trace, Mode::Verify(Some(3)), (), &timer()).is_ok());
}

#[test]
fn budget_planner_charges_replayed_reference_not_optimized_visits() {
    let live = [10, 20, 30, 40];
    assert_eq!(
        reference_work(Mode::Verify(Some(2)), true, live.into_iter()),
        Ok(190 + 2 * 435)
    );
    assert_eq!(
        reference_work(Mode::Verify(Some(2)), false, live.into_iter()),
        Ok(435)
    );
    assert_eq!(
        reference_work(Mode::Observe(3), false, [100_000, 10_000].into_iter()),
        Ok(49_995_000)
    );
    let sample = Mode::Sample {
        tick: Some(2),
        count: 24,
        seed: 1,
    };
    assert_eq!(
        reference_work(sample, false, [100_000; 3].into_iter()),
        Ok(0)
    );
    assert_eq!(
        neighborhood_work(sample, [100_000; 3].into_iter()),
        Ok(24 * 99_999)
    );
    assert!(
        neighborhood_work(
            Mode::Sample {
                tick: None,
                count: 128,
                seed: 1
            },
            [100_000; 5].into_iter()
        )
        .is_err()
    );
    let parse =
        |s: &str| Config::parse(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
    let cfg=parse("sample sparse-moving 100 2 12345 expanding 2 --candidate sweep --axis y --repair 0 --samples 3 --audit-seed 4").unwrap();
    assert_eq!(
        cfg.reproduction(2),
        "sample sparse-moving 100 2 12345 expanding 2 --candidate sweep --axis y --repair 0 --samples 3 --audit-seed 4"
    );
    for invalid in [
        "verify --candidate grid --cell NaN",
        "verify --candidate grid --axis y",
        "verify --candidate sweep --repair 17",
        "verify --candidate sweep --cell 2",
        "sample --candidate reference",
        "sample --candidate grid --samples 129",
        "observe --candidate grid --audit-seed 1",
        "inspect --candidate grid",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}
