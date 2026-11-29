use super::*;
use std::collections::HashSet;
use std::mem::{align_of, size_of};

const START: Location = Location { table: 1, row: 2 };
const MOVED: Location = Location { table: 5, row: 8 };

fn allocator() -> EntityAllocator {
    EntityAllocator::new(WorldToken::new(1).unwrap())
}

fn allocate(allocator: &mut EntityAllocator, location: Location) -> Entity {
    allocator.prepare_allocate().unwrap().commit(location)
}

#[test]
fn live_slots_can_relocate_and_reuse_with_a_new_generation() {
    let mut allocator = allocator();
    let first = allocate(&mut allocator, START);
    let other = allocate(&mut allocator, MOVED);
    assert_eq!(
        first.local,
        LocalEntity {
            index: 0,
            generation: 0
        }
    );
    assert_eq!(
        other.local,
        LocalEntity {
            index: 1,
            generation: 0
        }
    );
    assert_eq!(allocator.live, 2);
    assert_eq!(allocator.location(first).unwrap(), START);
    assert_eq!(allocator.set_location(first, MOVED).unwrap(), START);
    assert_eq!(allocator.location(first).unwrap(), MOVED);

    let release = allocator.prepare_release(first).unwrap();
    assert_eq!(release.location(), MOVED);
    release.commit();
    assert_eq!(allocator.free, [0]);
    assert_eq!(allocator.live, 1);
    assert!(matches!(
        allocator.prepare_release(first),
        Err(EntityError::StaleOrNotLive)
    ));
    let vacant = Entity {
        local: LocalEntity {
            generation: 1,
            ..first.local
        },
        ..first
    };
    assert!(matches!(
        allocator.location(vacant),
        Err(EntityError::StaleOrNotLive)
    ));
    let reused = allocate(&mut allocator, START);
    assert_eq!(reused, vacant);
    assert!(allocator.free.is_empty());
    assert!(matches!(
        allocator.location(first),
        Err(EntityError::StaleOrNotLive)
    ));
    assert_eq!(allocator.location(other).unwrap(), MOVED);
}

#[test]
fn bad_index_and_foreign_token_are_rejected_before_mutation() {
    let mut allocator = allocator();
    let entity = allocate(&mut allocator, START);
    let invalid = Entity {
        local: LocalEntity {
            index: 1,
            ..entity.local
        },
        ..entity
    };
    let foreign = Entity {
        world: WorldToken::new(2).unwrap(),
        ..entity
    };
    assert!(matches!(
        allocator.location(invalid),
        Err(EntityError::InvalidIndex)
    ));
    assert!(matches!(
        allocator.prepare_release(invalid),
        Err(EntityError::InvalidIndex)
    ));
    assert!(matches!(
        allocator.location(foreign),
        Err(EntityError::ForeignWorld)
    ));
    assert!(matches!(
        allocator.set_location(foreign, MOVED),
        Err(EntityError::ForeignWorld)
    ));
    assert!(matches!(
        allocator.prepare_release(foreign),
        Err(EntityError::ForeignWorld)
    ));
    assert_eq!(allocator.location(entity).unwrap(), START);
    assert!(allocator.free.is_empty());
    assert_eq!(allocator.live, 1);
}

#[test]
fn maximum_generation_retires_without_reserving_or_recycling() {
    let mut allocator = allocator();
    let first = allocate(&mut allocator, START);
    allocator.slots[0].generation = u32::MAX - 1;
    let penultimate = Entity {
        local: LocalEntity {
            generation: u32::MAX - 1,
            ..first.local
        },
        ..first
    };
    allocator.prepare_release(penultimate).unwrap().commit();
    let last = allocate(&mut allocator, START);
    assert_eq!(
        last.local,
        LocalEntity {
            index: 0,
            generation: u32::MAX
        }
    );
    // A reserve request that would fail for a reusable slot is unused here.
    allocator
        .prepare_release_with(last, usize::MAX)
        .unwrap()
        .commit();
    assert_eq!(allocator.slots[0].state, SlotState::Retired);
    assert_eq!(allocator.live, 0);
    assert!(allocator.free.is_empty());
    assert!(matches!(
        allocator.location(last),
        Err(EntityError::StaleOrNotLive)
    ));
    assert_eq!(allocate(&mut allocator, MOVED).local.index, 1);
    assert!(matches!(
        allocator.location(first),
        Err(EntityError::StaleOrNotLive)
    ));
}

