use super::*;
use gamorama5000_engine::ecs::{Component, Entity, EntityError};
use std::hint::black_box;

const TRIALS: usize = 5;
const DT: f32 = 1.0 / 64.0;

fn clock<T>(work: impl FnOnce() -> T) -> (Duration, T) {
    let start = Instant::now();
    let result = work();
    (start.elapsed(), result)
}

fn sample(case: &str, population: usize, trial: usize, ops: usize, time: Duration, check: u64) {
    println!(
        "sample,{case},{population},{trial},{ops},{},{check}",
        time.as_nanos()
    );
}

fn position_bits(p: Position) -> u64 {
    (u64::from(p.0[0].to_bits()) << 32) | u64::from(p.0[1].to_bits())
}

fn wrap_sum(values: impl Iterator<Item = u64>) -> u64 {
    values.fold(0, u64::wrapping_add)
}

struct Marker<const N: usize>;
struct Force([f32; 2]);
struct Gain(f32);
struct Noise;

fn dense_fixture(n: usize, tables: usize) -> (World, Entity) {
    let mut world = World::try_new().unwrap();
    world.register::<Position>().unwrap();
    world.register::<Velocity>().unwrap();
    world.register::<Force>().unwrap();
    world.register::<Gain>().unwrap();
    world.register::<Noise>().unwrap();
    macro_rules! groups {
        ($($ordinal:literal),+) => {{
            $(world.register::<Marker<$ordinal>>().unwrap();)+
            |world: &mut World, id, group: usize| {
                $(
                    if group & (1 << $ordinal) != 0 {
                        world.insert(id, Marker::<$ordinal>).unwrap();
                    }
                )+
            }
        }};
    }
    let markers = groups!(0, 1, 2, 3, 4, 5);
    let mut pivot = None;
    for i in 0..n {
        let id = world
            .spawn((
                Position([(i % 509) as f32, -((i % 223) as f32)]),
                Velocity([1.25, -2.0]),
                Force([0.125, -0.25]),
                Gain(0.5),
            ))
            .unwrap();
        markers(&mut world, id, i * tables / n);
        pivot.get_or_insert(id);
    }
    if tables > 1 {
        world.spawn((Position([0.0, 0.0]), Noise)).unwrap();
        let empty = world.spawn((Velocity([0.0, 0.0]), Noise)).unwrap();
        world.despawn(empty).unwrap();
    }
    (world, pivot.unwrap())
}

#[derive(Clone, Copy, PartialEq)]
enum Dense {
    Movement,
    Handles,
    Integration,
}

fn dense(n: usize, tables: usize, workload: Dense) {
    let case = match workload {
        Dense::Movement => format!("move-{tables}"),
        Dense::Handles => format!("handles-{tables}"),
        Dense::Integration => format!("integration-{tables}"),
    };
    let steps = (1_024_000 / n).max(10);
    for trial in 1..=TRIALS {
        let (mut world, pivot) = dense_fixture(n, tables);
        let snapshot = world.diagnostics();
        assert_eq!(
            snapshot.populated_archetypes,
            tables + usize::from(tables > 1)
        );
        assert_eq!(snapshot.empty_archetypes, usize::from(tables > 1));
        if trial == 1 {
            println!(
                "layout,{case},{n},{},{},{tables}",
                snapshot.encountered_archetypes, snapshot.populated_archetypes
            );
        }
        let mut visits = 0;
        let mut step = |world: &mut World| {
            let world = black_box(world);
            let count = match workload {
                Dense::Movement => {
                    world.for_each::<(Write<Position>, Read<Velocity>), _>(|_, (p, v)| {
                        advance(p, v);
                    })
                }
                Dense::Handles => {
                    world.for_each::<(Write<Position>, Read<Velocity>), _>(|id, (p, v)| {
                        visits += usize::from(id == pivot);
                        advance(p, v);
                    })
                }
                Dense::Integration => {
                    world
                        .for_each::<(Write<Position>, Write<Velocity>, Read<Force>, Read<Gain>), _>(
                            |_, (p, v, f, gain)| {
                                for (speed, force) in v.0.iter_mut().zip(f.0) {
                                    *speed += (force * gain.0) * DT;
                                }
                                advance(p, v);
                            },
                        )
                }
            }
            .unwrap();
            assert_eq!(black_box(count), n);
        };
        for _ in 0..8 {
            step(&mut world);
        }
        let (elapsed, ()) = clock(|| {
            for _ in 0..steps {
                step(&mut world);
            }
        });
        assert_eq!(
            visits,
            if workload == Dense::Handles {
                steps + 8
            } else {
                0
            }
        );
        let mut checksum = 0_u64;
        world
            .for_each_read::<(Read<Position>, Read<Velocity>), _>(|_, (p, _)| {
                checksum = checksum.wrapping_add(position_bits(*p));
            })
            .unwrap();
        let expected = wrap_sum((0..n).map(|i| {
            let mut p = Position([(i % 509) as f32, -((i % 223) as f32)]);
            let mut v = [1.25, -2.0];
            for _ in 0..steps + 8 {
                if workload == Dense::Integration {
                    v[0] += 0.000_976_562_5;
                    v[1] -= 0.001_953_125;
                }
                p.0[0] += v[0] / 64.0;
                p.0[1] += v[1] / 64.0;
            }
            position_bits(p)
        }));
        assert_eq!(checksum, expected);
        sample(&case, n, trial, n * steps, elapsed, checksum);
    }
}

