//! Comparative step timings and bitwise physics replay.

#[path = "physics_materials_support/inputs.rs"]
mod inputs;

use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsExecutionConfig2d,
    PhysicsExecutor2d, PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
};

fn add(
    world: &mut PhysicsWorld2d,
    position: [f64; 2],
    mode: BodyMode2d,
    shape: Option<Shape2d>,
    restitution: f64,
) -> Result<BodyId, Box<dyn Error>> {
    let id = world.create_body(BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    })?;
    if let Some(shape) = shape {
        let mut desc = ColliderDesc2d::new(shape);
        desc.material.restitution = restitution;
        world.attach_collider(id, desc)?;
    }
    Ok(id)
}

fn box_shape(half_extents: [f64; 2]) -> Shape2d {
    Shape2d::Box { half_extents }
}

fn dynamic(i: usize, linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 1.0 + (i % 4) as f64 * 0.25,
            bare_inertia: 0.5,
        },
    }
}

fn fixture(name: &str) -> Result<(PhysicsWorld2d, Vec<BodyId>), Box<dyn Error>> {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: if name == "free" {
            [0.0; 2]
        } else {
            [0.0, -9.81]
        },
        ..StepConfig2d::default()
    })?;
    let mut moving = Vec::new();
    let ball = Shape2d::Circle { radius: 0.45 };
    match name {
        "free" | "sparse" => {
            for i in 0..512 {
                let position = [(i % 32) as f64 * 3.0, (i / 32) as f64 * 3.0 + 300.0];
                let shape = (name == "sparse").then_some(ball);
                moving.push(add(
                    &mut world,
                    position,
                    dynamic(i, [0.1, 0.0]),
                    shape,
                    0.4,
                )?);
            }
        }
        "stack" => {
            add(
                &mut world,
                [0.0, -0.5],
                BodyMode2d::Static,
                Some(box_shape([24.0, 0.5])),
                0.1,
            )?;
            for column in 0..12 {
                for row in 0..6 {
                    let position = [column as f64 * 2.1 - 12.0, 0.45 + row as f64 * 0.899];
                    let shape = if row == 5 { ball } else { box_shape([0.45; 2]) };
                    moving.push(add(
                        &mut world,
                        position,
                        dynamic(row, [0.0; 2]),
                        Some(shape),
                        0.12,
                    )?);
                }
            }
        }
        "dense" => {
            add(
                &mut world,
                [0.0, -0.5],
                BodyMode2d::Static,
                Some(box_shape([16.0, 0.5])),
                0.4,
            )?;
            for x in [-16.5, 16.5] {
                add(
                    &mut world,
                    [x, 8.5],
                    BodyMode2d::Static,
                    Some(box_shape([0.5, 9.0])),
                    0.3,
                )?;
            }
            for i in 0..648 {
                let position = [
                    (i % 36) as f64 * 0.895 - 15.65,
                    (i / 36) as f64 * 0.895 + 0.44,
                ];
                let shape = if i % 9 == 0 {
                    box_shape([0.45; 2])
                } else {
                    ball
                };
                moving.push(add(
                    &mut world,
                    position,
                    dynamic(i, [(i % 7) as f64 * 0.08, 0.0]),
                    Some(shape),
                    (i % 5) as f64 * 0.2,
                )?);
            }
        }
        "bounce" => {
            for lane in 0_usize..4 {
                let x = lane as f64 * 6.0;
                let floor = if lane.is_multiple_of(2) {
                    BodyMode2d::Static
                } else {
                    BodyMode2d::Kinematic {
                        velocity: Velocity2d {
                            linear: [0.03, -0.06],
                            angular: 0.0,
                        },
                    }
                };
                add(
                    &mut world,
                    [x, -0.5],
                    floor,
                    Some(box_shape([2.5, 0.5])),
                    [0.0, 0.4, 0.86, 1.0][lane],
                )?;
                let shape = if lane == 3 {
                    box_shape([0.45; 2])
                } else {
                    ball
                };
                moving.push(add(
                    &mut world,
                    [x, 2.0],
                    dynamic(lane, [0.0; 2]),
                    Some(shape),
                    0.86,
                )?);
            }
        }
        _ => return Err("unknown fixture".into()),
    }
    Ok((world, moving))
}

fn mix(hash: &mut u64, value: u64) {
    *hash = (*hash ^ value).wrapping_mul(0x100000001b3);
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [name, mode, count, sample, workers @ ..] = args.as_slice() else {
        return Err(
            "usage: physics_materials FIXTURE MODE TICKS timing|replay [SOLVER_WORKERS]".into(),
        );
    };
    let mut pool = workers
        .first()
        .map(|n| {
            Ok::<_, Box<dyn Error>>(PhysicsExecutor2d::new(
                n.parse()?,
                PhysicsExecutionConfig2d {
                    angular_geometry: false,
                    velocity_islands: true,
                },
            )?)
        })
        .transpose()?;
    let ticks = count.parse::<usize>()?;
    let (mut world, ids) = fixture(name)?;
    inputs::configure(&mut world, mode)?;
    let mut hash = 0xcbf29ce484222325;
    if sample == "timing" {
        print!("tick,step_ns,input_ns,physical,points,prepare_ns");
        if pool.is_some() {
            print!(",velocity_ns,islands,batches,fallbacks");
        }
        println!();
    } else if sample != "replay" {
        return Err("unknown sampling mode".into());
    }
    for i in 0..ticks {
        let t = Instant::now();
        inputs::apply(
            &mut world,
            &ids,
            mode,
            if i % 2 == 0 { 0.025 } else { -0.025 },
        )?;
        let input = t.elapsed().as_nanos();
        if sample == "timing" {
            let (r, times) = if let Some(pool) = &mut pool {
                world.step_with_executor_profiled(pool)?
            } else {
                world.step_profiled()?
            };
            black_box(r);
            print!(
                "{},{},{input},{},{},{}",
                r.tick,
                times.total.as_nanos(),
                r.detected.physical_manifolds,
                r.prepared_points,
                times.prepare.as_nanos()
            );
            if pool.is_some() {
                print!(
                    ",{},{},{},{}",
                    times.velocity.as_nanos(),
                    r.solver.islands,
                    r.solver.batches,
                    r.solver.fallbacks
                );
            }
            println!();
        } else {
            let r = if let Some(pool) = &mut pool {
                world.step_with_executor(pool)?
            } else {
                world.step()?
            };
            for count in [
                r.detected.physical_manifolds,
                r.prepared_points,
                r.cache_hits,
                r.cache_misses,
                r.cache_rejected,
            ] {
                mix(&mut hash, count as u64);
            }
            for (_, body) in world.bodies() {
                let values = body
                    .pose
                    .position
                    .into_iter()
                    .chain([body.pose.angle])
                    .chain(body.velocity.linear)
                    .chain([body.velocity.angular]);
                for value in values {
                    mix(&mut hash, value.to_bits());
                }
            }
            println!("{},{hash:016x}", r.tick);
        }
    }
    Ok(())
}
