use super::{World, assert_world_invariants};
use crate::ecs::{
    CommandBuffer, CommandOutcome, EntityError, InsertEffect, Read, RemoveEffect, Write,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn flush_classifies_all_successes_and_reuses_the_empty_queue() {
    use CommandOutcome::*;
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<String>().unwrap();
    let mut commands = CommandBuffer::new();
    assert!(commands.flush(&mut world).unwrap().outcomes.is_empty());
    commands.spawn(()).unwrap();
    commands.spawn((String::from("heap"), 7_u32)).unwrap();
    let report = commands.flush(&mut world).unwrap();
    let [Spawn(Ok(empty)), Spawn(Ok(populated))] = report.outcomes.as_slice() else {
        panic!("unexpected spawn outcomes");
    };
    assert!(world.is_alive(*empty));
    assert_eq!(world.get::<String>(*populated).unwrap().unwrap(), "heap");
    commands.insert(*empty, 10_u32).unwrap();
    commands.insert(*populated, 11_u32).unwrap();
    commands.remove::<String>(*empty).unwrap();
    commands.remove::<String>(*populated).unwrap();
    commands.despawn(*populated).unwrap();
    assert!(matches!(
        commands.flush(&mut world).unwrap().outcomes.as_slice(),
        [
            Insert { entity: a, result: Ok(InsertEffect::Inserted) },
            Insert { entity: b, result: Ok(InsertEffect::Replaced) },
            Remove { entity: c, result: Ok(RemoveEffect::Absent) },
            Remove { entity: d, result: Ok(RemoveEffect::Removed) },
            Despawn { entity: e, result: Ok(()) },
        ] if a == empty && b == populated && c == empty && d == populated && e == populated
    ));
    assert!(commands.is_empty());
    assert!(!world.is_alive(*populated));
    assert_eq!(world.get::<u32>(*empty).unwrap(), Some(&10));
    assert_eq!(assert_world_invariants(&world), 1);
}

#[test]
fn errors_are_reported_in_fifo_order_and_do_not_stop_execution() {
    use CommandOutcome::*;
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    let original = world.spawn((1_u32,)).unwrap();
    let foreign = World::try_new().unwrap().spawn(()).unwrap();
    let mut commands = CommandBuffer::new();
    commands.despawn(original).unwrap();
    commands.insert(original, 2_u32).unwrap();
    commands.spawn((3_u32,)).unwrap();
    commands.remove::<u32>(original).unwrap();
    commands.despawn(foreign).unwrap();
    commands.spawn((2_u32, 3_u32)).unwrap();
    commands.spawn((false,)).unwrap();
    commands.spawn(()).unwrap();
    let report = commands.flush(&mut world).unwrap();
    let [
        Despawn {
            entity: a,
            result: Ok(()),
        },
        Insert {
            entity: b,
            result: Err(EntityError::StaleOrNotLive),
        },
        Spawn(Ok(reused)),
        Remove {
            entity: c,
            result: Err(EntityError::StaleOrNotLive),
        },
        Despawn {
            entity: d,
            result: Err(EntityError::ForeignWorld),
        },
        Spawn(Err(EntityError::DuplicateComponent("u32"))),
        Spawn(Err(EntityError::UnregisteredComponent("bool"))),
        Spawn(Ok(empty)),
    ] = report.outcomes.as_slice()
    else {
        panic!("unexpected outcomes: {report:?}");
    };
    assert_eq!((*a, *b, *c, *d), (original, original, original, foreign));
    assert_eq!(original.local().index, reused.local().index);
    assert_ne!(original, *reused);
    assert_eq!(world.get::<u32>(*reused).unwrap(), Some(&3));
    assert_eq!(world.get::<u32>(*empty).unwrap(), None);
    assert_eq!(assert_world_invariants(&world), 2);
}

struct Owned {
    text: String,
    drops: Arc<AtomicUsize>,
}

impl Drop for Owned {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn deferred_failures_replacements_and_removals_drop_exactly_once() {
    static MARKERS: AtomicUsize = AtomicUsize::new(0);
    struct Marker;
    impl Drop for Marker {
        fn drop(&mut self) {
            MARKERS.fetch_add(1, Ordering::Relaxed);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let owned = |text: &str| Owned {
        text: text.into(),
        drops: drops.clone(),
    };
    let mut world = World::try_new().unwrap();
    world.register::<Marker>().unwrap();
    let mut commands = CommandBuffer::new();
    commands.spawn((owned("reject during execution"),)).unwrap();
    assert!(matches!(
        commands.flush(&mut world).unwrap().outcomes.as_slice(),
        [CommandOutcome::Spawn(Err(
            EntityError::UnregisteredComponent(_)
        ))]
    ));
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    world.register::<Owned>().unwrap();
    let entity = world.spawn((owned("old"), Marker)).unwrap();
    let new = owned("replacement");
    let address = new.text.as_ptr();
    commands.insert(entity, new).unwrap();
    commands.flush(&mut world).unwrap();
    assert_eq!(
        world.get::<Owned>(entity).unwrap().unwrap().text.as_ptr(),
        address
    );
    assert_eq!(drops.load(Ordering::Relaxed), 2);
    commands.remove::<Owned>(entity).unwrap();
    commands.remove::<Marker>(entity).unwrap();
    commands.flush(&mut world).unwrap();
    assert_eq!(drops.load(Ordering::Relaxed), 3);
    assert_eq!(MARKERS.load(Ordering::Relaxed), 1);
    drop(world);
    assert_eq!(drops.load(Ordering::Relaxed), 3);
    assert_eq!(MARKERS.load(Ordering::Relaxed), 1);
}

struct Bomb(bool);

impl Drop for Bomb {
    fn drop(&mut self) {
        assert!(!self.0, "intentional command destructor panic");
    }
}

#[test]
fn despawn_panic_preserves_the_fifo_suffix_and_world_pending_cleanup() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<Owned>().unwrap();
    world.register::<Bomb>().unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let victim = world
        .spawn((
            Owned {
                text: "pending".into(),
                drops: drops.clone(),
            },
            Bomb(true),
        ))
        .unwrap();
    let survivor = world.spawn(()).unwrap();
    let mut commands = CommandBuffer::new();
    commands.insert(survivor, 1_u32).unwrap();
    commands.despawn(victim).unwrap();
    commands.insert(survivor, 2_u32).unwrap();
    commands.remove::<u32>(survivor).unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| commands.flush(&mut world))).is_err());
    assert!(!world.is_alive(victim));
    assert_eq!(world.get::<u32>(survivor).unwrap(), Some(&1));
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    assert_eq!(commands.len(), 2);
    assert_eq!(assert_world_invariants(&world), 1);
    assert!(matches!(
        commands.flush(&mut world).unwrap().outcomes.as_slice(),
        [
            CommandOutcome::Insert {
                result: Ok(InsertEffect::Replaced),
                ..
            },
            CommandOutcome::Remove {
                result: Ok(RemoveEffect::Removed),
                ..
            },
        ]
    ));
    assert_eq!(world.get::<u32>(survivor).unwrap(), None);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    assert_eq!(assert_world_invariants(&world), 1);
}

