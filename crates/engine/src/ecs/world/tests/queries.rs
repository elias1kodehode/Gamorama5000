use super::{World, assert_world_invariants};
use crate::ecs::{Entity, QueryError, Read, Write};
use std::any::type_name;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn shared_queries_visit_exact_signatures_and_supersets_from_an_immutable_world() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<u64>().unwrap();
    world.register::<bool>().unwrap();
    world.register::<i32>().unwrap();
    assert_eq!(
        world.for_each_read::<(Read<u32>,), _>(|_, _| unreachable!()),
        Ok(0)
    );

    let exact = world.spawn((1_u32, 10_u64)).unwrap();
    let superset = world.spawn((20_u64, true, 2_u32)).unwrap();
    let partial = world.spawn((3_u32,)).unwrap();
    world.spawn((30_u64,)).unwrap();
    world.spawn(()).unwrap();
    let retained = world.spawn((false, 40_u64, 4_u32, 4_i32)).unwrap();
    let other_retained = world.spawn((false, 50_u64)).unwrap();
    world.despawn(retained).unwrap();
    world.despawn(other_retained).unwrap();

    let shared = &world;
    let mut one = HashMap::new();
    assert_eq!(
        shared.for_each_read::<(Read<u32>,), _>(|id, (value,)| {
            assert!(shared.is_alive(id));
            assert_eq!(one.insert(id, *value), None);
        }),
        Ok(3)
    );
    assert_eq!(
        one,
        HashMap::from([(exact, 1), (superset, 2), (partial, 3)])
    );
    let mut both = HashMap::new();
    assert_eq!(
        shared.for_each_read::<(Read<u64>, Read<u32>), _>(|id, (b, a)| {
            assert_eq!(both.insert(id, (*a, *b)), None);
        }),
        Ok(2)
    );
    assert_eq!(both, HashMap::from([(exact, (1, 10)), (superset, (2, 20))]));
    assert_eq!(assert_world_invariants(&world), 5);
}

#[test]
fn mutable_queries_apply_writes_in_tuple_order_across_tables() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<u64>().unwrap();
    world.register::<i16>().unwrap();
    world.register::<i32>().unwrap();
    world.register::<bool>().unwrap();
    let exact = world.spawn((1_u32, 10_u64, 2_i16, 3_i32)).unwrap();
    let superset = world.spawn((2_u32, 20_u64, 3_i16, 4_i32, true)).unwrap();
    let partial = world.spawn((3_u32, 30_u64, 4_i16)).unwrap();

    assert_eq!(world.for_each::<(Write<u32>,), _>(|_, (a,)| *a += 1), Ok(3));
    assert_eq!(
        world.for_each::<(Write<u64>, Write<u32>), _>(|_, (b, a)| {
            *b += u64::from(*a);
            *a += 1;
        }),
        Ok(3)
    );
    assert_eq!(
        world.for_each::<(Read<i32>, Write<u32>, Read<i16>), _>(|_, (d, a, c)| {
            *a += (*d + i32::from(*c)) as u32;
        }),
        Ok(2)
    );
    assert_eq!(
        world.for_each::<(Write<u64>, Read<i16>, Write<u32>, Read<i32>), _>(|_, (b, c, a, d)| {
            *b += *c as u64 + u64::from(*a);
            *a += *d as u32;
        },),
        Ok(2)
    );
    for (id, a, b) in [(exact, 11, 22), (superset, 15, 37), (partial, 5, 34)] {
        assert_eq!(world.get::<u32>(id).unwrap(), Some(&a));
        assert_eq!(world.get::<u64>(id).unwrap(), Some(&b));
    }
    assert_eq!(assert_world_invariants(&world), 3);
}

