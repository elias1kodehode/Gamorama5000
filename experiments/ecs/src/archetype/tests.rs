use super::*;
use crate::{
    Access, Config, Family, Force, Gameplay, Health, InverseMass, LargePayload, Layout, Lifetime,
    Marker, Position, Radius, ReferenceWorld, Sprite, Velocity, verify, workload::Rng,
};

fn value(kind: Kind, rng: &mut Rng) -> Component {
    let x = rng.next();
    let y = rng.next();
    let pair = [(x % 319) as f32 * 0.125, (y % 747) as f32 * -0.125];
    match kind {
        Kind::Position => Component::Position(Position(pair)),
        Kind::Velocity => Component::Velocity(Velocity(pair)),
        Kind::Force => Component::Force(Force(pair)),
        Kind::InverseMass => Component::InverseMass(InverseMass(pair[0] + 0.5)),
        Kind::Lifetime => Component::Lifetime(Lifetime((x % 158) as u32)),
        Kind::Health => Component::Health(Health((x % 100) as u32)),
        Kind::Radius => Component::Radius(Radius(pair[0] + 1.0)),
        Kind::Sprite => Component::Sprite(Sprite {
            image: x as u16,
            layer: y as i16,
        }),
        Kind::Gameplay => Component::Gameplay(Gameplay {
            faction: x as u16,
            score: y as u16,
        }),
        Kind::Marker => Component::Marker(Marker),
        Kind::LargePayload => {
            Component::LargePayload(LargePayload(std::array::from_fn(|_| rng.next())))
        }
    }
}

fn check_tables(world: &ArchetypeWorld) {
    for (table_id, table) in world.tables.iter().enumerate() {
        assert_eq!(
            world.signatures[usize::from(table.signature)] as usize,
            table_id
        );
        let columns = &table.columns;
        let lengths = [
            columns.positions.as_ref().map(Vec::len),
            columns.velocities.as_ref().map(Vec::len),
            columns.forces.as_ref().map(Vec::len),
            columns.inverse_masses.as_ref().map(Vec::len),
            columns.lifetimes.as_ref().map(Vec::len),
            columns.health.as_ref().map(Vec::len),
            columns.radii.as_ref().map(Vec::len),
            columns.sprites.as_ref().map(Vec::len),
            columns.gameplay.as_ref().map(Vec::len),
            columns.markers.as_ref().map(Vec::len),
            columns.large.as_ref().map(Vec::len),
        ];
        for (kind, length) in Kind::ALL.into_iter().zip(lengths) {
            assert_eq!(
                length,
                (table.signature & bit(kind) != 0).then_some(table.entities.len()),
            );
        }
        for (row, &entity) in table.entities.iter().enumerate() {
            assert_eq!(
                world.location(entity),
                Ok(Location {
                    table: table_id as u16,
                    row: row as u32
                }),
            );
        }
    }
}

#[test]
fn replacement_and_absent_removal_keep_the_same_location_and_tables() {
    let mut world = ArchetypeWorld::default();
    assert!(world.tables.is_empty());
    let id = world.spawn_empty().unwrap();
    let empty = world.location(id).unwrap();
    let a = Component::Position(Position([1.0, 2.0]));
    let b = Component::Position(Position([3.0, 4.0]));
    assert_eq!(world.insert(id, a), Ok(None));
    let occupied = world.location(id).unwrap();
    assert_ne!(occupied.table, empty.table);
    assert_eq!(
        world.tables[usize::from(occupied.table)].signature,
        bit(Kind::Position)
    );
    assert_eq!(world.insert(id, b), Ok(Some(a)));
    assert_eq!(world.remove(id, Kind::Sprite), Ok(None));
    assert_eq!(
        world.modify(id, Kind::Position, |_| Component::Marker(Marker)),
        Err(EditError::ChangedKind)
    );
    assert_eq!(world.get(id, Kind::Position), Some(b));
    assert_eq!(world.modify(id, Kind::Position, |_| a), Ok(true));
    assert_eq!(
        world.modify(id, Kind::Velocity, |_| panic!("absent edit must not run")),
        Ok(false)
    );
    assert_eq!(world.location(id), Ok(occupied));
    for _ in 0..32 {
        assert_eq!(world.remove(id, Kind::Position), Ok(Some(a)));
        assert_eq!(world.location(id), Ok(empty));
        assert_eq!(world.insert(id, a), Ok(None));
        assert_eq!(world.location(id), Ok(occupied));
    }
    assert_eq!(world.tables.len(), 2);
    assert!(world.tables[usize::from(empty.table)].entities.is_empty());
    check_tables(&world);
}