fn advance(position: &mut Position, velocity: &Velocity) {
    for (coordinate, speed) in position.0.iter_mut().zip(velocity.0) {
        *coordinate += speed * DT;
    }
}

fn point() {
    let n = 10_000;
    for trial in 1..=TRIALS {
        let mut world = World::try_new().unwrap();
        world.register::<u64>().unwrap();
        world.register::<Marker<0>>().unwrap();
        let stale: Vec<_> = (0..n).map(|_| world.spawn(()).unwrap()).collect();
        for &id in &stale {
            world.despawn(id).unwrap();
        }
        let live: Vec<_> = (0..n).map(|i| world.spawn((i as u64,)).unwrap()).collect();
        for &id in &live[..512] {
            black_box(world.get::<u64>(id).unwrap());
        }
        let indices: Vec<_> = (0..n).map(|i| (i * 7919 + trial * 17) % n).collect();
        let (elapsed, checksum) = clock(|| {
            indices
                .iter()
                .map(|&i| *world.get::<u64>(live[i]).unwrap().unwrap())
                .sum::<u64>()
        });
        let expected = (n * (n - 1) / 2) as u64;
        assert_eq!(checksum, expected);
        sample("present", n, trial, n, elapsed, checksum);
        let (elapsed, absent) = clock(|| {
            indices
                .iter()
                .filter(|&&i| world.get::<Marker<0>>(live[i]).unwrap().is_none())
                .count()
        });
        assert_eq!(absent, n);
        sample("absent", n, trial, n, elapsed, absent as u64);
        let (elapsed, rejected) = clock(|| {
            indices
                .iter()
                .filter(|&&i| {
                    matches!(world.get::<u64>(stale[i]), Err(EntityError::StaleOrNotLive))
                })
                .count()
        });
        assert_eq!(rejected, n);
        sample("stale", n, trial, n, elapsed, rejected as u64);
        let (elapsed, checksum) = clock(|| {
            indices
                .iter()
                .map(|&i| world.insert(live[i], 7_u64).unwrap().unwrap())
                .sum::<u64>()
        });
        assert_eq!(checksum, expected);
        assert!(
            live.iter()
                .all(|&id| world.get::<u64>(id).unwrap() == Some(&7))
        );
        sample("replace", n, trial, n, elapsed, checksum);
    }
}

fn migration<T: Component>(name: &str, payload: impl Fn(usize) -> T, verify: impl Fn(&T) -> u64) {
    let n = 5_000;
    let mut checks = Vec::new();
    for trial in 0..=TRIALS {
        let mut world = World::try_new().unwrap();
        world.register::<T>().unwrap();
        world.register::<u32>().unwrap();
        let ids: Vec<_> = (0..n)
            .map(|i| world.spawn((payload(i),)).unwrap())
            .collect();
        for stage in ["cold", "retained"] {
            let (elapsed, checksum) = clock(|| {
                for &id in &ids {
                    assert!(world.insert(id, 7_u32).unwrap().is_none());
                }
                ids.iter()
                    .map(|&id| u64::from(world.remove::<u32>(id).unwrap().unwrap()))
                    .sum::<u64>()
            });
            assert_eq!(checksum, n as u64 * 7);
            let observed = ids
                .iter()
                .map(|&id| verify(world.get::<T>(id).unwrap().unwrap()))
                .sum::<u64>();
            checks.push(observed);
            assert_eq!(world.diagnostics().empty_archetypes, 1);
            if trial > 0 {
                sample(
                    &format!("{name}-{stage}"),
                    n,
                    trial,
                    n * 2,
                    elapsed,
                    observed,
                );
            }
        }
    }
    assert!(checks.windows(2).all(|pair| pair[0] == pair[1]));
}