#[test]
fn supports_eight_shared_or_exclusive_columns() {
    let mut world = World::try_new().unwrap();
    world.register::<i8>().unwrap();
    world.register::<i16>().unwrap();
    world.register::<i32>().unwrap();
    world.register::<i64>().unwrap();
    world.register::<u8>().unwrap();
    world.register::<u16>().unwrap();
    world.register::<u32>().unwrap();
    world.register::<u64>().unwrap();
    let id = world
        .spawn((1_i8, 2_i16, 3_i32, 4_i64, 5_u8, 6_u16, 7_u32, 8_u64))
        .unwrap();
    type Writes = (
        Write<u32>,
        Write<i16>,
        Write<i64>,
        Write<i32>,
        Write<u64>,
        Write<i8>,
        Write<u8>,
        Write<u16>,
    );
    assert_eq!(
        world.for_each::<Writes, _>(|entity, (g, b, d, c, h, a, e, f)| {
            assert_eq!(entity, id);
            *a += 1;
            *b += 2;
            *c += 3;
            *d += 4;
            *e += 5;
            *f += 6;
            *g += 7;
            *h += 8;
        }),
        Ok(1)
    );
    type Reads = (
        Read<i8>,
        Read<i16>,
        Read<i32>,
        Read<i64>,
        Read<u8>,
        Read<u16>,
        Read<u32>,
        Read<u64>,
    );
    assert_eq!(
        world.for_each_read::<Reads, _>(|entity, (a, b, c, d, e, f, g, h)| {
            assert_eq!(entity, id);
            assert_eq!(
                (*a, *b, *c, *d, *e, *f, *g, *h),
                (2, 4, 6, 8, 10, 12, 14, 16)
            );
        }),
        Ok(1)
    );
}

#[test]
fn invalid_queries_fail_before_callbacks_in_left_to_right_order() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    for populated in [false, true] {
        if populated {
            world.spawn((1_u32,)).unwrap();
        }
        assert_eq!(
            world.for_each_read::<(Read<u32>, Read<u32>, Read<i64>), _>(|_, _| unreachable!()),
            Err(QueryError::DuplicateRead(type_name::<u32>()))
        );
        assert_eq!(
            world.for_each::<(Write<u32>, Write<u32>), _>(|_, _| unreachable!()),
            Err(QueryError::DuplicateWrite(type_name::<u32>()))
        );
        assert_eq!(
            world.for_each::<(Write<u32>, Read<u32>), _>(|_, _| unreachable!()),
            Err(QueryError::ReadWriteConflict(type_name::<u32>()))
        );
        assert_eq!(
            world.for_each::<(Read<u32>, Write<u32>), _>(|_, _| unreachable!()),
            Err(QueryError::ReadWriteConflict(type_name::<u32>()))
        );
        assert_eq!(
            world.for_each_read::<(Read<i64>, Read<u32>, Read<u32>), _>(|_, _| unreachable!()),
            Err(QueryError::UnregisteredComponent(type_name::<i64>()))
        );
        assert_eq!(
            world.for_each::<(Read<u32>, Write<i64>), _>(|_, _| unreachable!()),
            Err(QueryError::UnregisteredComponent(type_name::<i64>()))
        );
    }
    assert_eq!(assert_world_invariants(&world), 1);
}

#[test]
fn membership_changes_and_reused_slots_report_current_scoped_handles() {
    fn matching(world: &World) -> HashMap<Entity, u32> {
        let mut matches = HashMap::new();
        let count = world
            .for_each_read::<(Read<u32>, Read<bool>), _>(|id, (value, _)| {
                assert!(matches.insert(id, *value).is_none());
            })
            .unwrap();
        assert_eq!(count, matches.len());
        matches
    }

    let mut world = World::try_new().unwrap();
    let mut other = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<bool>().unwrap();
    other.register::<bool>().unwrap();
    other.register::<u32>().unwrap();
    let stale = world.spawn((10_u32, true)).unwrap();
    let foreign = other.spawn((true, 100_u32)).unwrap();
    assert_eq!(stale.local(), foreign.local());
    assert_ne!(stale, foreign);
    assert_eq!(matching(&world), HashMap::from([(stale, 10)]));
    assert_eq!(matching(&other), HashMap::from([(foreign, 100)]));
    assert_eq!(world.remove::<bool>(stale).unwrap(), Some(true));
    assert!(matching(&world).is_empty());
    assert_eq!(world.insert(stale, false).unwrap(), None);
    assert_eq!(world.insert(stale, 99_u32).unwrap(), Some(10));
    assert_eq!(matching(&world), HashMap::from([(stale, 99)]));
    world.despawn(stale).unwrap();
    assert!(matching(&world).is_empty());
    let reused = world.spawn((true, 25_u32)).unwrap();
    assert_eq!(reused.local().index, stale.local().index);
    assert_ne!(reused, stale);
    world.spawn(()).unwrap();
    assert_eq!(matching(&world), HashMap::from([(reused, 25)]));
    assert_eq!(matching(&other), HashMap::from([(foreign, 100)]));
    assert_eq!(assert_world_invariants(&world), 2);
    assert_eq!(assert_world_invariants(&other), 1);
}

