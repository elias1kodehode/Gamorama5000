use super::*;

mod commands;
mod diagnostics;
mod queries;

fn assert_world_invariants(world: &World) -> usize {
    world.components.assert_invariants();
    let rows = world.archetypes.assert_invariants(&world.components);
    world.entities.assert_live_rows(&rows);
    world.detached.assert_invariants(&world.components);
    rows.len()
}

#[test]
fn whole_world_matches_a_deterministic_reference_model() {
    struct Marker;
    #[derive(Default)]
    struct Expected {
        number: Option<i32>,
        name: Option<String>,
        marked: bool,
    }
    fn next(state: &mut u64) -> u32 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (*state >> 32) as u32
    }

    for seed in [0x39A7, 0x2490_BE5C] {
        let mut rng = seed;
        let mut world = World::try_new().unwrap();
        world.register::<i32>().unwrap();
        world.register::<String>().unwrap();
        world.register::<Marker>().unwrap();
        let foreign = World::try_new().unwrap().spawn(()).unwrap();
        let mut live: [Option<(Entity, Expected)>; 48] = std::array::from_fn(|_| None);
        let mut stale = Vec::new();
        for step in 0..4_096_i32 {
            let held = &mut live[next(&mut rng) as usize % 48];
            if let Some((entity, expected)) = held {
                let entity = *entity;
                match next(&mut rng) % 8 {
                    0 => {
                        world.despawn(entity).unwrap();
                        stale.push(entity);
                        *held = None;
                    }
                    1 => {
                        assert_eq!(
                            world.insert(entity, step).unwrap(),
                            expected.number.replace(step)
                        );
                    }
                    2 => {
                        assert_eq!(world.remove::<i32>(entity).unwrap(), expected.number.take());
                    }
                    3 => {
                        let name = format!("value-{step}");
                        assert_eq!(
                            world.insert(entity, name.clone()).unwrap(),
                            expected.name.replace(name)
                        );
                    }
                    4 => {
                        assert_eq!(
                            world.remove::<String>(entity).unwrap(),
                            expected.name.take()
                        );
                    }
                    5 => {
                        if let Some(value) = world.get_mut::<i32>(entity).unwrap() {
                            *value += 1;
                        }
                        if let Some(value) = &mut expected.number {
                            *value += 1;
                        }
                    }
                    6 => {
                        if expected.marked {
                            assert!(world.remove::<Marker>(entity).unwrap().is_some());
                        } else {
                            assert!(world.insert(entity, Marker).unwrap().is_none());
                        }
                        expected.marked = !expected.marked;
                    }
                    _ => assert_eq!(world.get::<String>(entity).unwrap(), expected.name.as_ref()),
                }
            } else {
                let mut expected = Expected::default();
                let entity = match next(&mut rng) % 4 {
                    0 => world.spawn(()),
                    1 => {
                        expected.number = Some(step);
                        world.spawn((step,))
                    }
                    2 => {
                        expected.name = Some(format!("new-{step}"));
                        expected.marked = true;
                        world.spawn((Marker, expected.name.clone().unwrap()))
                    }
                    _ => {
                        expected.number = Some(step);
                        expected.name = Some(format!("new-{step}"));
                        world.spawn((expected.name.clone().unwrap(), step))
                    }
                }
                .unwrap();
                *held = Some((entity, expected));
            }
            assert!(matches!(
                world.get::<i32>(foreign),
                Err(EntityError::ForeignWorld)
            ));
            if !stale.is_empty() {
                let dead = stale[next(&mut rng) as usize % stale.len()];
                assert!(matches!(
                    world.get::<i32>(dead),
                    Err(EntityError::StaleOrNotLive)
                ));
            }
            assert_eq!(
                assert_world_invariants(&world),
                live.iter().flatten().count()
            );
            for (entity, expected) in live.iter().flatten() {
                assert_eq!(world.get::<i32>(*entity).unwrap().copied(), expected.number);
                assert_eq!(
                    world.get::<String>(*entity).unwrap(),
                    expected.name.as_ref()
                );
                assert_eq!(
                    world.get::<Marker>(*entity).unwrap().is_some(),
                    expected.marked
                );
            }
        }
        assert!(!stale.is_empty());
        assert!(stale.iter().all(|&entity| !world.is_alive(entity)));
    }
}

