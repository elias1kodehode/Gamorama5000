use std::time::Duration;

#[test]
fn spatial_ties_preserve_subtree_membership_under_reversed_initial_input() {
    fn leaves(tree: &Tree, node: u32, order: &mut Vec<ColliderId>) {
        match tree.node(node).kind {
            Kind::Leaf(index) => order.push(tree.store.proxies[index as usize].id),
            Kind::Branch([left, right]) => {
                leaves(tree, left, order);
                leaves(tree, right, order);
            }
            Kind::Free(_) => unreachable!(),
        }
    }

    let mut state = State::default();
    let forward: Vec<_> = (0..65)
        .map(|i| spawn(&mut state, i, circle(-7.0, 15.0, 1.0)))
        .collect();
    let reversed: Vec<_> = forward.iter().copied().rev().collect();
    let a = Tree::configured(&forward, spatial()).unwrap();
    let mut b = Tree::configured(&reversed, spatial()).unwrap();
    a.validate(&state).unwrap();
    b.validate(&state).unwrap();
    assert_eq!(b.store.proxies, reversed);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    leaves(&a, a.root, &mut left);
    leaves(&b, b.root, &mut right);
    assert_eq!(left, right);
    assert!(left.windows(2).all(|p| p[0] < p[1]));
    assert_eq!(a.node(a.root).height, 7);
    assert_eq!(a.memory().scratch_bytes, 0);
    let mut output = Output::default();
    assert_eq!(
        current(&state, &mut b, &mut output, &deadline()).accepted,
        2080
    );
}

#[test]
fn spatial_empty_and_sparse_slot_initialization_reuses_original_lifecycle() {
    let timer = deadline();
    let mut state = State::default();
    let mut tree = Tree::configured(&[], spatial()).unwrap();
    let mut output = Output::default();
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 0);
    let old = spawn(&mut state, 0, circle(0.0, 0.0, 0.5));
    let retained = spawn(&mut state, 1, circle(0.0, 0.0, 0.5));
    state.apply(Change::Remove(old.id)).unwrap();
    assert!(
        matches!(Tree::configured(&[retained,retained],spatial()),Err(Error::UnexpectedInsert(id)) if id==retained.id)
    );
    let mut tree = Tree::configured(&[retained], spatial()).unwrap();
    tree.validate(&state).unwrap();
    let replacement = spawn(&mut state, 0, circle(0.0, 0.0, 0.5));
    assert_ne!(replacement.id, old.id);
    tree.apply(Change::Insert(replacement)).unwrap();
    assert_eq!(
        tree.apply(Change::Remove(old.id)),
        Err(Error::Missing(old.id))
    );
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 1);
    apply(&mut state, &mut tree, Change::Remove(retained.id));
    apply(&mut state, &mut tree, Change::Remove(replacement.id));
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 0);
    assert_eq!(tree.free_count, 3);
}

use super::*;
use crate::contract::{BodyId, BodyKind, Policy};
use crate::reference;
use crate::runner::{Config, Mode, neighborhood_work, reference_work};
use crate::shapes::{Box2, Circle, Shape};
use crate::trace::{Density, Family, Recipe, Trace};
use crate::verify;

fn deadline() -> Deadline {
    Deadline::new(Duration::from_secs(12))
}

fn solid() -> Policy {
    Policy {
        kind: BodyKind::Dynamic,
        category: 1,
        mask: 1,
        sensor: false,
    }
}

fn circle(x: f64, y: f64, r: f64) -> Shape {
    Shape::Circle(Circle::new(Vec2::new(x, y), r).unwrap())
}

fn rect(x: f64, y: f64, a: f64, b: f64, angle: f64) -> Shape {
    Shape::Box(Box2::new(Vec2::new(x, y), Vec2::new(a, b), angle).unwrap())
}

fn spawn(state: &mut State, body: usize, shape: Shape) -> Proxy {
    state.spawn(BodyId(body as u32), solid(), shape).unwrap()
}

fn current(state: &State, tree: &mut Tree, output: &mut Output, timer: &Deadline) -> Counts {
    tree.validate(state).unwrap();
    output.clear();
    let counts = tree.enumerate(output, timer).unwrap();
    let mut expected = Output::default();
    reference::enumerate(&state.iter().collect::<Vec<_>>(), &mut expected, timer).unwrap();
    let faults = verify::compare(state, expected.as_slice(), output.as_slice(), counts);
    assert!(faults.clean(), "{faults:?}");
    assert_eq!(
        counts.raw,
        counts.accepted as u64 + counts.disjoint.unwrap() + counts.ineligible.unwrap()
    );
    counts
}