#[test]
fn marker_alignment_and_owning_components_survive_binding() {
    static MARKER_DROPS: AtomicUsize = AtomicUsize::new(0);
    struct Marker;
    impl Drop for Marker {
        fn drop(&mut self) {
            MARKER_DROPS.fetch_add(1, Ordering::Relaxed);
        }
    }
    #[repr(align(128))]
    struct Aligned(u32);
    let mut world = World::try_new().unwrap();
    world.register::<Marker>().unwrap();
    world.register::<Aligned>().unwrap();
    world.register::<String>().unwrap();
    let mut text = String::with_capacity(32);
    text.push_str("owned");
    let address = text.as_ptr();
    let id = world.spawn((Marker, text, Aligned(10))).unwrap();
    let second = world
        .spawn((Marker, "another".to_string(), Aligned(20)))
        .unwrap();
    assert_eq!(
        world.for_each::<(Write<Marker>, Write<String>, Read<Aligned>), _>(
            |entity, (_marker, value, alignment)| {
                assert_eq!(std::ptr::from_ref(alignment) as usize % 128, 0);
                if entity == id {
                    assert_eq!(value.as_ptr(), address);
                    assert_eq!(alignment.0, 10);
                    value.push('!');
                } else {
                    assert_eq!(entity, second);
                    assert_eq!(alignment.0, 20);
                }
            },
        ),
        Ok(2)
    );
    assert_eq!(world.get::<String>(id).unwrap().unwrap(), "owned!");
    assert_eq!(MARKER_DROPS.load(Ordering::Relaxed), 0);
    assert_eq!(assert_world_invariants(&world), 2);
    drop(world);
    assert_eq!(MARKER_DROPS.load(Ordering::Relaxed), 2);
}

#[test]
fn callback_panic_preserves_prior_writes_and_live_storage() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    let ids = [
        world.spawn((3_u32,)).unwrap(),
        world.spawn((3_u32,)).unwrap(),
    ];
    let before = ids.map(|id| world.entities.location(id).unwrap());
    let mut written = None;
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = world.for_each::<(Write<u32>,), _>(|id, (value,)| {
                *value = 100;
                written = Some(id);
                panic!("callback panic");
            });
        }))
        .is_err()
    );
    assert_eq!(ids.map(|id| world.entities.location(id).unwrap()), before);
    assert_eq!(
        world.for_each_read::<(Read<u32>,), _>(|id, (value,)| {
            assert_eq!(*value, if Some(id) == written { 100 } else { 3 });
        }),
        Ok(2)
    );
    assert_eq!(
        world.for_each::<(Write<u32>,), _>(|_, (value,)| *value += 1),
        Ok(2)
    );
    assert_eq!(assert_world_invariants(&world), 2);
}

#[test]
fn queries_leave_pending_detached_values_alone_after_destructor_panic() {
    struct Pending(Arc<AtomicUsize>);
    impl Drop for Pending {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    struct PanicOnDrop;
    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("destructor panic");
        }
    }
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<Pending>().unwrap();
    world.register::<PanicOnDrop>().unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let victim = world
        .spawn((Pending(drops.clone()), 1_u32, PanicOnDrop))
        .unwrap();
    let survivor = world.spawn((8_u32,)).unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| world.despawn(victim))).is_err());
    assert!(!world.is_alive(victim));
    assert_eq!(
        world.for_each::<(Write<u32>,), _>(|id, (value,)| {
            assert_eq!(id, survivor);
            *value += 5;
        }),
        Ok(1)
    );
    assert_eq!(
        world.for_each_read::<(Read<u32>,), _>(|_, (value,)| assert_eq!(*value, 13)),
        Ok(1)
    );
    assert_eq!(
        world.for_each_read::<(Read<Pending>,), _>(|_, _| unreachable!()),
        Ok(0)
    );
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    assert_eq!(assert_world_invariants(&world), 1);
    world.spawn(()).unwrap();
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    assert_eq!(assert_world_invariants(&world), 2);
}

