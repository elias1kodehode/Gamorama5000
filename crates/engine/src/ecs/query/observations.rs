use super::*;
use crate::ecs::World;
use std::hint::black_box;
use std::time::{Duration, Instant};

const STEP: f32 = 0.125;
const TRIALS: usize = 7;
const ROWS_PER_TRIAL: usize = 8_192_000;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f32, f32);

#[derive(Clone, Copy)]
struct Velocity(f32, f32);

#[derive(Clone, Copy)]
struct Force(f32, f32);

#[derive(Clone, Copy)]
struct Gain(f32);

struct Marker<const BIT: usize>;
struct Noise<const TAG: usize>;

type Movement = (Write<Position>, Read<Velocity>);
type Mixed = (Write<Position>, Write<Velocity>, Read<Force>, Read<Gain>);
type MovementRows<'a> = (
    &'a [LocalEntity],
    IterMut<'a, Position>,
    Iter<'a, Velocity>,
    WorldToken,
);

fn move_position(pos: &mut Position, vel: &Velocity, dt: f32) {
    pos.0 += vel.0 * dt;
    pos.1 += vel.1 * dt;
}

fn integrate(pos: &mut Position, vel: &mut Velocity, force: &Force, gain: &Gain, dt: f32) {
    vel.0 += force.0 * gain.0 * dt;
    vel.1 += force.1 * gain.0 * dt;
    move_position(pos, vel, dt);
}

fn initial(index: usize) -> (Position, Velocity) {
    (
        Position((index % 509) as f32, -((index % 223) as f32)),
        Velocity((index % 19) as f32 * 0.25, -((index % 17) as f32) * 0.5),
    )
}

fn repeat(steps: usize, mut run: impl FnMut()) -> Duration {
    let start = Instant::now();
    for _ in 0..steps {
        run();
    }
    start.elapsed()
}

fn report(
    fixture: &str,
    method: &str,
    trial: usize,
    order: &str,
    rows: usize,
    steps: usize,
    elapsed: Duration,
) {
    println!(
        "sample,{fixture},{method},{trial},{order},{rows},{steps},{},{:.3},{:.3}",
        elapsed.as_nanos(),
        elapsed.as_secs_f64() * 1e6 / steps as f64,
        elapsed.as_secs_f64() * 1e9 / (rows * steps) as f64
    );
}

fn observe_pair(
    fixture: &str,
    method: &str,
    rows: usize,
    mut direct: impl FnMut(),
    mut measured: impl FnMut(),
) {
    let steps = ROWS_PER_TRIAL / rows;
    let warmup = (steps / 8).max(1);
    repeat(warmup, &mut direct);
    repeat(warmup, &mut measured);
    println!("warmup,{fixture},{method},{warmup}");
    for trial in 1..=TRIALS {
        let (control, observed, order) = if trial % 2 == 1 {
            let control = repeat(steps, &mut direct);
            (control, repeat(steps, &mut measured), "direct-first")
        } else {
            let observed = repeat(steps, &mut measured);
            (repeat(steps, &mut direct), observed, "query-first")
        };
        report(fixture, "direct", trial, order, rows, steps, control);
        report(fixture, method, trial, order, rows, steps, observed);
    }
}

struct Group {
    handles: Vec<Entity>,
    positions: Vec<Position>,
    velocities: Vec<Velocity>,
}

fn movement_fixture(rows: usize, tables: usize) -> (World, Vec<Group>) {
    let mut world = World::try_new().unwrap();
    world.register::<Position>().unwrap();
    world.register::<Velocity>().unwrap();

    // The low six bits of the group number select actual marker components.
    // Prefix subsets created by insertion already belong to an earlier group.
    macro_rules! markers {
        ($($bit:literal),+) => {{
            $(world.register::<Marker<$bit>>().unwrap();)+
            |world: &mut World, entity, group| {
                $(
                    if group & (1 << $bit) != 0 {
                        assert!(world.insert(entity, Marker::<$bit>).unwrap().is_none());
                    }
                )+
            }
        }};
    }
    let add_markers = markers!(0, 1, 2, 3, 4, 5);
    let mut groups = Vec::with_capacity(tables);
    for group in 0..tables {
        let start = rows * group / tables;
        let end = rows * (group + 1) / tables;
        let count = end - start;
        let mut direct = Group {
            handles: Vec::with_capacity(count),
            positions: Vec::with_capacity(count),
            velocities: Vec::with_capacity(count),
        };
        for index in start..end {
            let (position, velocity) = initial(index);
            let entity = world.spawn((position, velocity)).unwrap();
            add_markers(&mut world, entity, group);
            direct.handles.push(entity);
            direct.positions.push(position);
            direct.velocities.push(velocity);
        }
        groups.push(direct);
    }
    (world, groups)
}

