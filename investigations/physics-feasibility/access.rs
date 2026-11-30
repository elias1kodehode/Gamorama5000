use std::error::Error;

use gamorama5000_engine::ecs::{Entity, EntityError, Read, World, Write};

type ProbeResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    position: [f64; 2],
    velocity: [f64; 2],
}

struct Acceleration([f64; 2]);
struct Marker;

fn world() -> ProbeResult<World> {
    let mut world = World::try_new()?;
    world.register::<Body>()?;
    world.register::<Acceleration>()?;
    world.register::<Marker>()?;
    Ok(world)
}

fn integrate(world: &mut World, dt: f64) -> ProbeResult<usize> {
    Ok(
        world.for_each::<(Write<Body>, Read<Acceleration>), _>(|_, (body, acceleration)| {
            for (velocity, amount) in body.velocity.iter_mut().zip(acceleration.0) {
                *velocity += amount * dt;
            }
            for (position, velocity) in body.position.iter_mut().zip(body.velocity) {
                *position += velocity * dt;
            }
        })?,
    )
}

fn pair_velocity(a: [f64; 2], b: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    // An equal-and-opposite velocity adjustment for equal masses. The
    // dyadic fraction is exact. This is a repeated access probe.
    let adjustment = [(b[0] - a[0]) * 0.125, (b[1] - a[1]) * 0.125];
    (
        [a[0] + adjustment[0], a[1] + adjustment[1]],
        [b[0] - adjustment[0], b[1] - adjustment[1]],
    )
}

fn update_ecs_pair(world: &mut World, [a, b]: [Entity; 2]) -> Result<bool, EntityError> {
    if a == b {
        return Ok(false);
    }
    // Establish both endpoints before either write. These two shared
    // reads can coexist. Only the Copy velocity values leave this phase.
    let (Some(a_body), Some(b_body)) = (world.get::<Body>(a)?, world.get::<Body>(b)?) else {
        return Ok(false);
    };
    let (next_a, next_b) = pair_velocity(a_body.velocity, b_body.velocity);

    // The exclusive World borrow prevents lifecycle edits between the
    // preflight and these sequential writes.
    world
        .get_mut::<Body>(a)?
        .expect("preflight found A")
        .velocity = next_a;
    world
        .get_mut::<Body>(b)?
        .expect("preflight found B")
        .velocity = next_b;
    Ok(true)
}

fn update_dense_pair(bodies: &mut [Body], pair: [usize; 2]) {
    let [a, b] = bodies
        .get_disjoint_mut(pair)
        .expect("fixture uses distinct valid indices");
    (a.velocity, b.velocity) = pair_velocity(a.velocity, b.velocity);
}

fn integrated_fixture() -> ProbeResult<(World, Entity, Entity, usize)> {
    let mut world = world()?;
    let a = world.spawn((
        Body {
            position: [0.0, 1.0],
            velocity: [2.0, 4.0],
        },
        Acceleration([0.0, -8.0]),
    ))?;
    let b = world.spawn((
        Body {
            position: [3.0, 1.0],
            velocity: [6.0, -4.0],
        },
        Acceleration([-8.0, 0.0]),
        Marker,
    ))?;
    let visits = integrate(&mut world, 0.125)?;
    Ok((world, a, b, visits))
}

