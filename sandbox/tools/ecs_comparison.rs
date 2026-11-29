//! Standalone paired observer. Launched by the commands in docs/ECS_BASELINE.md.
#![forbid(unsafe_code)]

use experiment::{
    ArchetypeWorld, Component, Components, DT, Force, InverseMass, Kernel, Kind, Position,
    Velocity, World as _,
};
use gamorama5000_ecs_experiment as experiment;
use gamorama5000_engine::ecs::{Read, World, Write};
use std::hint::black_box;
use std::time::{Duration, Instant};

fn initial(index: usize, integration: bool) -> Components {
    Components {
        position: Some(Position([(index % 509) as f32, -((index % 223) as f32)])),
        velocity: Some(Velocity([1.25, -2.0])),
        force: integration.then_some(Force([0.125, -0.25])),
        inverse_mass: integration.then_some(InverseMass(0.5)),
        ..Components::default()
    }
}

fn production_step<const INTEGRATION: bool>(world: &mut World) -> usize {
    let advance = |p: &mut Position, v: &Velocity| {
        for (position, speed) in p.0.iter_mut().zip(v.0) {
            *position += speed * DT;
        }
    };
    if INTEGRATION {
        world
            .for_each::<(
                Write<Position>,
                Write<Velocity>,
                Read<Force>,
                Read<InverseMass>,
            ), _>(|_, (p, v, f, mass)| {
                for (speed, force) in v.0.iter_mut().zip(f.0) {
                    *speed += (force * mass.0) * DT;
                }
                advance(p, v);
            })
            .unwrap()
    } else {
        world
            .for_each::<(Write<Position>, Read<Velocity>), _>(|_, (p, v)| advance(p, v))
            .unwrap()
    }
}

fn repeat(steps: usize, n: usize, mut step: impl FnMut() -> usize) -> Duration {
    let start = Instant::now();
    for _ in 0..steps {
        assert_eq!(black_box(step()), n);
    }
    start.elapsed()
}

fn compare<const INTEGRATION: bool>(n: usize) {
    let (name, kernel) = if INTEGRATION {
        ("integration", Kernel::Integration)
    } else {
        ("movement", Kernel::Movement)
    };
    let steps = 4_096_000 / n;
    for trial in 1..=5 {
        let mut engine = World::try_new().unwrap();
        engine.register::<Position>().unwrap();
        engine.register::<Velocity>().unwrap();
        engine.register::<Force>().unwrap();
        engine.register::<InverseMass>().unwrap();
        let mut prototype = ArchetypeWorld::default();
        let ids: Vec<_> = (0..n)
            .map(|i| {
                let row = initial(i, INTEGRATION);
                let p = row.position.unwrap();
                let v = row.velocity.unwrap();
                let production = if INTEGRATION {
                    engine.spawn((p, v, row.force.unwrap(), row.inverse_mass.unwrap()))
                } else {
                    engine.spawn((p, v))
                };
                (production.unwrap(), prototype.spawn(row).unwrap())
            })
            .collect();
        assert_eq!(engine.diagnostics().populated_archetypes, 1);
        for (index, &(a, b)) in ids.iter().enumerate() {
            let expected = initial(index, INTEGRATION);
            assert_eq!(
                engine.get::<Position>(a).unwrap().copied(),
                expected.position
            );
            assert_eq!(
                prototype.get(b, Kind::Position),
                expected.position.map(Component::Position)
            );
        }
        let mut scratch = Vec::new();
        let mut production = || production_step::<INTEGRATION>(black_box(&mut engine));
        let mut experimental = || black_box(&mut prototype).execute(kernel, &mut scratch).0;
        repeat(32, n, &mut production);
        repeat(32, n, &mut experimental);
        let production_first = trial % 2 != 0;
        let (public, fixed) = if production_first {
            let public = repeat(steps, n, &mut production);
            (public, repeat(steps, n, &mut experimental))
        } else {
            let fixed = repeat(steps, n, &mut experimental);
            (repeat(steps, n, &mut production), fixed)
        };
        let mut checksum = 0_u64;
        for (index, (a, b)) in ids.into_iter().enumerate() {
            let initial = initial(index, INTEGRATION);
            let (mut pos, mut vel) = (initial.position.unwrap(), initial.velocity.unwrap());
            for _ in 0..steps + 32 {
                if INTEGRATION {
                    experiment::apply_force(
                        &mut vel,
                        initial.force.unwrap(),
                        initial.inverse_mass.unwrap(),
                    );
                }
                experiment::move_position(&mut pos, vel);
            }
            assert_eq!(engine.get::<Position>(a).unwrap(), Some(&pos));
            assert_eq!(engine.get::<Velocity>(a).unwrap(), Some(&vel));
            assert_eq!(
                prototype.get(b, Kind::Position),
                Some(Component::Position(pos))
            );
            assert_eq!(
                prototype.get(b, Kind::Velocity),
                Some(Component::Velocity(vel))
            );
            checksum = checksum.wrapping_add(experiment::position_bits(pos));
        }
        assert!(scratch.is_empty());
        println!(
            "{name},{n},{trial},{steps},{production_first},{},{},{checksum}",
            public.as_nanos(),
            fixed.as_nanos()
        );
    }
}

fn main() {
    println!("kernel,entities,trial,steps,production_first,production_ns,prototype_ns,checksum");
    for n in [1_000, 10_000, 100_000] {
        compare::<false>(n);
    }
    compare::<true>(10_000);
}