#[test]
fn despawn_releases_resources_and_repairs_first_middle_last_and_only_rows() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    static MARKERS: AtomicUsize = AtomicUsize::new(0);
    struct Marker;
    impl Drop for Marker {
        fn drop(&mut self) {
            MARKERS.fetch_add(1, Ordering::Relaxed);
        }
    }
    struct Owned(Arc<AtomicUsize>);
    impl Drop for Owned {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let mut total = 0;
    for (count, row) in [(3, 0), (3, 1), (3, 2), (1, 0)] {
        let mut world = World::try_new().unwrap();
        world.register::<u32>().unwrap();
        world.register::<Marker>().unwrap();
        world.register::<Owned>().unwrap();
        let entities: Vec<_> = (0..count)
            .map(|i| {
                world
                    .spawn((i as u32, Marker, Owned(drops.clone())))
                    .unwrap()
            })
            .collect();
        let entity = entities[row];
        world.despawn(entity).unwrap();
        assert!(!world.is_alive(entity));
        assert!(matches!(
            world.despawn(entity),
            Err(EntityError::StaleOrNotLive)
        ));
        assert!(matches!(
            world.get::<u32>(entity),
            Err(EntityError::StaleOrNotLive)
        ));
        assert_eq!(drops.load(Ordering::Relaxed), total + 1);
        assert_eq!(MARKERS.load(Ordering::Relaxed), total + 1);
        for (i, &survivor) in entities.iter().enumerate().filter(|(i, _)| *i != row) {
            assert_eq!(world.get::<u32>(survivor).unwrap(), Some(&(i as u32)));
        }
        let reused = world.spawn(()).unwrap();
        assert_eq!(reused.local().index, entity.local().index);
        assert_ne!(reused, entity);
        assert!(!world.is_alive(entity));
        world.despawn(reused).unwrap();
        drop(world);
        total += count;
        assert_eq!(drops.load(Ordering::Relaxed), total);
        assert_eq!(MARKERS.load(Ordering::Relaxed), total);
    }
}

#[test]
fn scratch_reservation_failure_preserves_live_rows_and_owned_values() {
    let mut world = World::try_new().unwrap();
    world.register::<String>().unwrap();
    let entity = world.spawn((String::from("keep this"),)).unwrap();
    let next = world.spawn((String::from("also live"),)).unwrap();
    let first_location = world.entities.location(entity).unwrap();
    let first_buffer = world.get::<String>(entity).unwrap().unwrap().as_ptr();
    assert!(matches!(
        world.despawn_with_capacity(entity, usize::MAX),
        Err(EntityError::ReservationFailed(_))
    ));
    assert_eq!(world.entities.location(entity).unwrap(), first_location);
    assert_eq!(
        world.get::<String>(entity).unwrap().unwrap().as_ptr(),
        first_buffer
    );
    assert_eq!(world.get::<String>(next).unwrap().unwrap(), "also live");
    world.despawn(entity).unwrap();
    assert_eq!(world.get::<String>(next).unwrap().unwrap(), "also live");
}