#[test]
fn capacity_and_reservation_failures_preserve_logical_state() {
    let mut allocator = allocator();
    let entity = allocate(&mut allocator, START);
    let slots = allocator.slots.clone();
    assert!(matches!(
        allocator.prepare_allocate_with(1, 1),
        Err(EntityError::CapacityExhausted)
    ));
    assert!(matches!(
        allocator.prepare_allocate_with(SLOT_LIMIT, usize::MAX),
        Err(EntityError::ReservationFailed(_))
    ));
    assert!(matches!(
        allocator.prepare_release_with(entity, usize::MAX),
        Err(EntityError::ReservationFailed(_))
    ));
    assert_eq!(allocator.slots, slots);
    assert!(allocator.free.is_empty());
    assert_eq!(allocator.live, 1);
    allocator.prepare_release(entity).unwrap().commit();
    assert_eq!(
        allocator
            .prepare_allocate_with(1, usize::MAX)
            .unwrap()
            .commit(MOVED)
            .local,
        LocalEntity {
            index: 0,
            generation: 1
        },
    );
}

#[test]
fn cancelling_a_preflight_only_may_change_capacity() {
    let mut allocator = allocator();
    {
        let _prepared = allocator.prepare_allocate().unwrap();
    }
    assert!(allocator.slots.is_empty());
    let entity = allocate(&mut allocator, START);
    {
        let _prepared = allocator.prepare_release(entity).unwrap();
    }
    assert!(allocator.free.is_empty());
    assert_eq!(allocator.location(entity).unwrap(), START);
    assert_eq!(allocator.live, 1);
}

#[test]
fn randomized_trace_matches_the_reference_slots() {
    fn next(state: &mut u64) -> u32 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (*state >> 32) as u32
    }

    let mut rng = 0xCAFE_2026;
    let mut allocator = allocator();
    let mut model = Vec::<(u32, Option<Location>)>::new();
    let mut expected_free: Vec<u32> = Vec::new();
    let mut held = [None::<Entity>; 64];
    let mut stale = Vec::new();

    for _ in 0..4_096 {
        let bucket = next(&mut rng) as usize % held.len();
        let location = Location {
            table: next(&mut rng) % 12,
            row: next(&mut rng) % 64,
        };
        if let Some(entity) = held[bucket] {
            let expected = &mut model[entity.local.index as usize];
            match next(&mut rng) % 3 {
                0 => {
                    let release = allocator.prepare_release(entity).unwrap();
                    assert_eq!(Some(release.location()), expected.1.take());
                    release.commit();
                    expected.0 += 1;
                    expected_free.push(entity.local.index);
                    held[bucket] = None;
                    stale.push(entity);
                }
                1 => {
                    assert_eq!(
                        Some(allocator.set_location(entity, location).unwrap()),
                        expected.1.replace(location)
                    );
                }
                _ => assert_eq!(Some(allocator.location(entity).unwrap()), expected.1),
            }
        } else {
            let (index, generation) = if let Some(index) = expected_free.pop() {
                let slot = &mut model[index as usize];
                assert_eq!(slot.1.replace(location), None);
                (index, slot.0)
            } else {
                let index = u32::try_from(model.len()).unwrap();
                model.push((0, Some(location)));
                (index, 0)
            };
            let entity = allocate(&mut allocator, location);
            assert_eq!(entity.local, LocalEntity { index, generation });
            assert_eq!(entity.world, allocator.world);
            held[bucket] = Some(entity);
        }

        assert_eq!(allocator.live, held.iter().flatten().count());
        assert_eq!(allocator.slots.len(), model.len());
        assert_eq!(allocator.free, expected_free);
        let vacant: HashSet<_> = allocator.free.iter().copied().collect();
        assert_eq!(vacant.len(), allocator.free.len());
        for (index, (slot, &(generation, location))) in
            allocator.slots.iter().zip(&model).enumerate()
        {
            assert_eq!(slot.generation, generation);
            assert_eq!(
                slot.state,
                location.map_or(SlotState::Vacant, SlotState::Live)
            );
            assert_eq!(vacant.contains(&(index as u32)), location.is_none());
        }
        if !stale.is_empty() {
            let entity = stale[next(&mut rng) as usize % stale.len()];
            assert!(matches!(
                allocator.location(entity),
                Err(EntityError::StaleOrNotLive)
            ));
        }
    }
    assert!(!stale.is_empty());
    for entity in stale {
        assert!(matches!(
            allocator.location(entity),
            Err(EntityError::StaleOrNotLive)
        ));
    }
}

#[test]
fn allocator_layout_observation() {
    for (name, bytes, alignment) in [
        ("Entity", size_of::<Entity>(), align_of::<Entity>()),
        (
            "LocalEntity",
            size_of::<LocalEntity>(),
            align_of::<LocalEntity>(),
        ),
        ("Slot", size_of::<Slot>(), align_of::<Slot>()),
        ("Location", size_of::<Location>(), align_of::<Location>()),
    ] {
        println!("{name} {bytes} bytes, alignment {alignment}");
    }
}
