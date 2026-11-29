use std::array;

use super::*;
use crate::workload::Rng;
use crate::{Access, Config, Family, Layout, ReferenceWorld, verify};

fn sample(kind: Kind, rng: &mut Rng) -> Component {
    let first = rng.next();
    let second = rng.next();
    let axes = [(first % 257) as f32 * 0.125, (second % 257) as f32 * -0.125];
    match kind {
        Kind::Position => Component::Position(Position(axes)),
        Kind::Velocity => Component::Velocity(Velocity(axes)),
        Kind::Force => Component::Force(Force(axes)),
        Kind::InverseMass => Component::InverseMass(InverseMass(0.5 + axes[0])),
        Kind::Lifetime => Component::Lifetime(Lifetime((first % 20) as u32)),
        Kind::Health => Component::Health(Health((first % 100) as u32)),
        Kind::Radius => Component::Radius(Radius(1.0 + axes[0])),
        Kind::Sprite => Component::Sprite(Sprite {
            image: (first % 32) as u16,
            layer: (second % 18) as i16 - 8,
        }),
        Kind::Gameplay => Component::Gameplay(Gameplay {
            faction: (first % 7) as u16,
            score: (second % 309) as u16,
        }),
        Kind::Marker => Component::Marker(Marker),
        Kind::LargePayload => Component::LargePayload(LargePayload(array::from_fn(|_| rng.next()))),
    }
}