#[test]
fn a_destructor_panic_leaves_survivors_aligned_and_pending_values_owned() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Owned(Arc<AtomicUsize>);
    impl Drop for Owned {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    struct Bomb(bool, Arc<AtomicUsize>);
    impl Drop for Bomb {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::Relaxed);
            assert!(!self.0, "deliberate destructor panic");
        }
    }

    for spawn_again in [true, false] {
        let owned = Arc::new(AtomicUsize::new(0));
        let bombs = Arc::new(AtomicUsize::new(0));
        let mut world = World::try_new().unwrap();
        // Reverse registry order drops Bomb before Owned.
        world.register::<Owned>().unwrap();
        world.register::<Bomb>().unwrap();
        world.register::<u32>().unwrap();
        let entities = [10_u32, 20, 30].map(|value| {
            world
                .spawn((
                    Owned(owned.clone()),
                    Bomb(value == 20, bombs.clone()),
                    value,
                ))
                .unwrap()
        });
        let doomed = entities[1];
        assert!(catch_unwind(AssertUnwindSafe(|| world.despawn(doomed).unwrap())).is_err());
        assert!(!world.is_alive(doomed));
        assert_eq!(world.get::<u32>(entities[0]).unwrap(), Some(&10));
        assert_eq!(world.get::<u32>(entities[2]).unwrap(), Some(&30));
        assert_eq!(bombs.load(Ordering::Relaxed), 1);
        assert_eq!(owned.load(Ordering::Relaxed), 0);
        assert_eq!(assert_world_invariants(&world), 2);
        if spawn_again {
            let replacement = world.spawn(()).unwrap();
            assert_eq!(replacement.local().index, doomed.local().index);
            assert_ne!(replacement, doomed);
            assert_eq!(owned.load(Ordering::Relaxed), 1);
        }
        drop(world);
        assert_eq!(bombs.load(Ordering::Relaxed), 3);
        assert_eq!(owned.load(Ordering::Relaxed), 3);
    }
}

#[test]
fn supports_eight_component_tuples() {
    let mut world = World::try_new().unwrap();
    world.register::<u8>().unwrap();
    world.register::<u16>().unwrap();
    world.register::<u32>().unwrap();
    world.register::<u64>().unwrap();
    world.register::<i8>().unwrap();
    world.register::<i16>().unwrap();
    world.register::<i32>().unwrap();
    world.register::<i64>().unwrap();
    let entity = world
        .spawn((1_u8, 2_u16, 3_u32, 4_u64, 5_i8, 6_i16, 7_i32, 8_i64))
        .unwrap();
    assert_eq!(world.get::<u8>(entity).unwrap(), Some(&1));
    assert_eq!(world.get::<i64>(entity).unwrap(), Some(&8));
}

#[test]
fn migrations_repair_first_middle_last_and_only_rows() {
    struct Marker;
    for (count, row) in [(3, 0), (3, 1), (3, 2), (1, 0)] {
        let mut world = World::try_new().unwrap();
        world.register::<u32>().unwrap();
        world.register::<Marker>().unwrap();
        let entities: Vec<_> = (0..count)
            .map(|i| world.spawn((i as u32,)).unwrap())
            .collect();
        let entity = entities[row];
        for _ in 0..3 {
            assert!(world.insert(entity, Marker).unwrap().is_none());
            assert!(world.get::<Marker>(entity).unwrap().is_some());
            assert!(world.remove::<Marker>(entity).unwrap().is_some());
            assert!(world.remove::<Marker>(entity).unwrap().is_none());
            for (index, &handle) in entities.iter().enumerate() {
                assert!(world.is_alive(handle));
                assert_eq!(world.get::<u32>(handle).unwrap(), Some(&(index as u32)));
            }
        }
        let empty = world.spawn(()).unwrap();
        world.insert(empty, Marker).unwrap();
        world.remove::<Marker>(empty).unwrap();
        assert!(world.is_alive(empty));
        assert!(world.get::<Marker>(empty).unwrap().is_none());
    }
}

