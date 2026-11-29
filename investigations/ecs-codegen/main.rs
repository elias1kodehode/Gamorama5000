//! Standalone diagnostic. Build and run using docs/ECS_CODEGEN.md.
#![forbid(unsafe_code)]

use experiment::{
    ArchetypeWorld, Component, Components, DT, Force, InverseMass, Kernel, Kind, Position,
    Velocity, World as _,
};
use gamorama5000_ecs_experiment as experiment;
use gamorama5000_engine::ecs::{Read, World, Write};
use std::hint::black_box;
use std::time::{Duration, Instant};

const WARMUP: usize = 32;
const VARIANTS: [Variant; 5] = [
    Variant::Typed,
    Variant::Prototype,
    Variant::QueryOriginal,
    Variant::QueryLocals,
    Variant::QueryWhole,
];

#[derive(Clone, Copy, Debug)]
enum Variant {
    Typed,
    Prototype,
    QueryOriginal,
    QueryLocals,
    QueryWhole,
}

fn initial(i: usize) -> (Position, Velocity, Force, InverseMass) {
    (
        Position([(i % 509) as f32, -((i % 223) as f32)]),
        Velocity([1.25, -2.0]),
        Force([0.125, -0.25]),
        InverseMass(0.5),
    )
}

fn expected(i: usize, steps: usize) -> (Position, Velocity) {
    let (mut p, mut v, force, mass) = initial(i);
    for _ in 0..steps {
        v.0[0] += (force.0[0] * mass.0) * DT;
        v.0[1] += (force.0[1] * mass.0) * DT;
        p.0[0] += v.0[0] * DT;
        p.0[1] += v.0[1] * DT;
    }
    (p, v)
}

fn advance(p: &mut Position, v: &Velocity) {
    for (position, speed) in p.0.iter_mut().zip(v.0) {
        *position += speed * DT;
    }
}

fn original(p: &mut Position, v: &mut Velocity, f: &Force, mass: &InverseMass) {
    for (speed, force) in v.0.iter_mut().zip(f.0) {
        *speed += (force * mass.0) * DT;
    }
    advance(p, v);
}

// A separate entry makes timed assembly easy to find. The context probe
// permits these step bodies to inline into their surrounding timer loops.
#[cfg_attr(inline_steps, inline(always))]
#[cfg_attr(not(inline_steps), inline(never))]
fn typed_step(
    positions: &mut [Position],
    velocities: &mut [Velocity],
    forces: &[Force],
    masses: &[InverseMass],
) -> usize {
    for ((p, v), (f, mass)) in positions
        .iter_mut()
        .zip(velocities)
        .zip(forces.iter().zip(masses))
    {
        original(p, v, f, mass);
    }
    positions.len()
}

#[cfg_attr(inline_steps, inline(always))]
#[cfg_attr(not(inline_steps), inline(never))]
fn query_step<const FORM: u8>(world: &mut World) -> usize {
    world
        .for_each::<(
            Write<Position>,
            Write<Velocity>,
            Read<Force>,
            Read<InverseMass>,
        ), _>(|_, (p, v, f, mass)| match FORM {
            0 => original(p, v, f, mass),
            1 | 2 => {
                let [x, y] = v.0;
                let next = Velocity([x + (f.0[0] * mass.0) * DT, y + (f.0[1] * mass.0) * DT]);
                if FORM == 1 {
                    advance(p, &next);
                    *v = next;
                } else {
                    *v = next;
                    advance(p, v);
                }
            }
            _ => unreachable!(),
        })
        .unwrap()
}

fn time_steps(steps: usize, n: usize, mut step: impl FnMut() -> usize) -> Duration {
    for _ in 0..WARMUP {
        assert_eq!(black_box(step()), n);
    }
    let start = Instant::now();
    for _ in 0..steps {
        assert_eq!(black_box(step()), n);
    }
    start.elapsed()
}

fn check(
    rows: impl IntoIterator<Item = (Position, Velocity)>,
    reference: &[(Position, Velocity)],
) -> (u64, u64) {
    let mut sum = (0_u64, 0_u64);
    let mut count = 0;
    for (i, (p, v)) in rows.into_iter().enumerate() {
        let (expected_p, expected_v) = reference[i];
        assert_eq!(
            p.0.map(f32::to_bits),
            expected_p.0.map(f32::to_bits),
            "position {i}"
        );
        assert_eq!(
            v.0.map(f32::to_bits),
            expected_v.0.map(f32::to_bits),
            "velocity {i}"
        );
        sum.0 = sum.0.wrapping_add(experiment::position_bits(p));
        sum.1 = sum.1.wrapping_add(experiment::position_bits(Position(v.0)));
        count += 1;
    }
    assert_eq!(count, reference.len());
    sum
}