#[test]
fn shared_verifier_accepts_all_families_in_both_layouts() {
    for layout in [Layout::Ordered, Layout::Disordered] {
        for family in Family::ALL {
            verify::<SparseSetWorld>(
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
            verify::<SparseSetWorld>(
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
fn evolving_worlds_pass_full_comparison_for_128_steps() {
    for (family, large_payload) in [
        (Family::Particles, false),
        (Family::Integration, false),
        (Family::Structural, true),
    ] {
        verify::<SparseSetWorld>(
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

#[test]
fn bundles_and_batches_preserve_values_and_reject_duplicate_destruction() {
    let mut world = SparseSetWorld::default();
    let mut row = Components::default();
    let mut rng = Rng(331);
    for kind in Kind::ALL {
        row.insert(sample(kind, &mut rng));
    }
    let untouched = world.spawn_empty().unwrap();
    let mut handles = vec![untouched];
    assert_eq!(world.spawn_batch(row, 4, &mut handles), 4);
    assert_eq!(handles.len(), 5);
    for &entity in &handles[1..] {
        for kind in Kind::ALL {
            assert_eq!(world.get(entity, kind), row.get(kind));
        }
    }
    let [_, first, second, third, fourth] = handles[..] else {
        unreachable!()
    };
    let invalid = Entity {
        index: u32::MAX,
        generation: 0,
    };
    assert_eq!(
        world.despawn_batch(&[first, third, first, invalid, fourth, second]),
        4
    );
    assert!(world.is_alive(untouched));
    for entity in [first, second, third, fourth] {
        assert!(!world.is_alive(entity));
        for kind in Kind::ALL {
            assert_eq!(world.get(entity, kind), None);
            assert_eq!(world.remove(entity, kind), Err(EditError::InvalidEntity));
        }
    }
    let reused = world.spawn_empty().unwrap();
    assert_eq!(reused.index, second.index);
    assert_eq!(reused.generation, second.generation + 1);
    assert_eq!(
        world.insert(second, Component::Marker(Marker)),
        Err(EditError::InvalidEntity)
    );
    for kind in Kind::ALL {
        assert_eq!(world.get(reused, kind), None);
        world.for_each_match(Query::Single(kind), |_| {
            panic!("component remained after despawn")
        });
    }
    assert_eq!(world.memory().live_payload, 0);
    assert_eq!(world.memory().live_entities, 2);
}

#[test]
fn marker_has_mapping_and_identity_storage_but_no_value_allocation() {
    let mut world = SparseSetWorld::default();
    let entity = world.spawn_empty().unwrap();
    let initial = world.memory();
    assert_eq!(initial.auxiliary, size_of::<SparseSetWorld>());
    assert_eq!(initial.live_payload, 0);
    assert_eq!(initial.component_capacity, 0);
    assert_eq!(world.insert(entity, Component::Marker(Marker)), Ok(None));
    assert_eq!(
        world.insert(entity, Component::Marker(Marker)),
        Ok(Some(Component::Marker(Marker)))
    );
    let marked = world.memory();
    assert!(marked.sparse_indices >= size_of::<u32>());
    assert!(marked.dense_indices >= size_of::<Entity>());
    assert_eq!(marked.component_capacity, 0);
    assert_eq!(marked.live_payload, 0);
    assert_eq!(
        world.remove(entity, Kind::Marker),
        Ok(Some(Component::Marker(Marker)))
    );
    let removed = world.memory();
    assert_eq!(marked.reserved(), removed.reserved());
    assert_eq!(
        removed.reserved_unused.unwrap(),
        marked.reserved_unused.unwrap() + size_of::<u32>() + size_of::<Entity>()
    );
}

fn membership<W: World>(
    world: &W,
    query: Query,
    handles: impl Fn(usize) -> Option<Entity>,
) -> Vec<usize> {
    let mut observed = Vec::new();
    world.for_each_match(query, |entity| {
        observed.push(
            (0..32)
                .find(|&logical| handles(logical) == Some(entity))
                .expect("query emitted an unknown entity"),
        );
    });
    observed.sort_unstable();
    observed
}

#[test]
fn randomized_operations_match_reference_for_all_component_types() {
    let mut oracle = ReferenceWorld::default();
    let mut world = SparseSetWorld::default();
    let mut live = [None; 32];
    let mut retired = Vec::new();
    let mut touched = 0;
    let mut rng = Rng(0x7A01_405A);
    for step in 0..768 {
        let index = rng.index(live.len());
        let kind = Kind::ALL[step % Kind::ALL.len()];
        let value = sample(kind, &mut rng);
        if let Some((a, b)) = live[index] {
            match rng.index(6) {
                0 => {
                    assert!(oracle.despawn(a));
                    assert!(world.despawn(b));
                    retired.push(b);
                    live[index] = None;
                }
                1 | 2 => {
                    assert_eq!(
                        oracle.insert(a, value),
                        world.insert(b, value),
                        "step {step}"
                    );
                    touched |= bit(kind);
                }
                3 => assert_eq!(oracle.remove(a, kind), world.remove(b, kind), "step {step}"),
                4 => assert_eq!(
                    oracle.modify(a, kind, |_| value),
                    world.modify(b, kind, |_| value),
                    "step {step}"
                ),
                _ => {
                    let wrong = if kind == Kind::Marker {
                        Component::Health(Health(9))
                    } else {
                        Component::Marker(Marker)
                    };
                    assert_eq!(
                        oracle.modify(a, kind, |_| wrong),
                        world.modify(b, kind, |_| wrong),
                        "step {step}"
                    );
                }
            }
        } else {
            let mut row = Components::default();
            for kind in Kind::ALL {
                if rng.index(3) != 0 {
                    row.insert(sample(kind, &mut rng));
                }
            }
            live[index] = Some((oracle.spawn(row).unwrap(), world.spawn(row).unwrap()));
        }

        if !retired.is_empty() {
            let stale = retired[rng.index(retired.len())];
            assert!(!world.despawn(stale));
            assert_eq!(world.get(stale, kind), None);
            assert_eq!(world.insert(stale, value), Err(EditError::InvalidEntity));
            assert_eq!(
                world.modify(stale, kind, |_| value),
                Err(EditError::InvalidEntity)
            );
        }
        for &(a, b) in live.iter().flatten() {
            assert!(world.is_alive(b));
            for kind in Kind::ALL {
                assert_eq!(
                    oracle.get(a, kind),
                    world.get(b, kind),
                    "step {step}, {kind:?}"
                );
            }
        }
        for query in [
            Query::All,
            Query::Movement,
            Query::Integration,
            Query::Particle,
            Query::Gameplay,
        ]
        .into_iter()
        .chain(Kind::ALL.into_iter().map(Query::Single))
        {
            assert_eq!(
                membership(&oracle, query, |id| live[id].map(|(a, _)| a)),
                membership(&world, query, |id| live[id].map(|(_, b)| b)),
                "step {step}, {query:?}"
            );
        }
    }
    assert_eq!(touched.count_ones() as usize, Kind::ALL.len());
}
