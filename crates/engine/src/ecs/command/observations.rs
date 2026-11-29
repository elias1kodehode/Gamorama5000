use super::*;
use crate::ecs::Read;
use std::hint::black_box;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
enum Workload {
    Spawn,
    Edit,
    Despawn,
}

fn fixture(workload: Workload, count: usize) -> (World, Vec<Entity>) {
    let mut world = World::try_new().unwrap();
    world.register::<u64>().unwrap();
    world.register::<u32>().unwrap();
    let rows = match workload {
        Workload::Spawn => 0,
        Workload::Edit => count / 2,
        Workload::Despawn => count,
    };
    let entities = (0..rows)
        .map(|n| world.spawn((n as u64,)).unwrap())
        .collect();
    (world, entities)
}

fn direct(world: &mut World, workload: Workload, count: usize, entities: &[Entity]) -> Duration {
    let start = Instant::now();
    match workload {
        Workload::Spawn => {
            for n in 0..count {
                black_box(world.spawn((n as u64,)).unwrap());
            }
        }
        Workload::Edit => {
            for &entity in entities {
                assert_eq!(world.insert(entity, 17_u32).unwrap(), None);
            }
            for &entity in entities {
                assert_eq!(world.remove::<u32>(entity).unwrap(), Some(17));
            }
        }
        Workload::Despawn => {
            for &entity in entities {
                world.despawn(entity).unwrap();
            }
        }
    }
    start.elapsed()
}

fn buffered(
    world: &mut World,
    workload: Workload,
    count: usize,
    entities: &[Entity],
) -> (Duration, Duration, Duration) {
    let mut commands = CommandBuffer::new();
    let start = Instant::now();
    match workload {
        Workload::Spawn => {
            for n in 0..count {
                commands.spawn((n as u64,)).unwrap();
            }
        }
        Workload::Edit => {
            for &entity in entities {
                commands.insert(entity, 17_u32).unwrap();
            }
            for &entity in entities {
                commands.remove::<u32>(entity).unwrap();
            }
        }
        Workload::Despawn => {
            for &entity in entities {
                commands.despawn(entity).unwrap();
            }
        }
    }
    let flush_start = Instant::now();
    let report = black_box(commands.flush(world).unwrap());
    let completed = Instant::now();
    assert!(commands.is_empty());
    assert_eq!(report.outcomes.len(), count);
    for (index, outcome) in report.outcomes.iter().enumerate() {
        match (workload, outcome) {
            (Workload::Spawn, CommandOutcome::Spawn(Ok(entity))) => {
                assert_eq!(world.get::<u64>(*entity).unwrap(), Some(&(index as u64)))
            }
            (
                Workload::Edit,
                CommandOutcome::Insert {
                    entity,
                    result: Ok(InsertEffect::Inserted),
                },
            ) if index < entities.len() => assert_eq!(*entity, entities[index]),
            (
                Workload::Edit,
                CommandOutcome::Remove {
                    entity,
                    result: Ok(RemoveEffect::Removed),
                },
            ) if index >= entities.len() => assert_eq!(*entity, entities[index - entities.len()]),
            (
                Workload::Despawn,
                CommandOutcome::Despawn {
                    entity,
                    result: Ok(()),
                },
            ) => assert_eq!(*entity, entities[index]),
            _ => panic!("unexpected outcome at {index}: {outcome:?}"),
        }
    }
    (
        flush_start - start,
        completed - flush_start,
        completed - start,
    )
}

fn snapshot(world: &World) -> Vec<u64> {
    let mut values = Vec::new();
    world
        .for_each_read::<(Read<u64>,), _>(|_, (n,)| values.push(*n))
        .unwrap();
    assert_eq!(
        world.for_each_read::<(Read<u32>,), _>(|_, _| {}).unwrap(),
        0
    );
    values.sort_unstable();
    values
}

#[test]
#[ignore = "bounded Release command observations"]
fn command_observations() {
    println!("workload,count,trial,direct_first,direct_ns,enqueue_ns,flush_ns,combined_ns");
    for workload in [Workload::Spawn, Workload::Edit, Workload::Despawn] {
        for count in [1_000, 10_000] {
            for trial in 0..=5 {
                let (mut direct_world, direct_entities) = fixture(workload, count);
                let (mut buffered_world, buffered_entities) = fixture(workload, count);
                let direct_first = trial % 2 != 0;
                let (sequential, (enqueue, flush, combined)) = if direct_first {
                    let a = direct(&mut direct_world, workload, count, &direct_entities);
                    (
                        a,
                        buffered(&mut buffered_world, workload, count, &buffered_entities),
                    )
                } else {
                    let b = buffered(&mut buffered_world, workload, count, &buffered_entities);
                    (
                        direct(&mut direct_world, workload, count, &direct_entities),
                        b,
                    )
                };
                let expected_len = match workload {
                    Workload::Spawn => count,
                    Workload::Edit => count / 2,
                    Workload::Despawn => 0,
                };
                let expected = (0..expected_len as u64).collect::<Vec<_>>();
                assert_eq!(snapshot(&direct_world), expected);
                assert_eq!(snapshot(&buffered_world), expected);
                if trial > 0 {
                    println!(
                        "{workload:?},{count},{trial},{direct_first},{},{},{},{}",
                        sequential.as_nanos(),
                        enqueue.as_nanos(),
                        flush.as_nanos(),
                        combined.as_nanos()
                    );
                }
            }
        }
    }
}