#[test]
fn discarded_value_panic_occurs_after_replacement_or_removal_commits() {
    for replace in [false, true] {
        let mut world = World::try_new().unwrap();
        world.register::<Bomb>().unwrap();
        let entity = world.spawn((Bomb(true),)).unwrap();
        let mut commands = CommandBuffer::new();
        if replace {
            commands.insert(entity, Bomb(false)).unwrap();
        } else {
            commands.remove::<Bomb>(entity).unwrap();
        }
        commands.spawn(()).unwrap();
        assert!(catch_unwind(AssertUnwindSafe(|| commands.flush(&mut world))).is_err());
        assert_eq!(
            world.get::<Bomb>(entity).unwrap().map(|bomb| bomb.0),
            replace.then_some(false)
        );
        assert_eq!(assert_world_invariants(&world), 1);
        assert_eq!(commands.len(), 1);
        assert!(matches!(
            commands.flush(&mut world).unwrap().outcomes.as_slice(),
            [CommandOutcome::Spawn(Ok(_))]
        ));
        assert_eq!(assert_world_invariants(&world), 2);
    }
}

#[test]
fn shared_and_mixed_queries_observe_structural_changes_only_after_flush() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    world.register::<bool>().unwrap();
    let dead = world.spawn((0_u32,)).unwrap();
    let moved = world.spawn((1_u32, true)).unwrap();
    let mut commands = CommandBuffer::new();
    assert_eq!(
        world
            .for_each_read::<(Read<u32>,), _>(|id, (value,)| {
                if *value == 0 {
                    commands.despawn(id).unwrap();
                    commands.spawn((12_u32,)).unwrap();
                }
                assert!(world.is_alive(id));
            })
            .unwrap(),
        2
    );
    assert_eq!(
        world
            .for_each::<(Write<u32>, Read<bool>), _>(|id, (value, flag)| {
                assert!(*flag);
                *value += 1;
                commands.remove::<bool>(id).unwrap();
            })
            .unwrap(),
        1
    );
    assert_eq!(
        world.for_each_read::<(Read<bool>,), _>(|_, _| {}).unwrap(),
        1
    );
    assert!(world.is_alive(dead));
    let report = commands.flush(&mut world).unwrap();
    let CommandOutcome::Spawn(Ok(reused)) = report.outcomes[1] else {
        panic!("expected spawn to succeed");
    };
    assert_eq!(reused.local().index, dead.local().index);
    assert_ne!(reused, dead);
    assert_eq!(
        world.for_each_read::<(Read<bool>,), _>(|_, _| {}).unwrap(),
        0
    );
    let mut visited = std::collections::HashMap::new();
    assert_eq!(
        world
            .for_each_read::<(Read<u32>,), _>(|id, (value,)| {
                assert!(visited.insert(id, *value).is_none());
            })
            .unwrap(),
        2
    );
    assert_eq!(
        visited,
        std::collections::HashMap::from([(moved, 2), (reused, 12)])
    );
    assert_eq!(assert_world_invariants(&world), 2);
}