fn apply(state: &mut State, tree: &mut Tree, change: Change) {
    state.apply(change).unwrap();
    tree.apply(change).unwrap();
}

fn zero() -> TreeSettings {
    TreeSettings {
        margin: 0.0,
        relative: 0.0,
        ..TreeSettings::default()
    }
}

fn spatial() -> TreeSettings {
    TreeSettings {
        build: BuildPolicy::Spatial,
        ..TreeSettings::default()
    }
}

#[test]
fn all_recipes_exact_in_both_builders_and_original_fat_configurations() {
    for family in Family::ALL {
        for (seed, density) in [(12345, Density::Expanding), (77123, Density::Fixed)] {
            let recipe = Recipe {
                family,
                count: 100,
                ticks: 16,
                seed,
                density,
            };
            let timer = deadline();
            let trace = Trace::generate(recipe, &timer).unwrap();
            for settings in [
                zero(),
                TreeSettings::default(),
                TreeSettings {
                    margin: 0.0,
                    relative: 0.2,
                    ..TreeSettings::default()
                },
                spatial(),
            ] {
                replay(&trace, settings, &timer);
            }
        }
    }
}

fn replay(trace: &Trace, settings: TreeSettings, timer: &Deadline) {
    let mut state = State::from_initial(&trace.initial).unwrap();
    let mut tree = Tree::configured(&trace.initial, settings).unwrap();
    let mut pairs = Output::default();
    current(&state, &mut tree, &mut pairs, timer);
    for tick in &trace.ticks {
        for &change in &tick.ops {
            apply(&mut state, &mut tree, change);
        }
        assert_eq!(state.digest(), tick.digest);
        current(&state, &mut tree, &mut pairs, timer);
    }
}

#[test]
fn long_coherent_realistic_teleport_and_lifecycle_traces() {
    for family in [
        Family::Coherent,
        Family::Realistic,
        Family::Teleports,
        Family::LongChurn,
    ] {
        let timer = deadline();
        let trace = Trace::generate(
            Recipe {
                family,
                count: 192,
                ticks: 96,
                seed: 12345,
                density: Density::Expanding,
            },
            &timer,
        )
        .unwrap();
        replay(&trace, TreeSettings::default(), &timer);
        replay(&trace, spatial(), &timer);
    }
}

fn join(tree: &mut Tree, a: u32, b: u32) -> u32 {
    let node = Node {
        parent: NONE,
        height: 0,
        bounds: tree.node(a).bounds,
        kind: Kind::Branch([a, b]),
    };
    let parent = tree.allocate(node);
    tree.nodes[a as usize].parent = parent;
    tree.nodes[b as usize].parent = parent;
    tree.refit(parent);
    parent
}

#[test]
fn all_rotation_directions_at_and_below_root() {
    for side in [0, 1] {
        for inner_heavy in [false, true] {
            for below_root in [false, true] {
                let mut state = State::default();
                for i in 0..if below_root { 6 } else { 4 } {
                    spawn(&mut state, i, circle(i as f64 * 3.0, 0.0, 0.4));
                }
                let initial: Vec<_> = state.iter().collect();
                let mut tree = Tree::new(zero());
                tree.reserve_nodes(2 * initial.len() - 1).unwrap();
                tree.store = Store::build(&initial).unwrap();
                for p in initial {
                    let index = p.id.slot as usize;
                    let leaf = tree.allocate(Node::leaf(p.bounds.into(), index));
                    tree.leaf_by_slot.push(leaf);
                }
                let pair = join(&mut tree, 0, 1);
                let heavy = if inner_heavy == (side == 0) {
                    join(&mut tree, 2, pair)
                } else {
                    join(&mut tree, pair, 2)
                };
                let broken = if side == 0 {
                    join(&mut tree, heavy, 3)
                } else {
                    join(&mut tree, 3, heavy)
                };
                let root = if below_root {
                    let neighbor = join(&mut tree, 4, 5);
                    join(&mut tree, broken, neighbor)
                } else {
                    broken
                };
                tree.root = root;
                assert!(tree.validate(&state).is_err());
                tree.repair(broken).unwrap();
                assert_eq!(tree.work.rotations, if inner_heavy { 2 } else { 1 });
                assert_eq!(tree.root == root, below_root);
                tree.validate(&state).unwrap();
            }
        }
    }
}

fn height_bound(n: usize) -> u32 {
    let (mut smaller, mut larger, mut h) = (1, 2, 0);
    while larger <= n {
        (smaller, larger) = (larger, smaller + larger);
        h += 1;
    }
    h
}