#[test]
fn typed_queries_match_a_bounded_independent_world_model() {
    #[derive(Default)]
    struct Expected {
        position: Option<i32>,
        velocity: Option<i64>,
        log: Option<String>,
        marker: Option<bool>,
    }
    fn next(state: &mut u64) -> usize {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        (*state >> 32) as usize
    }

    for seed in [0x44B8_F897, 0x0024_5217_56F1] {
        let mut rng = seed;
        let mut world = World::try_new().unwrap();
        world.register::<i32>().unwrap();
        world.register::<i64>().unwrap();
        world.register::<String>().unwrap();
        world.register::<bool>().unwrap();
        let mut live: [Option<(Entity, Expected)>; 48] = std::array::from_fn(|_| None);
        let mut total_visits = [0; 3];
        for step in 0..2_048_i32 {
            let slot = &mut live[next(&mut rng) % 48];
            if let Some((id, row)) = slot {
                let id = *id;
                match next(&mut rng) % 9 {
                    0 => {
                        world.despawn(id).unwrap();
                        *slot = None;
                    }
                    1 => assert_eq!(world.insert(id, step).unwrap(), row.position.replace(step)),
                    2 => assert_eq!(world.remove::<i32>(id).unwrap(), row.position.take()),
                    3 => assert_eq!(world.insert(id, 2_i64).unwrap(), row.velocity.replace(2)),
                    4 => assert_eq!(world.remove::<i64>(id).unwrap(), row.velocity.take()),
                    5 => assert_eq!(
                        world.insert(id, String::from("step")).unwrap(),
                        row.log.replace("step".into())
                    ),
                    6 => assert_eq!(world.remove::<String>(id).unwrap(), row.log.take()),
                    7 => assert_eq!(world.insert(id, true).unwrap(), row.marker.replace(true)),
                    _ => assert_eq!(world.remove::<bool>(id).unwrap(), row.marker.take()),
                }
            } else {
                let mut row = Expected::default();
                let id = match next(&mut rng) % 4 {
                    0 => world.spawn(()),
                    1 => {
                        row.position = Some(step);
                        world.spawn((step,))
                    }
                    2 => {
                        row.position = Some(step);
                        row.velocity = Some(-1);
                        world.spawn((-1_i64, step))
                    }
                    _ => {
                        row.position = Some(step);
                        row.velocity = Some(1);
                        row.log = Some("spawn".into());
                        row.marker = Some(false);
                        world.spawn((1_i64, false, step, String::from("spawn")))
                    }
                }
                .unwrap();
                *slot = Some((id, row));
            }

            let mut visited = HashSet::new();
            let count = match step % 3 {
                0 => {
                    let mut expected = HashSet::new();
                    for (id, row) in live.iter().flatten() {
                        if let (Some(position), Some(log)) = (row.position, &row.log) {
                            expected.insert((*id, position, log.len()));
                        }
                    }
                    let mut actual = HashSet::new();
                    let count = world
                        .for_each_read::<(Read<String>, Read<i32>), _>(|id, (log, pos)| {
                            assert!(visited.insert(id));
                            assert!(actual.insert((id, *pos, log.len())));
                        })
                        .unwrap();
                    assert_eq!(actual, expected);
                    count
                }
                1 => {
                    let mut expected_ids = HashSet::new();
                    for (id, row) in live.iter_mut().flatten() {
                        if let (Some(position), Some(velocity)) = (&mut row.position, row.velocity)
                        {
                            *position += velocity as i32;
                            assert!(expected_ids.insert(*id));
                        }
                    }
                    let count = world
                        .for_each::<(Write<i32>, Read<i64>), _>(|id, (pos, vel)| {
                            assert!(visited.insert(id));
                            *pos += *vel as i32;
                        })
                        .unwrap();
                    assert_eq!(visited, expected_ids);
                    count
                }
                _ => {
                    let mut expected_ids = HashSet::new();
                    for (id, row) in live.iter_mut().flatten() {
                        if let (Some(position), Some(velocity), Some(log), Some(marked)) =
                            (&mut row.position, row.velocity, &mut row.log, row.marker)
                        {
                            *position += velocity as i32;
                            log.push(if marked { '+' } else { '-' });
                            assert!(expected_ids.insert(*id));
                        }
                    }
                    let count = world
                        .for_each::<(Read<bool>, Write<String>, Write<i32>, Read<i64>), _>(
                            |id, (mark, log, pos, vel)| {
                                assert!(visited.insert(id));
                                *pos += *vel as i32;
                                log.push(if *mark { '+' } else { '-' });
                            },
                        )
                        .unwrap();
                    assert_eq!(visited, expected_ids);
                    count
                }
            };
            assert_eq!(count, visited.len());
            total_visits[step as usize % 3] += count;
            assert_eq!(
                assert_world_invariants(&world),
                live.iter().flatten().count()
            );
            for (id, row) in live.iter().flatten() {
                assert_eq!(world.get::<i32>(*id).unwrap().copied(), row.position);
                assert_eq!(world.get::<i64>(*id).unwrap().copied(), row.velocity);
                assert_eq!(world.get::<String>(*id).unwrap(), row.log.as_ref());
                assert_eq!(world.get::<bool>(*id).unwrap().copied(), row.marker);
            }
        }
        assert!(total_visits.iter().all(|&count| count > 0));
    }
}
