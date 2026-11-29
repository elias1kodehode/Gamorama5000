use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[test]
fn empty_and_marker_worlds_account_for_logical_rows_without_payload() {
    struct Marker;
    let mut world = World::try_new().unwrap();
    assert_eq!(world.diagnostics(), WorldDiagnostics::default());
    world.register::<Marker>().unwrap();
    let registered = world.diagnostics();
    assert_eq!(registered.registered_components, 1);
    assert!(registered.reserved.registry_descriptors > 0);
    let ids: Vec<_> = (0..32).map(|_| world.spawn((Marker,)).unwrap()).collect();
    let initial = world.diagnostics();
    assert_eq!(
        (
            initial.live_entities,
            initial.dense_rows,
            initial.allocated_slots
        ),
        (32, 32, 32)
    );
    assert_eq!(
        (initial.encountered_archetypes, initial.populated_archetypes),
        (1, 1)
    );
    assert_eq!(initial.live_payload_bytes, 0);
    assert_eq!(initial.reserved.inline_payload, 0);
    assert!(
        initial.reserved.dense_identities
            >= 32 * size_of::<super::super::super::entity::LocalEntity>()
    );
    for id in ids {
        world.despawn(id).unwrap();
    }
    let empty = world.diagnostics();
    assert_eq!(
        (empty.live_entities, empty.dense_rows, empty.vacant_slots),
        (0, 0, 32)
    );
    assert_eq!(
        (
            empty.empty_archetypes,
            empty.scratch_columns,
            empty.pending_detached_values
        ),
        (1, 1, 0)
    );
    assert_eq!(empty.reserved.scratch_payload, 0);
    assert_eq!(empty.slot_capacity, initial.slot_capacity);
    assert!(empty.free_list_capacity >= 32);
    world.spawn((Marker,)).unwrap();
    let reused = world.diagnostics();
    assert_eq!(
        (
            reused.allocated_slots,
            reused.vacant_slots,
            reused.live_entities
        ),
        (32, 31, 1)
    );
    assert_eq!(assert_world_invariants(&world), 1);
}

#[test]
fn large_payload_growth_migration_and_contraction_distinguish_live_and_retained() {
    struct Large([u8; 1024]);
    let mut world = World::try_new().unwrap();
    world.register::<Large>().unwrap();
    world.register::<u64>().unwrap();
    let ids: Vec<_> = (0..128)
        .map(|_| world.spawn((Large([7; 1024]),)).unwrap())
        .collect();
    let grown = world.diagnostics();
    assert_eq!(grown.live_payload_bytes, 128 * 1024);
    for &id in &ids[..64] {
        world.insert(id, 19_u64).unwrap();
    }
    let expanded = world.diagnostics();
    assert_eq!(
        (expanded.populated_archetypes, expanded.dense_rows),
        (2, 128)
    );
    assert_eq!(expanded.live_payload_bytes, 128 * 1024 + 64 * 8);
    assert!(expanded.reserved.inline_payload >= grown.reserved.inline_payload + 64 * (1024 + 8));
    assert_eq!(world.get::<Large>(ids[0]).unwrap().unwrap().0[0], 7);
    for &id in &ids[..120] {
        world.despawn(id).unwrap();
    }
    let contracted = world.diagnostics();
    assert_eq!(
        (
            contracted.live_entities,
            contracted.dense_rows,
            contracted.vacant_slots
        ),
        (8, 8, 120)
    );
    assert_eq!(
        (
            contracted.encountered_archetypes,
            contracted.populated_archetypes,
            contracted.empty_archetypes
        ),
        (2, 1, 1)
    );
    assert_eq!(contracted.live_payload_bytes, 8 * 1024);
    assert_eq!(
        contracted.reserved.inline_payload,
        expanded.reserved.inline_payload
    );
    assert!(contracted.reserved.scratch_payload >= 1024 + 8);
    assert_eq!(
        contracted.allocated_slots,
        contracted.live_entities + contracted.vacant_slots + contracted.retired_slots
    );
    assert_eq!(assert_world_invariants(&world), 8);
}

#[test]
fn counts_values_pending_after_a_detached_destructor_panics() {
    struct Panics;
    impl Drop for Panics {
        fn drop(&mut self) {
            panic!("diagnostics fixture");
        }
    }
    let mut world = World::try_new().unwrap();
    world.register::<u64>().unwrap();
    world.register::<Panics>().unwrap();
    let entity = world.spawn((42_u64, Panics)).unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| world.despawn(entity))).is_err());
    let pending = world.diagnostics();
    assert_eq!(
        (pending.scratch_columns, pending.pending_detached_values),
        (2, 1)
    );
    assert_eq!(pending.live_payload_bytes, 0);
    assert!(pending.reserved.scratch_payload >= 8);
    assert_eq!(assert_world_invariants(&world), 0);
    world.spawn(()).unwrap();
    let cleaned = world.diagnostics();
    assert_eq!(cleaned.pending_detached_values, 0);
    assert_eq!(
        cleaned.reserved.scratch_payload,
        pending.reserved.scratch_payload
    );
    assert_eq!(assert_world_invariants(&world), 1);
}