#[test]
fn adversarial_insertions_remain_bounded_and_release_all_slots() {
    const N: usize = 4096;
    for pattern in [
        "ascending-x",
        "ascending-y",
        "reverse",
        "permutation",
        "identical",
        "clustered",
        "unequal",
    ] {
        let mut state = State::default();
        for i in 0..N {
            let position = match pattern {
                "ascending-x" | "ascending-y" => i,
                "reverse" => N - 1 - i,
                _ => (i * 104729) % N,
            } as f64
                * 3.0;
            let shape = match pattern {
                "ascending-y" => circle(0.0, position, 0.5),
                "identical" => circle(-42.0, 10.0, 0.5),
                "clustered" => circle(
                    position.rem_euclid(97.0) - 62.0,
                    position.rem_euclid(109.0),
                    0.3,
                ),
                "unequal" if i == 0 => rect(0.0, 0.0, 1e4, 1e-4, 0.0),
                _ => circle(position, 0.0, 0.5),
            };
            spawn(&mut state, i, shape);
        }
        let initial: Vec<_> = state.iter().collect();
        let mut tree = Tree::build(&initial).unwrap();
        tree.validate(&state).unwrap();
        let peak_slots = tree.nodes.len();
        let height = tree.node(tree.root).height;
        let perimeter_ratio = tree
            .quality()
            .find(|(key, _)| *key == "tree_perimeter_ratio")
            .unwrap()
            .1;
        println!(
            "adversarial-order {pattern} leaves={N} height={height} theoretical_max={} rotations={} perimeter_ratio={perimeter_ratio:.5}",
            height_bound(N),
            tree.work.rotations
        );
        assert_eq!(peak_slots, 2 * N - 1);
        assert!(height <= height_bound(N));
        assert!(tree.work.refits < 3 * N as u64 * u64::from(MAX_HEIGHT));
        let bulk = Tree::configured(&initial, spatial()).unwrap();
        bulk.validate(&state).unwrap();
        assert_eq!(bulk.node(bulk.root).height, N.ilog2());
        assert_eq!(bulk.work.rotations, 0);
        assert_eq!(bulk.nodes.len(), peak_slots);
        println!(
            "spatial-order {pattern} leaves={N} height={} requested_order_bytes={}",
            bulk.node(bulk.root).height,
            N * size_of::<u32>()
        );
        if pattern == "ascending-x" {
            let mut output = Output::default();
            assert_eq!(
                tree.enumerate(&mut output, &deadline()).unwrap().accepted,
                0
            );
            for (i, p) in initial
                .iter()
                .step_by(2)
                .chain(initial.iter().skip(1).step_by(2).rev())
                .enumerate()
            {
                apply(&mut state, &mut tree, Change::Remove(p.id));
                if i % 128 == 0 {
                    tree.validate(&state).unwrap();
                }
            }
            tree.validate(&state).unwrap();
            assert_eq!(tree.root, NONE);
            assert_eq!(tree.free_count, peak_slots);
            assert_eq!(
                tree.enumerate(&mut output, &deadline()).unwrap().accepted,
                0
            );
            for i in 0..N {
                let p = spawn(&mut state, i, circle(i as f64 * 3.0, 0.0, 0.5));
                assert_eq!(p.id.generation, 2);
                tree.apply(Change::Insert(p)).unwrap();
            }
            tree.validate(&state).unwrap();
            assert_eq!(tree.nodes.len(), peak_slots);
            assert_eq!(tree.free_count, 0);
        }
    }
}

#[test]
fn tight_pairs_begin_and_end_inside_unmodified_fat_leaves() {
    let timer = deadline();
    let mut state = State::default();
    spawn(&mut state, 0, circle(0.0, 0.0, 0.5));
    let p = spawn(&mut state, 1, circle(1.10, 0.0, 0.5));
    let mut tree = Tree::configured(
        &state.iter().collect::<Vec<_>>(),
        TreeSettings {
            margin: 0.25,
            relative: 0.0,
            ..TreeSettings::default()
        },
    )
    .unwrap();
    let mut output = Output::default();
    let initial = current(&state, &mut tree, &mut output, &timer);
    assert_eq!(
        (initial.raw, initial.accepted, initial.disjoint),
        (1, 0, Some(1))
    );
    let leaf = tree.leaf_by_slot[p.id.slot as usize];
    let fat = tree.node(leaf).bounds;
    for index in 0..20 {
        let x = if index % 2 == 0 { 0.99 } else { 1.10 };
        apply(
            &mut state,
            &mut tree,
            Change::Bounds(p.id, circle(x, 0.0, 0.5).aabb()),
        );
        assert_eq!(
            current(&state, &mut tree, &mut output, &timer).accepted,
            usize::from(index % 2 == 0)
        );
        assert_eq!(tree.node(leaf).bounds, fat);
    }
    assert_eq!(tree.work.retained, 20);
    assert_eq!(tree.work.escaped + tree.work.shrunk, 0);
}