#[cfg(not(test))]
pub(super) fn report() -> ProbeResult<()> {
    use std::hint::black_box;
    use std::time::Instant;

    let (mut world, a, b, visits) = integrated_fixture()?;
    println!(
        "B | typed integration visited {visits} rows | A {:?} | B {:?}",
        world.get::<Body>(a)?.unwrap(),
        world.get::<Body>(b)?.unwrap()
    );
    assert_eq!(visits, 2);
    assert!(update_ecs_pair(&mut world, [a, b])?);
    println!(
        "B | 1 ECS pair, 2 reads + 2 writes | A {:?} | B {:?}",
        world.get::<Body>(a)?.unwrap(),
        world.get::<Body>(b)?.unwrap()
    );
    let before = *world.get::<Body>(a)?.unwrap();
    world.despawn(b)?;
    let stale = update_ecs_pair(&mut world, [a, b]).unwrap_err();
    assert!(matches!(stale, EntityError::StaleOrNotLive));
    assert_eq!(world.get::<Body>(a)?, Some(&before));
    println!("B | stale second endpoint: {stale}; surviving body unchanged");

    const POPULATION: usize = 2_048;
    const MASK: usize = POPULATION - 1;
    const WARM_UP: usize = 8;
    const SWEEPS: usize = 32;
    const TRIALS: usize = 5;
    let schedule: Vec<[usize; 2]> = (0..POPULATION)
        .map(|sample| {
            // Odd multipliers permute 2^n rows. The second index differs
            // from the first by an odd amount, so no pair aliases.
            let a = (sample * 569 + 191) & MASK;
            [a, (a * 521 + 173) & MASK]
        })
        .collect();
    let cross_archetype = schedule
        .iter()
        .filter(|&&[a, b]| (a % 3 == 0) != (b % 3 == 0))
        .count();
    let initial: Vec<_> = (0..POPULATION)
        .map(|i| Body {
            position: [i as f64, 1.0],
            velocity: [(i % 17) as f64 - 8.0, (i % 19) as f64 - 9.0],
        })
        .collect();
    let velocity_sum = |bodies: &[Body]| {
        bodies.iter().fold([0.0; 2], |total, body| {
            [total[0] + body.velocity[0], total[1] + body.velocity[1]]
        })
    };
    let expected_sum = velocity_sum(&initial);
    let mut expected = initial.clone();
    for _ in 0..WARM_UP + SWEEPS {
        for &[a, b] in &schedule {
            let adjustment = [
                (expected[b].velocity[0] - expected[a].velocity[0]) / 8.0,
                (expected[b].velocity[1] - expected[a].velocity[1]) / 8.0,
            ];
            for (axis, value) in adjustment.into_iter().enumerate() {
                expected[a].velocity[axis] += value;
                expected[b].velocity[axis] -= value;
            }
        }
    }
    let expected_final_sum = velocity_sum(&expected);
    for (initial, final_value) in expected_sum.into_iter().zip(expected_final_sum) {
        assert!((initial - final_value).abs() < 1e-9);
    }
    let checksum = expected
        .iter()
        .flat_map(|body| body.velocity)
        .fold(0xcbf29ce484222325_u64, |hash, value| {
            (hash ^ value.to_bits()).wrapping_mul(0x100000001b3)
        });

    println!(
        "B | {POPULATION} bodies, 2 populated ECS archetypes, {} pairs/sweep ({cross_archetype} cross-archetype), {WARM_UP} warm-up sweeps, {SWEEPS} measured sweeps, {} pairs/trial, {TRIALS} trials/path",
        schedule.len(),
        schedule.len() * SWEEPS
    );
    println!(
        "B | expected velocity sum {expected_final_sum:?} | velocity-bit checksum {checksum:016x}"
    );
    for trial in 0..TRIALS {
        let mut world = self::world()?;
        let handles = initial
            .iter()
            .enumerate()
            .map(|(i, &body)| {
                if i % 3 == 0 {
                    world.spawn((body, Marker))
                } else {
                    world.spawn((body,))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(world.diagnostics().populated_archetypes, 2);
        let ecs_schedule: Vec<_> = schedule
            .iter()
            .map(|&[a, b]| [handles[a], handles[b]])
            .collect();
        let mut dense = initial.clone();
        let mut ecs_sweep = |repetitions| -> ProbeResult<()> {
            for _ in 0..repetitions {
                for &pair in black_box(ecs_schedule.as_slice()) {
                    assert!(update_ecs_pair(&mut world, pair)?);
                }
            }
            Ok(())
        };
        let mut dense_sweep = |repetitions| {
            for _ in 0..repetitions {
                for &pair in black_box(schedule.as_slice()) {
                    update_dense_pair(&mut dense, pair);
                }
            }
        };
        ecs_sweep(WARM_UP)?;
        dense_sweep(WARM_UP);
        let (ecs_elapsed, dense_elapsed) = if trial % 2 == 0 {
            let start = Instant::now();
            ecs_sweep(SWEEPS)?;
            let ecs = start.elapsed();
            let start = Instant::now();
            dense_sweep(SWEEPS);
            (ecs, start.elapsed())
        } else {
            let start = Instant::now();
            dense_sweep(SWEEPS);
            let dense = start.elapsed();
            let start = Instant::now();
            ecs_sweep(SWEEPS)?;
            (start.elapsed(), dense)
        };
        for ((id, dense_body), expected) in handles.iter().zip(&dense).zip(&expected) {
            let ecs = world.get::<Body>(*id)?.unwrap();
            assert_eq!(ecs.position, expected.position);
            assert_eq!(dense_body.position, expected.position);
            assert_eq!(
                ecs.velocity.map(f64::to_bits),
                expected.velocity.map(f64::to_bits)
            );
            assert_eq!(
                dense_body.velocity.map(f64::to_bits),
                expected.velocity.map(f64::to_bits)
            );
        }
        let pairs = (schedule.len() * SWEEPS) as f64;
        println!(
            "B | trial {} | {} first | ECS {:.3} ns/pair | dense {:.3} ns/pair | all body values verified",
            trial + 1,
            if trial % 2 == 0 { "ECS" } else { "dense" },
            ecs_elapsed.as_secs_f64() * 1e9 / pairs,
            dense_elapsed.as_secs_f64() * 1e9 / pairs
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_query_integrates_across_archetypes_and_two_ecs_reads_precede_writes() {
        let (mut world, a, b, visits) = integrated_fixture().unwrap();
        assert_eq!(visits, 2);
        assert_eq!(
            world.get::<Body>(a).unwrap().unwrap().position,
            [0.25, 1.375]
        );
        assert_eq!(
            world.get::<Body>(b).unwrap().unwrap().position,
            [3.625, 0.5]
        );
        let mut dense = [
            *world.get::<Body>(a).unwrap().unwrap(),
            *world.get::<Body>(b).unwrap().unwrap(),
        ];
        assert_eq!(dense[0].velocity, [2.0, 3.0]);
        assert_eq!(dense[1].velocity, [5.0, -4.0]);
        assert!(update_ecs_pair(&mut world, [a, b]).unwrap());
        update_dense_pair(&mut dense, [0, 1]);
        assert_eq!(dense[0].velocity, [2.375, 2.125]);
        assert_eq!(dense[1].velocity, [4.625, -3.125]);
        assert_eq!(world.get::<Body>(a).unwrap(), Some(&dense[0]));
        assert_eq!(world.get::<Body>(b).unwrap(), Some(&dense[1]));
    }

    #[test]
    fn stale_recycled_and_foreign_endpoints_cannot_change_the_survivor() {
        let (mut world, a, b, _) = integrated_fixture().unwrap();
        let before = *world.get::<Body>(a).unwrap().unwrap();
        let slots = world.diagnostics().allocated_slots;
        world.despawn(b).unwrap();
        assert!(matches!(
            update_ecs_pair(&mut world, [a, b]),
            Err(EntityError::StaleOrNotLive)
        ));
        let replacement = world.spawn((before,)).unwrap();
        assert_ne!(replacement, b);
        assert_eq!(world.diagnostics().allocated_slots, slots);
        assert!(matches!(
            update_ecs_pair(&mut world, [a, b]),
            Err(EntityError::StaleOrNotLive)
        ));
        assert_eq!(world.get::<Body>(replacement).unwrap(), Some(&before));
        let mut other = super::world().unwrap();
        let foreign = other.spawn((before,)).unwrap();
        assert!(matches!(
            update_ecs_pair(&mut world, [a, foreign]),
            Err(EntityError::ForeignWorld)
        ));
        assert_eq!(world.get::<Body>(a).unwrap(), Some(&before));
    }

    #[test]
    fn self_pair_and_live_entity_without_body_are_skipped() {
        let (mut world, a, _, _) = integrated_fixture().unwrap();
        let before = *world.get::<Body>(a).unwrap().unwrap();
        let other = world.spawn((Marker,)).unwrap();
        assert!(!update_ecs_pair(&mut world, [a, a]).unwrap());
        assert!(!update_ecs_pair(&mut world, [a, other]).unwrap());
        assert_eq!(world.get::<Body>(a).unwrap(), Some(&before));
    }
}