#[test]
fn migration_and_replacement_preserve_owned_values_and_large_payloads() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Owned(String, Arc<AtomicUsize>);
    impl Drop for Owned {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::Relaxed);
        }
    }
    struct Large([u8; 1024]);
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::try_new().unwrap();
    world.register::<Owned>().unwrap();
    world.register::<Large>().unwrap();
    let owned = Owned("original".into(), drops.clone());
    let original_buffer = owned.0.as_ptr();
    let entity = world.spawn((owned,)).unwrap();
    let failure = world.insert_with_capacity(entity, Large([8; 1024]), usize::MAX);
    assert!(matches!(failure, Err(EntityError::ReservationFailed(_))));
    assert!(world.get::<Large>(entity).unwrap().is_none());
    assert_eq!(
        world.get::<Owned>(entity).unwrap().unwrap().0.as_ptr(),
        original_buffer
    );

    world.insert(entity, Large([9; 1024])).unwrap();
    assert_eq!(
        world.get::<Owned>(entity).unwrap().unwrap().0.as_ptr(),
        original_buffer
    );
    let location = world.entities.location(entity).unwrap();
    let old = world
        .insert(entity, Owned("replacement".into(), drops.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(world.entities.location(entity).unwrap(), location);
    assert_eq!(old.0.as_ptr(), original_buffer);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    drop(old);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    assert_eq!(world.remove::<Large>(entity).unwrap().unwrap().0, [9; 1024]);
    assert_eq!(
        &world.get::<Owned>(entity).unwrap().unwrap().0,
        "replacement"
    );
    let value = world.remove::<Owned>(entity).unwrap().unwrap();
    drop(world);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(value);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
}

#[test]
fn public_worlds_have_distinct_identity_and_reject_foreign_handles() {
    let mut first = World::try_new().unwrap();
    let mut second = World::try_new().unwrap();
    let a = first.spawn(()).unwrap();
    let b = second.spawn(()).unwrap();

    assert_ne!(a, b);
    assert!(matches!(
        first.entities.location(b),
        Err(EntityError::ForeignWorld)
    ));
    assert!(matches!(
        second.entities.location(a),
        Err(EntityError::ForeignWorld)
    ));
    drop(first);
    let mut third = World::try_new().unwrap();
    let c = third.spawn(()).unwrap();
    assert_ne!(a, c);
    assert_ne!(b, c);
}

#[test]
fn moving_a_world_preserves_its_identity() {
    let mut world = World::try_new().unwrap();
    let entity = world.spawn(()).unwrap();
    let moved = Box::new(world);
    assert!(moved.is_alive(entity));
}

#[test]
fn registration_is_owned_by_each_world() {
    let mut first = World::try_new().unwrap();
    let mut second = World::try_new().unwrap();
    first.register::<String>().unwrap();
    first.register::<String>().unwrap();
    assert_eq!(first.components.registered_count(), 1);
    assert_eq!(second.components.registered_count(), 0);
    second.register::<String>().unwrap();
    second.register::<u32>().unwrap();
    assert_eq!(first.components.registered_count(), 1);
    assert_eq!(second.components.registered_count(), 2);
}

#[test]
fn bundles_use_sorted_signatures_and_preserve_values() {
    struct Name(String);
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<Name>().unwrap();
    let empty = world.spawn(()).unwrap();
    let first = world.spawn((Name("first".into()), 12_u32)).unwrap();
    let second = world.spawn((3_u32, Name("second".into()))).unwrap();
    assert_eq!(
        world.entities.location(first).unwrap().table,
        world.entities.location(second).unwrap().table
    );
    assert!(world.is_alive(empty));
    assert!(world.get::<u32>(empty).unwrap().is_none());
    assert!(world.get_mut::<u32>(empty).unwrap().is_none());
    assert!(matches!(
        world.get::<u8>(empty),
        Err(EntityError::UnregisteredComponent(_))
    ));
    world.get_mut::<Name>(first).unwrap().unwrap().0.push('!');
    assert_eq!(&world.get::<Name>(first).unwrap().unwrap().0, "first!");
    assert_eq!(world.get::<u32>(second).unwrap(), Some(&3));
    let foreign = World::try_new().unwrap().spawn(()).unwrap();
    assert!(matches!(
        world.get::<u32>(foreign),
        Err(EntityError::ForeignWorld)
    ));
}

#[test]
fn spawn_errors_do_not_consume_a_slot_or_change_live_rows() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    let first = world.spawn((5_u32,)).unwrap();
    assert!(matches!(
        world.spawn((1_u32, 2_u32)),
        Err(EntityError::DuplicateComponent(_))
    ));
    assert!(matches!(
        world.spawn((1_u32, 9_u64)),
        Err(EntityError::UnregisteredComponent(_))
    ));
    assert!(matches!(
        world.spawn_with_capacity((6_u32,), usize::MAX),
        Err(EntityError::ReservationFailed(_))
    ));
    assert_eq!(world.get::<u32>(first).unwrap(), Some(&5));
    let second = world.spawn((7_u32,)).unwrap();
    assert_eq!(world.entities.location(second).unwrap().row, 1);
}
