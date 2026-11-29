use std::collections::HashMap;

use crate::workload::Rng;
use crate::{Component, Config, Entity, Kind, Position, Query, ReferenceWorld, Scenario, World};

/// Checks full logical state and query membership before and after each step.
pub fn verify<W: World>(config: Config, steps: usize) -> Result<(), String> {
    verify_lifecycle::<W>(config.seed)?;
    let mut reference = Scenario::<ReferenceWorld>::new(config)?;
    let mut candidate = Scenario::<W>::new(config)?;
    compare(&reference, &candidate)?;
    for step in 0..steps {
        let expected = reference.step()?;
        let actual = candidate.step()?;
        config.check_work(expected)?;
        config.check_work(actual)?;
        if expected != actual {
            return Err(format!(
                "work mismatch at step {step}: {expected:?} vs {actual:?}"
            ));
        }
        compare(&reference, &candidate)?;
    }
    Ok(())
}

/// Replays the actual completed step sequence and checks the measured world.
/// The caller bounds replay before calling this function outside timed regions.
pub(crate) fn verify_measured_state<W: World>(
    candidate: &Scenario<W>,
    warmup: usize,
    checksums: &[u64],
) -> Result<(), String> {
    let config = candidate.config;
    let mut reference = Scenario::<ReferenceWorld>::new(config)?;
    for (step, &actual) in checksums.iter().enumerate() {
        let expected = reference.step()?;
        config.check_work(expected)?;
        if expected.checksum != actual {
            let (phase, index) = if step < warmup {
                ("warm-up", step + 1)
            } else {
                ("measurement", step + 1 - warmup)
            };
            return Err(format!(
                "{phase} step {index} checksum mismatch: expected {}, received {actual}",
                expected.checksum,
            ));
        }
    }
    compare(&reference, candidate)?;
    let invalid = Entity {
        index: u32::MAX,
        generation: 0,
    };
    for entity in std::iter::once(&invalid)
        .chain(&candidate.stale)
        .chain(&candidate.removed)
    {
        if candidate.world.is_alive(*entity)
            || Kind::ALL
                .into_iter()
                .any(|kind| candidate.world.get(*entity, kind).is_some())
        {
            return Err("measured world accepted an invalid or stale handle".into());
        }
    }
    Ok(())
}

/// Seeded, bounded spawn, edit, remove and despawn trace against the reference.
/// This can also be used independently by candidate unit tests.
pub fn verify_lifecycle<W: World>(seed: u64) -> Result<(), String> {
    let mut rng = Rng(seed);
    let mut reference = ReferenceWorld::default();
    let mut candidate = W::default();
    let invalid = Entity {
        index: u32::MAX,
        generation: 0,
    };
    if candidate.is_alive(invalid) || candidate.despawn(invalid) {
        return Err("empty world accepted an invalid index".into());
    }
    let original = candidate.spawn_empty().ok_or("initial spawn exhausted")?;
    if original.generation != 0 || !candidate.despawn(original) || candidate.despawn(original) {
        return Err("initial generation or double-destruction contract failed".into());
    }
    let reused = candidate.spawn_empty().ok_or("reuse spawn exhausted")?;
    if reused.index != original.index || reused.generation != 1 || candidate.is_alive(original) {
        return Err("free-slot reuse or stale generation contract failed".into());
    }
    if !candidate.despawn(reused) {
        return Err("could not clean up reuse probe".into());
    }
    let mut handles = [None; 32];
    let mut stale = Vec::new();
    for step in 0..256 {
        let logical = rng.index(handles.len());
        let value = Component::Position(Position([rng.index(128) as f32, step as f32]));
        if let Some((a, b)) = handles[logical] {
            match rng.index(4) {
                0 => {
                    if !reference.despawn(a) || !candidate.despawn(b) {
                        return Err(format!("despawn failed at lifecycle step {step}"));
                    }
                    stale.push((a, b));
                    handles[logical] = None;
                }
                1 if reference.insert(a, value) != candidate.insert(b, value) => {
                    return Err(format!("insert mismatch at lifecycle step {step}"));
                }
                2 if reference.remove(a, Kind::Position) != candidate.remove(b, Kind::Position) => {
                    return Err(format!("remove mismatch at lifecycle step {step}"));
                }
                3 if reference.modify(a, Kind::Position, |_| value)
                    != candidate.modify(b, Kind::Position, |_| value) =>
                {
                    return Err(format!("modify mismatch at lifecycle step {step}"));
                }
                _ => {}
            }
        } else {
            let a = reference.spawn_empty().ok_or("reference spawn exhausted")?;
            let b = candidate.spawn_empty().ok_or("candidate spawn exhausted")?;
            handles[logical] = Some((a, b));
        }
        if let Some((a, b)) = handles[logical] {
            compare_entity(&reference, &candidate, logical, a, b)?;
        }
        if !stale.is_empty() {
            let (_, b) = stale[rng.index(stale.len())];
            if candidate.is_alive(b)
                || candidate.get(b, Kind::Position).is_some()
                || candidate.despawn(b)
                || candidate.insert(b, value) != Err(crate::EditError::InvalidEntity)
                || candidate.remove(b, Kind::Position) != Err(crate::EditError::InvalidEntity)
            {
                return Err(format!("stale handle accepted at lifecycle step {step}"));
            }
        }
    }
    let (reference_handles, candidate_handles): (Vec<_>, Vec<_>) =
        handles.into_iter().flatten().unzip();
    compare_queries(
        &reference,
        &candidate,
        &reference_handles,
        &candidate_handles,
    )
}