#[test]
fn size_changes_rotation_and_static_teleports_reuse_leaf_nodes() {
    let timer = deadline();
    let mut state = State::default();
    let p = spawn(&mut state, 0, circle(-1e6, 1e6, 1e4));
    let b = spawn(&mut state, 1, circle(-1e6 + 50.0, 1e6, 1.0));
    let fixed = Policy {
        kind: BodyKind::Static,
        ..solid()
    };
    let mut tree = Tree::build(&[p, b]).unwrap();
    let leaf = tree.leaf_by_slot[p.id.slot as usize];
    let mut output = Output::default();
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 1);
    apply(&mut state, &mut tree, Change::Policy(p.id, fixed));
    assert_eq!(tree.work.escaped + tree.work.shrunk, 0);
    apply(
        &mut state,
        &mut tree,
        Change::Bounds(p.id, circle(-1e6, 1e6, 1e-4).aabb()),
    );
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 0);
    assert_eq!(tree.work.shrunk, 1);
    let shapes = [
        circle(1e6, -1e6, 1e-4),
        rect(1e6, -1e6, 1e4, 1e-4, 0.0),
        rect(1e6, -1e6, 1e4, 1e-4, 0.71),
    ];
    for shape in shapes {
        apply(&mut state, &mut tree, Change::Bounds(p.id, shape.aabb()));
        current(&state, &mut tree, &mut output, &timer);
        assert_eq!(tree.leaf_by_slot[p.id.slot as usize], leaf);
        assert_eq!(tree.nodes.len(), 3);
    }
    assert_eq!(tree.work.escaped, 3);
    let fat = Bounds::from(shapes[2].aabb())
        .fatten(TreeSettings {
            margin: 32.0,
            relative: 1.0,
            ..TreeSettings::default()
        })
        .unwrap();
    assert!(fat.valid() && fat.contains(Bounds::from(shapes[2].aabb())));
}

#[test]
fn exact_touch_gap_and_full_identity_replacement() {
    let timer = deadline();
    let mut state = State::default();
    let a = spawn(&mut state, 1, circle(-2.0_f64.next_up(), 0.0, 0.5));
    let b = spawn(&mut state, 2, circle(-1.0, 0.0, 0.5));
    assert_eq!(a.bounds.max().x, b.bounds.min().x);
    let mut tree = Tree::configured(&[a, b], zero()).unwrap();
    let mut output = Output::default();
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 1);
    apply(
        &mut state,
        &mut tree,
        Change::Bounds(a.id, circle(-2.0_f64.next_up().next_up(), 0.0, 0.5).aabb()),
    );
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 0);
    assert_eq!(
        tree.apply(Change::Insert(a)),
        Err(Error::UnexpectedInsert(a.id))
    );
    apply(&mut state, &mut tree, Change::Remove(a.id));
    let p = spawn(&mut state, 1, circle(-1.0, 0.0, 0.5));
    tree.apply(Change::Insert(p)).unwrap();
    assert_eq!(p.id.slot, a.id.slot);
    assert_ne!(p.id, a.id);
    for change in [
        Change::Bounds(a.id, a.bounds),
        Change::Policy(a.id, solid()),
        Change::Remove(a.id),
    ] {
        assert_eq!(tree.apply(change), Err(Error::Missing(a.id)));
    }
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 1);
    apply(&mut state, &mut tree, Change::Remove(b.id));
    apply(&mut state, &mut tree, Change::Remove(p.id));
    assert_eq!(current(&state, &mut tree, &mut output, &timer).accepted, 0);
}