#[test]
fn swap_removal_and_migration_keep_first_middle_last_and_only_rows_aligned() {
    for (count, selected) in [(4, 0), (4, 1), (4, 3), (1, 0)] {
        let mut world = ArchetypeWorld::default();
        let mut rng = Rng(901);
        let rows: Vec<_> = (0..count)
            .map(|_| {
                let mut components = Components::default();
                for kind in Kind::ALL.into_iter().filter(|&kind| kind != Kind::Marker) {
                    components.insert(value(kind, &mut rng));
                }
                (world.spawn(components).unwrap(), components)
            })
            .collect();
        let (entity, original) = rows[selected];
        let source = world.location(entity).unwrap();
        let last = rows.last().unwrap().0;
        assert_eq!(world.insert(entity, Component::Marker(Marker)), Ok(None));
        assert_ne!(world.location(entity).unwrap().table, source.table);
        if selected != count - 1 {
            assert_eq!(world.location(last), Ok(source));
        }
        check_tables(&world);
        // Appending back to the source and migrating each component out
        // exercises transfers of every unaffected field, including the large payload.
        assert_eq!(
            world.remove(entity, Kind::Marker),
            Ok(Some(Component::Marker(Marker)))
        );
        assert_eq!(world.location(entity).unwrap().table, source.table);
        for kind in Kind::ALL.into_iter().filter(|&kind| kind != Kind::Marker) {
            let expected = original.get(kind).unwrap();
            assert_eq!(world.remove(entity, kind), Ok(Some(expected)));
            assert_eq!(world.get(entity, kind), None);
            assert_eq!(world.insert(entity, expected), Ok(None));
            check_tables(&world);
        }
        for &(id, expected) in &rows {
            for kind in Kind::ALL {
                assert_eq!(world.get(id, kind), expected.get(kind));
            }
        }
        // Despawn the row currently occupying the selected index.
        let table = &world.tables[usize::from(source.table)];
        let selected_entity = table.entities[selected];
        let last = *table.entities.last().unwrap();
        assert!(world.despawn(selected_entity));
        if selected != count - 1 {
            assert_eq!(world.location(last), Ok(source));
        }
        assert!(!world.is_alive(selected_entity));
        check_tables(&world);
    }
}