fn add_noise<const TAG: usize>(world: &mut World) {
    world.register::<Noise<TAG>>().unwrap();
    let (position, velocity) = initial(TAG);
    world.spawn((position, Noise::<TAG>)).unwrap();
    let empty = world.spawn((position, velocity, Noise::<TAG>)).unwrap();
    world.despawn(empty).unwrap();
}

fn verify_movement(world: &World, groups: &[Group]) -> u64 {
    let mut checksum = 0_u64;
    for group in groups {
        for (&entity, position) in group.handles.iter().zip(&group.positions) {
            assert_eq!(world.get::<Position>(entity).unwrap(), Some(position));
            checksum += u64::from(position.0.to_bits()) + u64::from(position.1.to_bits());
        }
    }
    checksum
}

fn direct_movement(groups: &mut [Group], dt: f32) {
    for group in black_box(groups) {
        for (pos, vel) in group.positions.iter_mut().zip(&group.velocities) {
            move_position(pos, vel, dt);
        }
    }
}

fn movement(rows: usize, matching: usize) {
    let (mut world, mut groups) = movement_fixture(rows, matching);
    add_noise::<0>(&mut world);
    add_noise::<1>(&mut world);
    add_noise::<2>(&mut world);
    add_noise::<3>(&mut world);
    add_noise::<4>(&mut world);
    add_noise::<5>(&mut world);
    add_noise::<6>(&mut world);
    add_noise::<7>(&mut world);
    let (registry, tables, _) = world.query_inputs();
    let ids = resolve(
        registry,
        [
            Write::<Position>::declaration(),
            Read::<Velocity>::declaration(),
        ],
    )
    .unwrap();
    assert_eq!(
        tables
            .iter()
            .filter(|table| matching_columns(table, ids).is_some())
            .count(),
        matching
    );
    assert_eq!(
        tables.iter().filter(|table| table.rows.is_empty()).count(),
        8
    );
    assert_eq!(tables.len(), matching + 16);
    assert_eq!(
        tables.iter().map(|table| table.rows.len()).sum::<usize>(),
        rows + 8
    );

    let fixture = format!("movement-{rows}-{matching}");
    println!("fixture,{fixture},{rows},{matching},8,8");
    let dt = black_box(STEP);
    observe_pair(
        &fixture,
        "public",
        rows,
        || direct_movement(&mut groups, dt),
        || {
            let count = black_box(&mut world)
                .for_each::<Movement, _>(|_, (pos, vel)| move_position(pos, vel, dt))
                .unwrap();
            assert_eq!(black_box(count), rows);
        },
    );
    println!("checksum,{fixture},{}", verify_movement(&world, &groups));
}

fn prepare_single_table_movement(world: &mut World) -> MovementRows<'_> {
    let (registry, tables, token) = world.query_inputs();
    let ids = resolve(
        registry,
        [
            Write::<Position>::declaration(),
            Read::<Velocity>::declaration(),
        ],
    )
    .unwrap();
    let table = &mut tables[0];
    let indices = matching_columns(table, ids).unwrap();
    let rows = &table.rows;
    let [positions, velocities] = borrow_columns_mut(&mut table.columns, indices);
    (
        rows,
        bind_column_mut::<Write<Position>>(positions.as_mut(), rows.len()),
        bind_column_mut::<Read<Velocity>>(velocities.as_mut(), rows.len()),
        token,
    )
}

