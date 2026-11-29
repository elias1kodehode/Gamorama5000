use std::hint::black_box;
use std::time::{Duration, Instant};

use super::*;

struct Marker;
struct Large([u8; 1_024]);

fn migrate_twice(world: &mut World, handles: &[Entity]) -> Duration {
    let start = Instant::now();
    for &entity in handles {
        world.insert(entity, Marker).unwrap();
    }
    for &entity in handles {
        black_box(world.remove::<Marker>(entity).unwrap());
    }
    start.elapsed()
}

#[test]
#[ignore = "run explicitly in Release for bounded observations"]
fn storage_observations() {
    const COUNT: usize = 4_000;
    const REMAIN: usize = 200;
    const RETIRE: usize = COUNT - REMAIN;

    println!("One warm-up plus three trials, {COUNT} entities, {REMAIN} survive contraction");
    println!(
        "World {} bytes, Entity {} bytes",
        size_of::<World>(),
        size_of::<Entity>()
    );
    println!("Times recorded as ns per operation. Migration includes both membership directions.");
    for trial in 0..4 {
        let mut world = World::try_new().unwrap();
        world.register::<u64>().unwrap();
        world.register::<Marker>().unwrap();
        let mut handles = Vec::with_capacity(COUNT);
        let start = Instant::now();
        for value in 0..COUNT {
            handles.push(world.spawn((black_box(value as u64),)).unwrap());
        }
        let cold_spawn = start.elapsed();

        let start = Instant::now();
        let checksum = handles
            .iter()
            .map(|&entity| *black_box(world.get::<u64>(black_box(entity)).unwrap().unwrap()))
            .sum::<u64>();
        let point = start.elapsed();
        assert_eq!(checksum, (0..COUNT as u64).sum::<u64>());

        let start = Instant::now();
        let replaced = handles
            .iter()
            .map(|&entity| black_box(world.insert(black_box(entity), 1_u64).unwrap().unwrap()))
            .sum::<u64>();
        let replace = start.elapsed();
        assert_eq!(replaced, checksum);

        migrate_twice(&mut world, &handles);
        let small = migrate_twice(&mut world, &handles);
        assert!(
            handles
                .iter()
                .all(|&entity| world.get::<u64>(entity).unwrap() == Some(&1))
        );
        let mut large_world = World::try_new().unwrap();
        large_world.register::<u64>().unwrap();
        large_world.register::<Marker>().unwrap();
        large_world.register::<Large>().unwrap();
        let large_handles: Vec<_> = (0..COUNT)
            .map(|i| {
                large_world
                    .spawn((i as u64, Large([i as u8; 1_024])))
                    .unwrap()
            })
            .collect();
        migrate_twice(&mut large_world, &large_handles);
        let large = migrate_twice(&mut large_world, &large_handles);
        for (i, &entity) in large_handles.iter().enumerate() {
            assert_eq!(
                large_world.get::<Large>(entity).unwrap().unwrap().0,
                [i as u8; 1_024]
            );
        }

        // Warm the scratch column and free-list capacity outside timing.
        for &entity in &handles[..RETIRE] {
            world.despawn(entity).unwrap();
        }
        for entity in &mut handles[..RETIRE] {
            *entity = world.spawn((1_u64,)).unwrap();
        }
        let reserved_before = world.archetypes.retained_row_bytes();
        let start = Instant::now();
        for &entity in &handles[..RETIRE] {
            world.despawn(entity).unwrap();
        }
        let despawn = start.elapsed();
        let reserved_after = world.archetypes.retained_row_bytes();
        assert_eq!(reserved_before, reserved_after);
        assert!(
            handles[..RETIRE]
                .iter()
                .all(|&entity| !world.is_alive(entity))
        );
        assert_eq!(
            world.archetypes.assert_invariants(&world.components).len(),
            REMAIN
        );

        let start = Instant::now();
        for entity in &mut handles[..RETIRE] {
            *entity = world.spawn((1_u64,)).unwrap();
        }
        let reuse_spawn = start.elapsed();
        assert_eq!(
            world.archetypes.assert_invariants(&world.components).len(),
            COUNT
        );
        if trial > 0 {
            let ns_per =
                |time: Duration, operations: usize| time.as_secs_f64() * 1e9 / operations as f64;
            println!(
                "trial={trial} cold_spawn={:.1} reuse_spawn={:.1} point={:.1} replace={:.1} small_migrate={:.1} large_migrate={:.1} despawn={:.1}",
                ns_per(cold_spawn, COUNT),
                ns_per(reuse_spawn, RETIRE),
                ns_per(point, COUNT),
                ns_per(replace, COUNT),
                ns_per(small, 2 * COUNT),
                ns_per(large, 2 * COUNT),
                ns_per(despawn, RETIRE)
            );
            println!(
                "row_reserved_before={reserved_before} row_reserved_after={reserved_after} detached_component_reserved={} large_row_reserved={} checksum={checksum}",
                world.detached.retained_component_bytes(),
                large_world.archetypes.retained_row_bytes()
            );
        }
    }
}