#[test]
fn batches_append_to_output_and_reuse_slots_without_reusing_handles() {
    let mut world = ArchetypeWorld::default();
    let mut rng = Rng(87);
    let mut row = Components::default();
    for kind in Kind::ALL {
        row.insert(value(kind, &mut rng));
    }
    let empty = world.spawn_empty().unwrap();
    let mut ids = vec![empty];
    assert_eq!(world.spawn_batch(row, 0, &mut ids), 0);
    assert_eq!(world.tables.len(), 1);
    assert_eq!(world.spawn_batch(row, 4, &mut ids), 4);
    let [_, a, b, c, d] = ids[..] else {
        panic!("expected four appended IDs")
    };
    assert_eq!(world.tables.len(), 2);
    for id in [a, b, c, d] {
        for kind in Kind::ALL {
            assert_eq!(world.get(id, kind), row.get(kind));
        }
    }
    let invalid = Entity {
        index: u32::MAX,
        generation: 0,
    };
    assert_eq!(world.despawn_batch(&[b, a, b, invalid, c, d]), 4);
    let reused = world.spawn_empty().unwrap();
    assert_eq!(reused.index, d.index);
    assert_eq!(reused.generation, d.generation + 1);
    assert_eq!(world.get(reused, Kind::LargePayload), None);
    for invalid in [d, invalid] {
        assert!(!world.despawn(invalid));
        assert_eq!(world.get(invalid, Kind::Position), None);
        assert_eq!(
            world.insert(invalid, Component::Marker(Marker)),
            Err(EditError::InvalidEntity)
        );
        assert_eq!(
            world.remove(invalid, Kind::Marker),
            Err(EditError::InvalidEntity)
        );
        assert_eq!(
            world.modify(invalid, Kind::Position, |_| panic!(
                "stale edit must not run"
            )),
            Err(EditError::InvalidEntity),
        );
    }
    assert!(world.is_alive(empty));
    check_tables(&world);
}

#[test]
fn memory_accounts_for_columns_lookup_headers_and_retained_empty_tables() {
    let mut world = ArchetypeWorld::default();
    let empty = world.memory();
    assert_eq!(empty.archetype_metadata, SIGNATURE_COUNT * size_of::<u16>());
    assert_eq!(empty.auxiliary, size_of::<ArchetypeWorld>());
    let id = world
        .spawn(Components {
            marker: Some(Marker),
            large: Some(LargePayload([5; 16])),
            ..Components::default()
        })
        .unwrap();
    let live = world.memory();
    assert_eq!(live.live_entities, 1);
    assert_eq!(live.live_payload, size_of::<LargePayload>());
    assert_eq!(live.sparse_indices, 0);
    assert_eq!(
        live.archetype_metadata,
        empty.archetype_metadata + world.tables.capacity() * size_of::<Archetype>(),
    );
    let table = &world.tables[0];
    assert_eq!(
        live.dense_indices,
        table.entities.capacity() * size_of::<Entity>()
    );
    assert_eq!(
        live.component_capacity,
        table.columns.large.as_ref().unwrap().capacity() * size_of::<LargePayload>(),
    );
    assert_eq!(
        world.remove(id, Kind::LargePayload),
        Ok(Some(Component::LargePayload(LargePayload([5; 16]))))
    );
    assert_eq!(world.memory().live_payload, 0);
    assert_eq!(world.memory().component_capacity, live.component_capacity);
    let marked = world.memory();
    assert!(world.despawn(id));
    let vacant = world.memory();
    assert_eq!(vacant.live_entities, 0);
    assert_eq!(vacant.dense_indices, marked.dense_indices);
    assert_eq!(vacant.component_capacity, marked.component_capacity);
    assert_eq!(vacant.archetype_metadata, marked.archetype_metadata);
    assert!(vacant.free_list >= size_of::<u32>());
    assert!(vacant.reserved_unused.unwrap() > marked.reserved_unused.unwrap());
    assert!(vacant.reserved_unused.unwrap() <= vacant.reserved());
    check_tables(&world);
}

#[test]
fn shared_verifier_accepts_all_families_and_both_layouts() {
    for layout in [Layout::Ordered, Layout::Disordered] {
        for family in Family::ALL {
            verify::<ArchetypeWorld>(
                Config {
                    family,
                    layout,
                    entities: 103,
                    ..Config::default()
                },
                4,
            )
            .unwrap();
        }
        for access in [Access::Absent, Access::Stale] {
            verify::<ArchetypeWorld>(
                Config {
                    family: Family::Random,
                    layout,
                    access,
                    entities: 97,
                    ..Config::default()
                },
                4,
            )
            .unwrap();
        }
    }
}

