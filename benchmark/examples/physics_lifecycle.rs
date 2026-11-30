//! Headless release benchmark for the public production physics API.

use std::error::Error;
use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, Shape2d, Velocity2d,
};

const WARMUP: usize = 2;
const MEASURED: usize = 5;
const BODY: BodyDesc2d = BodyDesc2d {
    pose: Pose2d {
        position: [0.0; 2],
        angle: 0.0,
    },
    mode: BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: [0.0; 2],
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 2.0,
            bare_inertia: 1.0,
        },
    },
};

struct Measurement {
    stage: &'static str,
    operations: usize,
    ns: u128,
}

fn measure<T>(
    rows: &mut Vec<Measurement>,
    stage: &'static str,
    operations: usize,
    work: impl FnOnce() -> Result<T, PhysicsError>,
) -> Result<T, PhysicsError> {
    let start = Instant::now();
    let value = work()?;
    let ns = start.elapsed().as_nanos();
    rows.push(Measurement {
        stage,
        operations,
        ns,
    });
    Ok(value)
}

fn attach(
    world: &mut PhysicsWorld2d,
    ids: &[BodyId],
    colliders: &mut Vec<ColliderId>,
) -> Result<(), PhysicsError> {
    let desc = ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 });
    for &id in ids {
        colliders.push(world.attach_collider(black_box(id), desc)?);
    }
    Ok(())
}