fn separated_movement() {
    let rows = 10_000;
    let fixture = "isolated-10000-1";
    let (mut world, mut groups) = movement_fixture(rows, 1);
    assert_eq!(world.query_inputs().1.len(), 1);
    println!("fixture,{fixture},{rows},1,0,0");
    let dt = black_box(STEP);
    {
        let (identities, positions, velocities, token) = prepare_single_table_movement(&mut world);
        let positions = positions.into_slice();
        let velocities = velocities.as_slice();
        observe_pair(
            fixture,
            "prebound",
            rows,
            || direct_movement(&mut groups, dt),
            || {
                let positions = black_box(&mut *positions);
                let velocities = black_box(velocities);
                visit_rows(
                    identities,
                    positions.iter_mut().zip(velocities),
                    token,
                    |_, (pos, vel)| {
                        move_position(pos, vel, dt);
                    },
                );
            },
        );
    }
    println!("checksum,{fixture},{}", verify_movement(&world, &groups));

    // Amortize timing overhead over a batch. No visits or mutations occur.
    let mut prepare = || {
        let _bound = black_box(prepare_single_table_movement(black_box(&mut world)));
    };
    repeat(10_000, &mut prepare);
    println!("warmup,{fixture},prepare-bind,10000");
    for trial in 1..=TRIALS {
        let steps = 100_000;
        let elapsed = repeat(steps, &mut prepare);
        println!(
            "prepare-bind,{fixture},{trial},{steps},{},{:.2}",
            elapsed.as_nanos(),
            elapsed.as_secs_f64() * 1e9 / steps as f64,
        );
    }
    println!(
        "post-preparation-checksum,{fixture},{}",
        verify_movement(&world, &groups)
    );
}

fn mixed() {
    let rows = 10_000;
    let fixture = "mixed-10000-1";
    let (mut world, mut groups) = movement_fixture(rows, 1);
    let group = &mut groups[0];
    world.register::<Force>().unwrap();
    world.register::<Gain>().unwrap();
    let mut forces = Vec::with_capacity(rows);
    let mut gains = Vec::with_capacity(rows);
    for (index, &entity) in group.handles.iter().enumerate() {
        let force = Force((index % 5) as f32 * 0.125, -0.25);
        let gain = Gain(if index % 2 == 0 { 0.5 } else { 1.0 });
        world.insert(entity, force).unwrap();
        world.insert(entity, gain).unwrap();
        forces.push(force);
        gains.push(gain);
    }
    let (_, tables, _) = world.query_inputs();
    assert_eq!(tables.len(), 3);
    assert_eq!(tables.iter().filter(|t| t.rows.is_empty()).count(), 2);
    println!("fixture,{fixture},{rows},1,0,2");

    let dt = black_box(STEP);
    observe_pair(
        fixture,
        "public",
        rows,
        || {
            let inputs = black_box((&mut group.positions, &mut group.velocities, &forces, &gains));
            for ((position, velocity), (force, gain)) in inputs
                .0
                .iter_mut()
                .zip(inputs.1)
                .zip(inputs.2.iter().zip(inputs.3))
            {
                integrate(position, velocity, force, gain, dt);
            }
        },
        || {
            let count = black_box(&mut world)
                .for_each::<Mixed, _>(|_, (pos, vel, force, gain)| {
                    integrate(pos, vel, force, gain, dt)
                })
                .unwrap();
            assert_eq!(black_box(count), rows);
        },
    );
    for (&entity, velocity) in group.handles.iter().zip(&group.velocities) {
        let actual = world.get::<Velocity>(entity).unwrap().unwrap();
        assert_eq!((actual.0, actual.1), (velocity.0, velocity.1));
    }
    println!("checksum,{fixture},{}", verify_movement(&world, &groups));
}

#[test]
#[ignore = "bounded Release query observations"]
fn typed_query_observations() {
    println!("fixture-fields,name,matching_rows,matching_archetypes,nonmatching_populated,empty");
    println!("sample-fields,fixture,method,trial,order,rows,steps,total_ns,us_per_step,ns_per_row");
    println!("prepare-bind-fields,fixture,trial,steps,total_ns,ns_per_bind");
    for (rows, matching) in [
        (1_000, 1),
        (10_000, 1),
        (100_000, 1),
        (10_000, 16),
        (10_000, 64),
        (100_000, 64),
    ] {
        movement(rows, matching);
    }
    mixed();
    separated_movement();
}