#[test]
fn validator_rejects_structural_and_metadata_faults() {
    let mut state = State::default();
    let mut initial = Vec::new();
    for i in 0..4 {
        initial.push(spawn(&mut state, i, circle(3.0 * i as f64, 0.0, 0.5)));
    }
    let faults: [fn(&mut Tree); 8] = [
        |t| t.root = NONE,
        |t| t.nodes[t.root as usize].parent = t.root,
        |t| t.nodes[t.root as usize].height += 1,
        |t| {
            let root = t.root;
            let [a, _] = t.node(root).children();
            t.nodes[root as usize].kind = Kind::Branch([a, a]);
        },
        |t| t.nodes[t.root as usize].bounds = Bounds::from(circle(40.0, 0.0, 0.5).aabb()),
        |t| {
            let leaf = t.leaf_by_slot[2];
            t.detach(leaf).unwrap();
            t.release(leaf);
        },
        |t| t.leaf_by_slot[2] = t.leaf_by_slot[0],
        |t| t.store.proxies[0].policy.mask = 0,
    ];
    for corrupt in faults {
        let mut tree = Tree::build(&initial).unwrap();
        corrupt(&mut tree);
        assert!(tree.validate(&state).is_err());
    }
    let mut tree = Tree::build(&initial).unwrap();
    apply(&mut state, &mut tree, Change::Remove(initial[0].id));
    tree.nodes[tree.free_head as usize].kind = Kind::Free(tree.free_head);
    assert!(tree.validate(&state).is_err());
    let mut isolated = State::default();
    let p = spawn(&mut isolated, 0, circle(0.0, 0.0, 1.0));
    let mut tree = Tree::build(&[p]).unwrap();
    tree.nodes[tree.root as usize].bounds = circle(0.0, 0.0, 0.1).aabb().into();
    assert_eq!(
        tree.validate(&isolated),
        Err(Error::Integrity("tree leaf height or fat containment"))
    );
}

#[test]
fn work_limits_and_partial_outputs_are_distinct() {
    let mut state = State::default();
    for i in 0..730 {
        spawn(&mut state, i, circle(0.0, 0.0, 1.0));
    }
    let mut tree = Tree::build(&state.iter().collect::<Vec<_>>()).unwrap();
    let timer = deadline();
    let mut output = Output::default();
    for (limits, reason) in [
        (
            Limits {
                visits: 1,
                ..LIMITS
            },
            "tree node visits",
        ),
        (Limits { raw: 0, ..LIMITS }, "tree raw encounters"),
        (Limits { stack: 1, ..LIMITS }, "tree traversal scratch"),
    ] {
        assert!(
            matches!(tree.traverse(&mut output,&timer,limits),Err(Error::Limit(label)) if reason==label)
        );
        output.clear();
    }
    assert_eq!(
        tree.enumerate(&mut output, &timer),
        Err(Error::Limit("final output pairs"))
    );
    assert_eq!(output.as_slice().len(), crate::contract::MAX_PAIRS);
    output.clear();
    assert_eq!(
        tree.enumerate(&mut output, &Deadline::new(Duration::ZERO)),
        Err(Error::Deadline)
    );
    let mut empty = Tree::new(zero());
    assert_eq!(
        empty.reserve_nodes(MAX_NODES + 1),
        Err(Error::Limit("tree nodes"))
    );
}

#[test]
fn sampled_observation_plans_only_selected_boundaries_on_every_pass() {
    let mode = Mode::ObserveSampled {
        repeats: 3,
        count: 3,
        seed: 4,
    };
    assert_eq!(
        reference_work(mode, false, [1000, 10, 20, 30].into_iter()),
        Ok(0)
    );
    assert_eq!(
        neighborhood_work(mode, [1000, 10, 20, 30].into_iter()),
        Ok(4 * 3 * (9 + 29))
    );
    assert_eq!(
        neighborhood_work(mode, [1000, 10].into_iter()),
        Ok(4 * 3 * 9)
    );
    assert!(
        neighborhood_work(
            Mode::ObserveSampled {
                repeats: 12,
                count: 128,
                seed: 0
            },
            [100_000; 3].into_iter()
        )
        .is_err()
    );
    let parse = |input: &str| {
        Config::parse(
            &input
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    };
    let phrase = "observe-sampled realistic 25000 4 12345 expanding 3 --candidate tree --margin 0.1 --relative 0.05 --tree-build spatial --samples 32 --audit-seed 7";
    assert_eq!(parse(phrase).unwrap().reproduction(1), phrase);
    assert!(parse("observe-sampled --candidate grid --samples 32").is_ok());
    assert!(parse("observe-sampled --candidate sweep --samples 32").is_ok());
    for invalid in [
        "observe-sampled --candidate reference",
        "sample --candidate tree --margin NaN",
        "verify --candidate tree --margin 32.1",
        "observe --candidate tree --relative -0.01",
        "verify --candidate tree --relative inf",
        "verify --candidate grid --relative 0.1",
        "verify --candidate tree --cell 3",
        "verify --candidate tree --tree-build unknown",
        "verify --candidate grid --tree-build spatial",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}