fn sample(
    output: &mut impl Write,
    trial: usize,
    count: usize,
    with_colliders: bool,
    reserved: bool,
) -> Result<(), Box<dyn Error>> {
    let mut world = PhysicsWorld2d::new()?;
    let mut ids = Vec::with_capacity(count);
    let mut colliders = Vec::with_capacity(if with_colliders { count } else { 0 });
    let mut rows = Vec::with_capacity(16);
    if reserved {
        measure(&mut rows, "reserve", count, || {
            world.reserve_bodies(count)?;
            if with_colliders {
                world.reserve_colliders(count)?;
            }
            Ok(())
        })?;
    }
    let reserved_body = world.body_storage();
    let reserved_collider = world.collider_storage();
    measure(&mut rows, "create_body", count, || {
        for _ in 0..count {
            ids.push(world.create_body(black_box(BODY))?);
        }
        Ok(())
    })?;
    let body_filled = world.body_storage();
    assert_eq!(world.body_count(), count);
    if with_colliders {
        measure(&mut rows, "attach", count, || {
            attach(&mut world, &ids, &mut colliders)
        })?;
        assert_eq!(world.collider_count(), count);
    }
    let collider_filled = world.collider_storage();
    if reserved {
        assert_eq!(body_filled.reserved_bytes, reserved_body.reserved_bytes);
        assert_eq!(
            collider_filled.reserved_bytes,
            reserved_collider.reserved_bytes
        );
    }

    let mass_sum = measure(&mut rows, "body_lookup", count, || {
        let mut sum = 0.0;
        for &id in &ids {
            sum += black_box(world.body(black_box(id))?).inertia;
        }
        Ok(black_box(sum))
    })?;
    let expected_inertia = if with_colliders { 0.25 } else { 1.0 };
    assert_eq!(mass_sum, count as f64 * expected_inertia);
    let iteration_sum = measure(&mut rows, "body_iterate", count, || {
        Ok(black_box(
            world
                .bodies()
                .map(|row| black_box(row).1.inertia)
                .sum::<f64>(),
        ))
    })?;
    assert_eq!(iteration_sum, mass_sum);

    if with_colliders {
        let matches = measure(&mut rows, "collider_lookup", count, || {
            let mut matches = 0;
            for (&id, &owner) in colliders.iter().zip(&ids) {
                matches += usize::from(black_box(world.collider(black_box(id))?).body == owner);
            }
            Ok(black_box(matches))
        })?;
        assert_eq!(matches, count);
    }

    let churn = count / 10;
    let circle = ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 });
    measure(&mut rows, "churn", churn, || {
        for (i, id) in ids[..churn].iter_mut().enumerate() {
            world.destroy_body(black_box(*id))?;
            *id = world.create_body(black_box(BODY))?;
            if with_colliders {
                colliders[i] = world.attach_collider(*id, circle)?;
            }
        }
        Ok(())
    })?;
    assert_eq!(world.body_count(), count);
    assert_eq!(world.body_storage().slots, body_filled.slots);
    assert_eq!(world.collider_storage().slots, collider_filled.slots);

    if with_colliders {
        let split = count / 2;
        measure(&mut rows, "destroy_collider", split, || {
            for &id in &colliders[..split] {
                world.destroy_collider(black_box(id))?;
            }
            Ok(())
        })?;
        let stale = measure(&mut rows, "stale_collider_lookup", split, || {
            Ok(black_box(
                colliders[..split]
                    .iter()
                    .filter(|&&id| {
                        matches!(
                            black_box(world.collider(black_box(id))),
                            Err(PhysicsError::StaleIdentity)
                        )
                    })
                    .count(),
            ))
        })?;
        assert_eq!(stale, split);
        measure(&mut rows, "destroy_body_cascade", count - split, || {
            for &id in &ids[split..] {
                world.destroy_body(black_box(id))?;
            }
            Ok(())
        })?;
        assert_eq!(world.collider_count(), 0);
        ids.truncate(split);
    }
    measure(&mut rows, "destroy_body", ids.len(), || {
        for &id in &ids {
            world.destroy_body(black_box(id))?;
        }
        Ok(())
    })?;
    let stale = measure(&mut rows, "stale_body_lookup", ids.len(), || {
        Ok(black_box(
            ids.iter()
                .filter(|&&id| {
                    matches!(
                        black_box(world.body(black_box(id))),
                        Err(PhysicsError::StaleIdentity)
                    )
                })
                .count(),
        ))
    })?;
    assert_eq!(stale, ids.len());
    assert_eq!((world.body_count(), world.collider_count()), (0, 0));
    let body_empty = world.body_storage();
    let collider_empty = world.collider_storage();
    let phase = if trial < WARMUP { "warmup" } else { "measured" };
    for row in rows {
        writeln!(
            output,
            "timing,{trial},{phase},{},{},{}",
            row.stage, row.operations, row.ns
        )?;
    }
    for (name, store) in [
        ("body_full", body_filled),
        ("collider_full", collider_filled),
        ("body_empty", body_empty),
        ("collider_empty", collider_empty),
    ] {
        writeln!(
            output,
            "storage,{trial},{phase},{name},{},{},{},{},{},{},{},{},{}",
            store.live,
            store.slots,
            store.vacant,
            store.retired,
            store.dense_capacity,
            store.slot_capacity,
            store.live_record_bytes,
            store.slot_bytes,
            store.reserved_bytes
        )?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [count, layout, allocation] = args.as_slice() else {
        return Err(
            "usage: physics_lifecycle 1000|10000|100000 body|collider growing|reserved".into(),
        );
    };
    let count = count.parse::<usize>()?;
    if !matches!(count, 1_000 | 10_000 | 100_000) {
        return Err("population must be 1000, 10000 or 100000".into());
    }
    let with_colliders = match layout.as_str() {
        "body" => false,
        "collider" => true,
        _ => return Err("choose body or collider".into()),
    };
    let reserved = match allocation.as_str() {
        "growing" => false,
        "reserved" => true,
        _ => return Err("choose growing or reserved".into()),
    };
    let mut output = io::BufWriter::new(io::stdout().lock());
    writeln!(
        output,
        "case,{count},{layout},{allocation},{WARMUP},{MEASURED}"
    )?;
    writeln!(output, "timing_columns,trial,phase,stage,operations,ns")?;
    writeln!(
        output,
        "storage_columns,trial,phase,store,live,slots,vacant,retired,dense_capacity,slot_capacity,live_record_bytes,slot_bytes,reserved_bytes"
    )?;
    for trial in 0..WARMUP + MEASURED {
        sample(&mut output, trial, count, with_colliders, reserved)?;
    }
    writeln!(output, "complete")?;
    Ok(())
}