fn lifecycle(n: usize, trial: usize, deferred: bool) {
    let mut world = World::try_new().unwrap();
    world.register::<u64>().unwrap();
    let mut commands = CommandBuffer::new();
    let mut ids = Vec::with_capacity(n);
    for phase in ["cold", "retained"] {
        let label = if deferred { "deferred" } else { "direct" };
        let (elapsed, report) = clock(|| {
            if deferred {
                for i in 0..n {
                    commands.spawn((i as u64,)).unwrap();
                }
                Some(commands.flush(&mut world).unwrap())
            } else {
                ids.extend((0..n).map(|i| world.spawn((i as u64,)).unwrap()));
                None
            }
        });
        if let Some(report) = report {
            ids.extend(report.outcomes.into_iter().map(|outcome| match outcome {
                CommandOutcome::Spawn(Ok(id)) => id,
                _ => panic!("unexpected {outcome:?}"),
            }));
        }
        let checksum = ids
            .iter()
            .map(|&id| *world.get::<u64>(id).unwrap().unwrap())
            .sum::<u64>();
        assert_eq!(checksum, (n * (n - 1) / 2) as u64);
        if trial != 0 {
            sample(
                &format!("{label}-spawn-{phase}"),
                n,
                trial,
                n,
                elapsed,
                checksum,
            );
        }
        let (elapsed, report) = clock(|| {
            if deferred {
                for &id in &ids {
                    commands.despawn(id).unwrap();
                }
                Some(commands.flush(&mut world).unwrap())
            } else {
                for &id in &ids {
                    world.despawn(id).unwrap();
                }
                None
            }
        });
        if let Some(report) = report {
            assert_eq!(report.outcomes.len(), ids.len());
            for (outcome, &id) in report.outcomes.into_iter().zip(&ids) {
                assert!(
                    matches!(outcome, CommandOutcome::Despawn {entity, result: Ok(())} if entity == id)
                );
            }
        }
        ids.clear();
        assert_eq!(world.diagnostics().live_entities, 0);
        if trial != 0 {
            sample(&format!("{label}-despawn-{phase}"), n, trial, n, elapsed, 0);
        }
    }
}

fn mixed(n: usize, lifetime: f32) {
    let mut expected = None;
    for trial in 1..=TRIALS {
        let mut sim = Simulation::new(n, lifetime).unwrap();
        for _ in 0..64 {
            sim.step(DT).unwrap();
        }
        let mut totals = Step::default();
        let (elapsed, ()) = clock(|| {
            for _ in 0..256 {
                let step = sim.step(DT).unwrap();
                totals.spawned += step.spawned;
                totals.despawned += step.despawned;
                totals.migrated += step.migrated;
                totals.flush += step.flush;
            }
        });
        let mut checksum = 0_u64;
        let visited = sim
            .world()
            .for_each_read::<(Read<Position>, Read<Age>, Read<Appearance>, Read<Velocity>), _>(
                |_, (pos, age, visual, vel)| {
                    for bits in [
                        position_bits(*pos),
                        position_bits(Position(vel.0)),
                        u64::from(age.remaining.to_bits()),
                        u64::from(visual.0.to_bits()),
                    ] {
                        checksum = checksum.wrapping_add(bits);
                    }
                },
            )
            .unwrap();
        assert_eq!(visited, n);
        assert_eq!(sim.live(), n);
        assert_eq!(totals.spawned, totals.despawned);
        assert!(totals.spawned > 0 && totals.migrated > 0);
        let observed = (checksum, totals.spawned, totals.despawned, totals.migrated);
        assert_eq!(*expected.get_or_insert(observed), observed);
        sample(
            &format!("mixed-life-{lifetime}"),
            n,
            trial,
            256,
            elapsed,
            checksum,
        );
        println!(
            "mixed,{n},{lifetime},{trial},{},{},{},{},{}",
            totals.spawned,
            totals.despawned,
            totals.migrated,
            totals.flush.as_nanos(),
            sim.world().diagnostics().reserved.total()
        );
    }
}

fn retention() {
    let mut scene = Simulation::new(0, 2.0).unwrap();
    let log = |stage: &str, scene: &Simulation| {
        println!("memory,{stage},{:?}", scene.world().diagnostics());
    };
    log("empty", &scene);
    scene.set_target(10_000);
    scene.step(0.0).unwrap();
    log("growth", &scene);
    scene.step(1.0).unwrap();
    log("expansion", &scene);
    for _ in 0..8 {
        scene.step(0.5).unwrap();
    }
    log("churn", &scene);
    scene.set_target(1_000);
    scene.step(0.0).unwrap();
    log("contraction", &scene);
    assert_eq!(scene.world().diagnostics().live_entities, 1_000);
}

#[test]
#[ignore = "bounded Release production ECS observations"]
fn production_observations() {
    println!("sample-fields,case,population,trial,operations,total_ns,checksum");
    println!("layout-fields,case,population,encountered,populated,matching");
    println!("mixed-fields,population,lifetime,trial,spawns,despawns,migrations,flush_ns,reserved");
    for n in [1_000, 10_000, 100_000] {
        dense(n, 1, Dense::Movement);
    }
    for tables in [16, 64] {
        dense(10_000, tables, Dense::Movement);
    }
    dense(10_000, 1, Dense::Integration);
    dense(10_000, 1, Dense::Handles);
    point();
    migration("small", |i| i as u64, |value| *value);
    migration("large", |i| [i as u64; 128], |value| value.iter().sum());
    for trial in 0..=TRIALS {
        for deferred in [trial % 2 != 0, trial % 2 == 0] {
            lifecycle(10_000, trial, deferred);
        }
    }
    for n in [1_000, 10_000] {
        for lifetime in [2.0, 8.0] {
            mixed(n, lifetime);
        }
    }
    retention();
}