#[test]
fn evolving_worlds_match_every_logical_component_for_128_steps() {
    for (family, large_payload) in [
        (Family::Particles, false),
        (Family::Integration, false),
        (Family::Structural, true),
    ] {
        verify::<ArchetypeWorld>(
            Config {
                family,
                large_payload,
                entities: 257,
                seed: 0x917,
                layout: Layout::Disordered,
                churn_percent: 12,
                ..Config::default()
            },
            128,
        )
        .unwrap();
    }
}

fn members<W: World>(world: &W, query: Query, id: impl Fn(usize) -> Option<Entity>) -> Vec<usize> {
    let mut rows = Vec::new();
    world.for_each_match(query, |entity| {
        rows.push(
            (0..32)
                .find(|&logical| id(logical) == Some(entity))
                .expect("unknown entity in query"),
        );
    });
    rows.sort_unstable();
    rows
}

#[test]
fn randomized_reference_comparison_checks_every_component_through_1024_steps() {
    let mut world = ArchetypeWorld::default();
    let mut reference = ReferenceWorld::default();
    let mut live = [None; 32];
    let mut retired = Vec::new();
    let mut inserted_kinds = 0;
    let mut removed_kinds = 0;
    let mut rng = Rng(0x702A_CAFE);
    for step in 0..1024 {
        let logical = rng.index(live.len());
        let kind = Kind::ALL[step % Kind::ALL.len()];
        let component = value(kind, &mut rng);
        if let Some((a, b)) = live[logical] {
            match rng.index(8) {
                0 => {
                    assert!(reference.despawn(a));
                    assert!(world.despawn(b));
                    retired.push(b);
                    live[logical] = None;
                }
                1..=3 => {
                    let expected = reference.insert(a, component);
                    assert_eq!(world.insert(b, component), expected);
                    if expected == Ok(None) {
                        inserted_kinds |= bit(kind);
                    }
                }
                4 | 5 => {
                    let expected = reference.remove(a, kind);
                    assert_eq!(world.remove(b, kind), expected);
                    if expected.unwrap().is_some() {
                        removed_kinds |= bit(kind);
                    }
                }
                6 => assert_eq!(
                    world.modify(b, kind, |_| component),
                    reference.modify(a, kind, |_| component)
                ),
                _ => {
                    let wrong = if kind == Kind::Marker {
                        Component::Position(Position([2.0, -4.0]))
                    } else {
                        Component::Marker(Marker)
                    };
                    assert_eq!(
                        world.modify(b, kind, |_| wrong),
                        reference.modify(a, kind, |_| wrong)
                    );
                }
            }
        } else {
            let mut row = Components::default();
            for kind in Kind::ALL {
                if rng.index(2) == 0 {
                    row.insert(value(kind, &mut rng));
                }
            }
            live[logical] = Some((reference.spawn(row).unwrap(), world.spawn(row).unwrap()));
        }

        if !retired.is_empty() {
            let stale = retired[rng.index(retired.len())];
            assert!(!world.is_alive(stale));
            assert!(!world.despawn(stale));
            assert_eq!(
                world.insert(stale, component),
                Err(EditError::InvalidEntity)
            );
        }
        for &(a, b) in live.iter().flatten() {
            assert!(world.is_alive(b));
            for kind in Kind::ALL {
                assert_eq!(
                    reference.get(a, kind),
                    world.get(b, kind),
                    "step {step}, {kind:?}"
                );
            }
        }
        for query in [
            Query::All,
            Query::Movement,
            Query::Integration,
            Query::Gameplay,
            Query::Particle,
        ]
        .into_iter()
        .chain(Kind::ALL.into_iter().map(Query::Single))
        {
            assert_eq!(
                members(&reference, query, |slot| live[slot].map(|(a, _)| a)),
                members(&world, query, |slot| live[slot].map(|(_, b)| b)),
                "step {step}, {query:?}"
            );
        }
        check_tables(&world);
    }
    assert_eq!(inserted_kinds.count_ones() as usize, Kind::ALL.len());
    assert_eq!(removed_kinds.count_ones() as usize, Kind::ALL.len());
}