fn compare<A: World, B: World>(a: &Scenario<A>, b: &Scenario<B>) -> Result<(), String> {
    if a.handles.len() != b.handles.len() || a.removed.len() != b.removed.len() {
        return Err("logical live or destroyed counts differ".into());
    }
    for (logical, (&left, &right)) in a.handles.iter().zip(&b.handles).enumerate() {
        compare_entity(&a.world, &b.world, logical, left, right)?;
    }
    for handle in a.stale.iter().chain(&a.removed) {
        if a.world.is_alive(*handle) {
            return Err("reference retained a destroyed entity".into());
        }
    }
    for handle in b.stale.iter().chain(&b.removed) {
        if b.world.is_alive(*handle) {
            return Err("candidate retained a destroyed entity".into());
        }
    }
    compare_queries(&a.world, &b.world, &a.handles, &b.handles)
}

fn compare_entity<A: World, B: World>(
    a: &A,
    b: &B,
    logical: usize,
    left: Entity,
    right: Entity,
) -> Result<(), String> {
    if !a.is_alive(left) || !b.is_alive(right) {
        return Err(format!("logical entity {logical} is missing"));
    }
    for kind in Kind::ALL {
        let expected = a.get(left, kind);
        let actual = b.get(right, kind);
        if !equivalent(expected, actual) {
            return Err(format!(
                "logical entity {logical} {kind:?} mismatch: {expected:?} vs {actual:?}"
            ));
        }
    }
    Ok(())
}

fn compare_queries<A: World, B: World>(
    a: &A,
    b: &B,
    left: &[Entity],
    right: &[Entity],
) -> Result<(), String> {
    let queries = [
        Query::All,
        Query::Movement,
        Query::Integration,
        Query::Gameplay,
        Query::Particle,
    ]
    .into_iter()
    .chain(Kind::ALL.into_iter().map(Query::Single));
    let index = |handles: &[Entity]| -> Result<HashMap<Entity, usize>, String> {
        let map: HashMap<_, _> = handles.iter().copied().zip(0..).collect();
        if map.len() != handles.len() {
            return Err("logical mapping contains duplicate handles".into());
        }
        Ok(map)
    };
    let (left, right) = (index(left)?, index(right)?);
    let mut left_members = vec![false; left.len()];
    let mut right_members = vec![false; right.len()];
    for query in queries {
        membership(a, query, &left, &mut left_members)?;
        membership(b, query, &right, &mut right_members)?;
        if left_members != right_members {
            return Err(format!("logical query membership differs for {query:?}"));
        }
        if query == Query::All && right_members.contains(&false) {
            return Err("live query omitted a logical entity".into());
        }
    }
    Ok(())
}

fn membership<W: World>(
    world: &W,
    query: Query,
    logical: &HashMap<Entity, usize>,
    seen: &mut [bool],
) -> Result<(), String> {
    seen.fill(false);
    let mut invalid = false;
    world.for_each_match(query, |entity| {
        if let Some(&id) = logical.get(&entity) {
            invalid |= std::mem::replace(&mut seen[id], true);
        } else {
            invalid = true;
        }
    });
    if invalid {
        return Err(format!(
            "query {query:?} returned an unmapped or duplicate entity"
        ));
    }
    Ok(())
}