fn typed(steps: usize, reference: &[(Position, Velocity)]) -> (Duration, (u64, u64)) {
    let n = reference.len();
    let mut positions = Vec::with_capacity(n);
    let mut velocities = Vec::with_capacity(n);
    let mut forces = Vec::with_capacity(n);
    let mut masses = Vec::with_capacity(n);
    for i in 0..n {
        let (p, v, f, m) = initial(i);
        positions.push(p);
        velocities.push(v);
        forces.push(f);
        masses.push(m);
    }
    let elapsed = time_steps(steps, n, || {
        let (p, v, f, m) = black_box((&mut positions, &mut velocities, &forces, &masses));
        typed_step(p, v, f, m)
    });
    (
        elapsed,
        check(positions.into_iter().zip(velocities), reference),
    )
}

fn prototype(steps: usize, reference: &[(Position, Velocity)]) -> (Duration, (u64, u64)) {
    let n = reference.len();
    let mut world = ArchetypeWorld::default();
    let ids: Vec<_> = (0..n)
        .map(|i| {
            let (p, v, f, m) = initial(i);
            world
                .spawn(Components {
                    position: Some(p),
                    velocity: Some(v),
                    force: Some(f),
                    inverse_mass: Some(m),
                    ..Components::default()
                })
                .unwrap()
        })
        .collect();
    let mut expired = Vec::new();
    let elapsed = time_steps(steps, n, || {
        black_box(&mut world)
            .execute(Kernel::Integration, &mut expired)
            .0
    });
    assert!(expired.is_empty());
    let rows = ids.into_iter().map(|id| {
        match (world.get(id, Kind::Position), world.get(id, Kind::Velocity)) {
            (Some(Component::Position(p)), Some(Component::Velocity(v))) => (p, v),
            _ => panic!("prototype row is incomplete"),
        }
    });
    (elapsed, check(rows, reference))
}

fn production<const FORM: u8>(
    steps: usize,
    reference: &[(Position, Velocity)],
) -> (Duration, (u64, u64)) {
    let n = reference.len();
    let mut world = World::try_new().unwrap();
    world.register::<Position>().unwrap();
    world.register::<Velocity>().unwrap();
    world.register::<Force>().unwrap();
    world.register::<InverseMass>().unwrap();
    let ids: Vec<_> = (0..n).map(|i| world.spawn(initial(i)).unwrap()).collect();
    assert_eq!(world.diagnostics().populated_archetypes, 1);
    let elapsed = time_steps(steps, n, || query_step::<FORM>(black_box(&mut world)));
    let rows = ids.into_iter().map(|id| {
        (
            *world.get::<Position>(id).unwrap().unwrap(),
            *world.get::<Velocity>(id).unwrap().unwrap(),
        )
    });
    (elapsed, check(rows, reference))
}

fn main() {
    let population = std::env::args().nth(1);
    let sizes = [1_000_usize, 10_000, 100_000];
    let selected = population.as_deref().map(|n| {
        let n = n.parse().expect("expected 1000, 10000 or 100000");
        assert!(sizes.contains(&n), "unsupported population");
        n
    });
    println!(
        "variant,entities,trial,order,warmup,steps,total_ns,position_checksum,velocity_checksum"
    );
    for n in sizes
        .into_iter()
        .filter(|&n| selected.is_none_or(|wanted| n == wanted))
    {
        let steps = 4_096_000 / n;
        let reference: Vec<_> = (0..n).map(|i| expected(i, steps + WARMUP)).collect();
        for trial in 0..VARIANTS.len() {
            for order in 0..VARIANTS.len() {
                let variant = VARIANTS[(trial + order) % VARIANTS.len()];
                let (time, (positions, velocities)) = match variant {
                    Variant::Typed => typed(steps, &reference),
                    Variant::Prototype => prototype(steps, &reference),
                    Variant::QueryOriginal => production::<0>(steps, &reference),
                    Variant::QueryLocals => production::<1>(steps, &reference),
                    Variant::QueryWhole => production::<2>(steps, &reference),
                };
                println!(
                    "{variant:?},{n},{},{},{WARMUP},{steps},{},{positions},{velocities}",
                    trial + 1,
                    order + 1,
                    time.as_nanos()
                );
            }
        }
    }
}