#[test]
fn buffered_trace_matches_sequential_world_operations() {
    use CommandOutcome::*;
    let mut buffered = World::try_new().unwrap();
    let mut direct = World::try_new().unwrap();
    for world in [&mut buffered, &mut direct] {
        world.register::<i32>().unwrap();
        world.register::<String>().unwrap();
    }
    let mut commands = CommandBuffer::new();
    let mut pairs = Vec::new();
    for step in 0..96_i32 {
        commands.spawn((step,)).unwrap();
        let direct_id = direct.spawn((step,)).unwrap();
        let report = commands.flush(&mut buffered).unwrap();
        let Spawn(Ok(buffered_id)) = report.outcomes[0] else {
            panic!("spawn failed")
        };
        pairs.push((buffered_id, direct_id));
        let (target, original) = pairs[(step as usize * 17) % pairs.len()];
        let text = format!("step-{step}");
        commands.insert(target, text.clone()).unwrap();
        commands.insert(target, step + 1).unwrap();
        if step % 2 == 0 {
            commands.remove::<String>(target).unwrap();
        }
        if step % 3 == 0 {
            commands.despawn(target).unwrap();
            commands.insert(target, step).unwrap();
        }
        let report = commands.flush(&mut buffered).unwrap();
        let mut outcomes = report.outcomes.into_iter();
        let inserted = direct.insert(original, text);
        let replaced = direct.insert(original, step + 1);
        for result in [
            inserted.map(|old| old.is_some()),
            replaced.map(|old| old.is_some()),
        ] {
            let outcome = outcomes.next().unwrap();
            assert!(
                matches!(outcome,
                    Insert { entity, result: Ok(effect) }
                        if entity == target && result.as_ref().is_ok_and(|old| *old == (effect == InsertEffect::Replaced))
                ) || matches!(outcome, Insert { entity, result: Err(EntityError::StaleOrNotLive) }
                if entity == target && matches!(result, Err(EntityError::StaleOrNotLive)))
            );
        }
        if step % 2 == 0 {
            match (outcomes.next().unwrap(), direct.remove::<String>(original)) {
                (
                    Remove {
                        entity,
                        result: Ok(effect),
                    },
                    Ok(old),
                ) => {
                    assert_eq!(entity, target);
                    assert_eq!(effect == RemoveEffect::Removed, old.is_some());
                }
                (
                    Remove {
                        entity,
                        result: Err(EntityError::StaleOrNotLive),
                    },
                    Err(EntityError::StaleOrNotLive),
                ) => assert_eq!(entity, target),
                other => panic!("removal differs: {other:?}"),
            }
        }
        if step % 3 == 0 {
            assert!(
                matches!((outcomes.next().unwrap(), direct.despawn(original)),
                    (Despawn { entity, result: Ok(()) }, Ok(())) |
                    (Despawn { entity, result: Err(EntityError::StaleOrNotLive) }, Err(EntityError::StaleOrNotLive))
                        if entity == target
                )
            );
            assert!(matches!(
                direct.insert(original, step),
                Err(EntityError::StaleOrNotLive)
            ));
            assert!(matches!(outcomes.next().unwrap(),
                Insert { entity, result: Err(EntityError::StaleOrNotLive) } if entity == target));
        }
        assert!(outcomes.next().is_none());
        assert_eq!(
            assert_world_invariants(&buffered),
            assert_world_invariants(&direct)
        );
        for &(a, b) in &pairs {
            assert_eq!(buffered.is_alive(a), direct.is_alive(b));
            if buffered.is_alive(a) {
                assert_eq!(
                    buffered.get::<i32>(a).unwrap(),
                    direct.get::<i32>(b).unwrap()
                );
                assert_eq!(
                    buffered.get::<String>(a).unwrap(),
                    direct.get::<String>(b).unwrap()
                );
            }
        }
    }
}