fn equivalent(a: Option<Component>, b: Option<Component>) -> bool {
    use Component::*;
    let close = |a: f32, b: f32| {
        a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-6 + 1e-5 * a.abs().max(b.abs())
    };
    let pair = |a: [f32; 2], b: [f32; 2]| close(a[0], b[0]) && close(a[1], b[1]);
    match (a, b) {
        (Some(Position(a)), Some(Position(b))) => pair(a.0, b.0),
        (Some(Velocity(a)), Some(Velocity(b))) => pair(a.0, b.0),
        (Some(Force(a)), Some(Force(b))) => pair(a.0, b.0),
        (Some(InverseMass(a)), Some(InverseMass(b))) => close(a.0, b.0),
        (Some(Radius(a)), Some(Radius(b))) => close(a.0, b.0),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Access, Family, Layout};

    #[test]
    fn every_family_replays_against_the_reference() {
        for family in Family::ALL {
            verify::<ReferenceWorld>(
                Config {
                    family,
                    entities: 101,
                    ..Config::default()
                },
                3,
            )
            .unwrap();
        }
        for access in [Access::Hit, Access::Absent, Access::Stale] {
            verify::<ReferenceWorld>(
                Config {
                    family: Family::Random,
                    access,
                    entities: 81,
                    ..Config::default()
                },
                3,
            )
            .unwrap();
        }
        verify::<ReferenceWorld>(
            Config {
                family: Family::Structural,
                large_payload: true,
                entities: 41,
                ..Config::default()
            },
            3,
        )
        .unwrap();
    }

    #[test]
    fn deterministic_seeds_and_layouts_have_equivalent_logical_state() {
        for family in Family::ALL {
            let config = Config {
                family,
                entities: 101,
                ..Config::default()
            };
            let mut ordered = Scenario::<ReferenceWorld>::new(config).unwrap();
            let mut disordered = Scenario::<ReferenceWorld>::new(Config {
                layout: Layout::Disordered,
                ..config
            })
            .unwrap();
            compare(&ordered, &disordered).unwrap();
            for _ in 0..3 {
                assert_eq!(ordered.step().unwrap(), disordered.step().unwrap());
                compare(&ordered, &disordered).unwrap();
            }
        }
    }

    #[test]
    fn comparison_detects_component_and_seed_mismatches() {
        let config = Config {
            entities: 20,
            ..Config::default()
        };
        let reference = Scenario::<ReferenceWorld>::new(config).unwrap();
        let mut other = Scenario::<ReferenceWorld>::new(config).unwrap();
        compare(&reference, &other).unwrap();
        other
            .world
            .remove(other.handles[3], Kind::Velocity)
            .unwrap();
        assert!(
            compare(&reference, &other)
                .unwrap_err()
                .contains("logical entity 3")
        );
        let other = Scenario::<ReferenceWorld>::new(Config { seed: 7, ..config }).unwrap();
        assert!(
            compare(&reference, &other)
                .unwrap_err()
                .contains("Position")
        );
    }

    #[test]
    fn membership_comparison_detects_a_logically_incorrect_match_set() {
        let scenario = Scenario::<ReferenceWorld>::new(Config {
            entities: 5,
            family: Family::Gameplay,
            ..Config::default()
        })
        .unwrap();
        let mut different_mapping = scenario.handles.clone();
        different_mapping.swap(0, 4);
        assert!(
            compare_queries(
                &scenario.world,
                &scenario.world,
                &scenario.handles,
                &different_mapping
            )
            .unwrap_err()
            .contains("logical query membership")
        );
    }

    #[test]
    fn canonical_comparison_accepts_different_allocator_indices_and_generations() {
        let config = Config {
            entities: 5,
            family: Family::Gameplay,
            ..Config::default()
        };
        let ordered = Scenario::<ReferenceWorld>::new(config).unwrap();
        let mut recycled = Scenario::<ReferenceWorld>::new(config).unwrap();
        for entity in &recycled.handles {
            assert!(recycled.world.despawn(*entity));
        }
        for (logical, entity) in recycled.handles.iter_mut().enumerate() {
            *entity = recycled
                .world
                .spawn(crate::workload::initial_row(config, logical))
                .unwrap();
        }
        assert_ne!(ordered.handles, recycled.handles);
        compare(&ordered, &recycled).unwrap();
    }
}
