//! Deterministic tunneling matrix and sustained release CCD workloads.

#[path = "physics_ccd_support/matrix.rs"]
mod matrix;

use gamorama5000_engine::physics::ccd::CcdConfig2d;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError, PhysicsWorld2d,
    Pose2d, Shape2d, StepConfig2d, Velocity2d,
};
use std::error::Error;
use std::io::{self, BufWriter, Write};
use std::time::Instant;

fn world(hz: u32) -> Result<PhysicsWorld2d, PhysicsError> {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: hz,
        gravity: [0.0; 2],
        velocity_iterations: 16,
        ..StepConfig2d::default()
    })
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}
fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}
fn pose(position: [f64; 2]) -> Pose2d {
    Pose2d {
        position,
        angle: 0.0,
    }
}
fn velocity(linear: [f64; 2]) -> Velocity2d {
    Velocity2d {
        linear,
        angular: 0.0,
    }
}
fn dynamic(mass: f64, linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: velocity(linear),
        mass: MassProperties2d {
            mass,
            bare_inertia: 1.0,
        },
    }
}

fn add(
    world: &mut PhysicsWorld2d,
    pose: Pose2d,
    shape: Shape2d,
    mode: BodyMode2d,
    restitution: f64,
) -> Result<BodyId, PhysicsError> {
    let body = world.create_body(BodyDesc2d { pose, mode })?;
    let mut collider = ColliderDesc2d::new(shape);
    collider.material.friction = 0.0;
    collider.material.restitution = restitution;
    world.attach_collider(body, collider)?;
    Ok(body)
}

struct Reset {
    id: BodyId,
    pose: Pose2d,
    velocity: Velocity2d,
}

fn workload(name: &str, enabled: bool) -> Result<(PhysicsWorld2d, Vec<Reset>), Box<dyn Error>> {
    let mut w = world(60)?;
    w.set_solver_iterations(8, 3)?;
    let mut reset = Vec::new();
    match name {
        "idle-large" | "one-large" | "many" | "factory" | "factory-detail" => {
            let factory = matches!(name, "factory" | "factory-detail");
            let large = matches!(name, "idle-large" | "one-large");
            let lanes = if large {
                1
            } else if factory {
                384
            } else {
                192
            };
            if large {
                for i in 0..10_000 {
                    let at = pose([f64::from(i % 100) * 1.6, 20.0 + f64::from(i / 100) * 1.6]);
                    add(
                        &mut w,
                        at,
                        if i % 2 == 0 {
                            disk(0.2)
                        } else {
                            rect(0.3, 0.45)
                        },
                        BodyMode2d::Static,
                        0.4,
                    )?;
                }
            }
            for i in 0..lanes {
                let y = f64::from(i) * 2.5;
                let probe = pose([-2.0, y]);
                let speed = if name == "idle-large" { 0.0 } else { 240.0 };
                let ccd_flag = enabled && (!factory || i % 3 == 0);
                let probe_shape = if !factory || i % 2 == 0 {
                    disk(0.25)
                } else {
                    rect(0.25, 0.3)
                };
                let a = add(&mut w, probe, probe_shape, dynamic(1.0, [speed, 0.0]), 0.7)?;
                w.set_body_ccd(a, ccd_flag)?;
                reset.push(Reset {
                    id: a,
                    pose: probe,
                    velocity: velocity([speed, 0.0]),
                });
                let at = pose([0.0, y]);
                if factory && i % 2 == 0 {
                    let linear = [-40.0, 0.0];
                    let b = add(
                        &mut w,
                        at,
                        rect(0.05, 0.7),
                        BodyMode2d::Kinematic {
                            velocity: velocity(linear),
                        },
                        0.7,
                    )?;
                    reset.push(Reset {
                        id: b,
                        pose: at,
                        velocity: velocity(linear),
                    });
                } else {
                    add(
                        &mut w,
                        at,
                        if factory && i % 3 == 1 {
                            disk(0.05)
                        } else {
                            rect(0.05, 0.7)
                        },
                        BodyMode2d::Static,
                        0.7,
                    )?;
                }
                if factory {
                    // A persistent side contact in every lane beside the moving parts.
                    add(&mut w, pose([5.0, y]), disk(0.25), BodyMode2d::Static, 0.0)?;
                    add(
                        &mut w,
                        pose([5.5, y]),
                        disk(0.25),
                        dynamic(1.0, [0.0; 2]),
                        0.0,
                    )?;
                }
            }
            w.set_detailed_contact_tracking(name == "factory-detail");
        }
        "rebounds" | "reject" => {
            for x in [-1.0, 1.0] {
                add(
                    &mut w,
                    pose([x, 0.0]),
                    rect(0.05, 3.0),
                    BodyMode2d::Static,
                    1.0,
                )?;
            }
            let at = pose([0.0; 2]);
            let linear = [840.0, 0.0];
            let id = add(&mut w, at, disk(0.15), dynamic(1.0, linear), 1.0)?;
            w.set_body_ccd(id, enabled)?;
            reset.push(Reset {
                id,
                pose: at,
                velocity: velocity(linear),
            });
            if name == "reject" {
                let mut config = CcdConfig2d::default();
                config.max_advances = 2;
                w.set_ccd_config(config)?;
            }
        }
        _ => return Err("unknown CCD performance fixture".into()),
    }
    Ok((w, reset))
}

fn timings(name: &str, enabled: bool, count: usize) -> Result<(), Box<dyn Error>> {
    let (mut w, reset) = workload(name, enabled)?;
    let mut output = BufWriter::new(io::stdout().lock());
    let unavailable = [""; 15].join(",");
    writeln!(
        output,
        "sample,ns,sweep_setup_ns,sweep_traverse_ns,toi_ns,resolve_ns,advance_ns,discrete_sync_ns,visits,candidates,toi_tests,island_checks,sweeps,advances,impacts,rotation,reserved_bytes,rejected"
    )?;
    for tick in 0..count {
        for input in &reset {
            w.teleport(input.id, input.pose)?;
            w.set_velocity(input.id, input.velocity)?;
        }
        let t = Instant::now();
        match w.step_profiled() {
            Ok((step, timing)) => {
                let c = step.ccd;
                let times = timing.ccd;
                writeln!(
                    output,
                    "{tick},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},0",
                    timing.total.as_nanos(),
                    times.preparation.as_nanos(),
                    times.traversal.as_nanos(),
                    times.time_of_impact.as_nanos(),
                    times.resolution.as_nanos(),
                    times.advancement.as_nanos(),
                    (timing.detection.geometry_refresh + timing.detection.tree_maintenance)
                        .as_nanos(),
                    c.tree_visits,
                    c.candidates,
                    c.toi_tests,
                    c.island_checks,
                    c.sweeps,
                    c.advances,
                    c.impacts,
                    c.rotating_candidates,
                    c.reserved_bytes
                )?;
            }
            Err(PhysicsError::SimulationLimit("CCD impact advances"))
                if name == "reject" && enabled =>
            {
                writeln!(output, "{tick},{},{unavailable},1", t.elapsed().as_nanos())?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "matrix" => matrix::run(),
        [mode, fixture, policy, count]
            if mode == "timing" && matches!(policy.as_str(), "off" | "ccd") =>
        {
            timings(fixture, policy == "ccd", count.parse()?)
        }
        _ => Err("usage: physics_ccd matrix | timing FIXTURE off|ccd SAMPLES".into()),
    }
}
