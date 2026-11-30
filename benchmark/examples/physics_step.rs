//! Headless timings of successful, evolving production simulation steps.

use std::error::Error;
use std::hint::black_box;
use std::io::{self, Write};

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsWorld2d,
    Pose2d, Shape2d, Velocity2d,
};

const STEPS: usize = 8;
const SCENARIOS: &[&str] = &[
    "free",
    "sparse",
    "mostly-static",
    "coherent",
    "pairs",
    "chain",
    "stack",
    "mixed",
    "moderate",
];

fn setup(fixture: &str, count: usize) -> Result<(PhysicsWorld2d, BodyId), Box<dyn Error>> {
    let is_stack = fixture == "stack";
    let mut world = PhysicsWorld2d::new()?;
    let total = count + usize::from(is_stack);
    world.reserve_bodies(total)?;
    if fixture != "free" {
        world.reserve_colliders(total)?;
    }
    let mut first = None;
    for i in 0..total {
        let side = count.isqrt() + 1;
        let spacing = if fixture == "moderate" { 0.823 } else { 2.51 };
        let jitter = (i % 19) as f64 * 0.0071;
        let mut position = [
            (i % side) as f64 * spacing + jitter,
            (i / side) as f64 * spacing + jitter * 0.73,
        ];
        let mut angle = 0.0;
        let mut v = [(i % 7) as f64 * 0.372, -((i % 11) as f64) * 0.24];
        let mut shape = Shape2d::Circle {
            radius: 0.29 + (i % 7) as f64 * 0.023,
        };
        match fixture {
            "coherent" => v = [0.78, -0.42],
            "pairs" => {
                let pair = i / 2;
                let lane = usize::from(i % 2 == 1);
                position = [
                    (pair % side) as f64 * 3.0 + lane as f64 * 0.999,
                    (pair / side) as f64 * 2.6,
                ];
                v = [if lane == 0 { 0.35 } else { -0.15 }, 0.0];
                shape = Shape2d::Circle { radius: 0.5 };
            }
            "chain" => {
                position = [i as f64 * 0.999, 0.0];
                v = [
                    ((i % 7) as f64 - 3.0) * 0.08,
                    ((i % 5) as f64 - 2.0) * 0.035,
                ];
                shape = Shape2d::Box {
                    half_extents: [0.5; 2],
                };
            }
            "stack" => {
                v = [0.0; 2];
                (position, shape) = if i == 0 {
                    (
                        [0.0, -0.5],
                        Shape2d::Box {
                            half_extents: [24.0, 0.5],
                        },
                    )
                } else {
                    (
                        [0.0, 0.499 + 0.999 * (i - 1) as f64],
                        Shape2d::Box {
                            half_extents: [0.5; 2],
                        },
                    )
                };
            }
            "mixed" => {
                let radius = if i.is_multiple_of(97) {
                    5.9
                } else {
                    0.23 + (i % 17) as f64 * 0.097
                };
                if i.is_multiple_of(2) {
                    angle = (i % 31) as f64 * 0.027;
                    shape = Shape2d::Box {
                        half_extents: [radius, 0.371 * radius],
                    };
                } else {
                    shape = Shape2d::Circle { radius };
                }
            }
            "moderate" => {
                v = [0.2, -0.03];
                shape = Shape2d::Circle { radius: 0.49 };
            }
            _ => {}
        }
        let velocity = Velocity2d {
            linear: v,
            angular: 0.0,
        };
        let mode = match fixture {
            "stack" if i == 0 => BodyMode2d::Static,
            "mostly-static" if !i.is_multiple_of(10) => BodyMode2d::Static,
            "mixed" if i.is_multiple_of(5) => BodyMode2d::Static,
            "mixed" if i.is_multiple_of(7) => BodyMode2d::Kinematic { velocity },
            _ => BodyMode2d::Dynamic {
                velocity,
                mass: MassProperties2d {
                    mass: 1.0,
                    bare_inertia: 1.0,
                },
            },
        };
        let id = world.create_body(BodyDesc2d {
            pose: Pose2d { position, angle },
            mode,
        })?;
        first.get_or_insert(id);
        if fixture != "free" {
            let mut desc = ColliderDesc2d::new(shape);
            desc.sensor = fixture == "mixed" && i.is_multiple_of(13);
            world.attach_collider(id, desc)?;
        }
    }
    Ok((world, first.expect("supported fixtures are nonempty")))
}

fn momentum(world: &PhysicsWorld2d) -> [f64; 2] {
    let mut sum = [0.0; 2];
    for (_, b) in world.bodies() {
        if let Some(mass) = b.mass {
            for (p, v) in sum.iter_mut().zip(b.velocity.linear) {
                *p += mass.mass * v;
            }
        }
    }
    sum
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [fixture, count] = args.as_slice() else {
        return Err("usage: physics_step FIXTURE BODY_TARGET".into());
    };
    let n = count.parse::<usize>()?;
    if !SCENARIOS.contains(&fixture.as_str())
        || (if fixture == "stack" {
            !matches!(n, 5 | 10)
        } else {
            !matches!(n, 1000 | 10000 | 100000)
                || (n == 100000 && !matches!(fixture.as_str(), "free" | "sparse"))
        })
    {
        return Err("unsupported bounded scenario".into());
    }
    let (mut world, first) = setup(fixture, n)?;
    let initial = world.body(first)?;
    let expected_momentum = !matches!(fixture.as_str(), "mixed" | "mostly-static" | "stack");
    let before = expected_momentum.then(|| momentum(&world));
    let mut output = io::BufWriter::new(io::stdout().lock());
    writeln!(output, "case,{fixture},{n}")?;
    writeln!(
        output,
        "sample_columns,tick,phase,preflight_ns,forces_ns,geometry_ns,maintenance_ns,traversal_ns,ordering_ns,narrow_ns,prepare_ns,matching_ns,warm_ns,velocity_ns,integration_ns,position_ns,refresh_ns,publication_ns,total_ns,bodies,colliders,candidates,physical,sensor,points,rows,velocity_work,position_checks,corrections,cache_checks,hits,misses,rejected,invalidated,visits,escapes,height,bodies_live,bodies_reserved,colliders_live,colliders_reserved,geometry_live,geometry_reserved,tree_live,tree_reserved,output_live,output_reserved,detection_scratch,supply_order_bytes,rollback_live,rollback_reserved,solver_live,solver_reserved,cache_live,cache_reserved,scratch_grew"
    )?;
    for step in 0..STEPS {
        let phase = match step {
            0 => "cold",
            1 | 2 => "warmup",
            _ => "steady",
        };
        let (r, t) = world.step_profiled()?;
        black_box(r);
        assert_eq!(r.tick, step as u64 + 1);
        assert_eq!(
            r.detected.physical_manifolds
                + r.detected.sensor_manifolds
                + r.detected.narrow_rejections,
            r.detected.candidates
        );
        assert_eq!(
            r.cache_hits + r.cache_misses + r.cache_rejected,
            r.prepared_points
        );
        assert_eq!(r.velocity_work, r.prepared_points * 8);
        let (b, c) = (world.body_storage(), world.collider_storage());
        let d = r.detected.storage;
        let s = r.storage;
        write!(output, "sample,{},{phase}", r.tick)?;
        for duration in [
            t.preflight,
            t.forces,
            t.detection.geometry_refresh,
            t.detection.tree_maintenance,
            t.detection.traversal,
            t.detection.ordering,
            t.detection.narrow_phase,
            t.prepare,
            t.cache_matching,
            t.warm_start,
            t.velocity,
            t.integration,
            t.position,
            t.cache_refresh,
            t.publication,
            t.total,
        ] {
            write!(output, ",{}", duration.as_nanos())?;
        }
        for value in [
            r.bodies,
            r.colliders,
            r.detected.candidates,
            r.detected.physical_manifolds,
            r.detected.sensor_manifolds,
            r.detected.points,
            r.prepared_points,
            r.velocity_work,
            r.position_geometry_checks,
            r.correction_points,
            r.cache_geometry_checks,
            r.cache_hits,
            r.cache_misses,
            r.cache_rejected,
            r.cache_invalidated,
            r.detected.node_visits as usize,
            r.detected.escaped_reinsertions,
            r.detected.tree_height as usize,
            b.live_record_bytes + b.slot_bytes,
            b.reserved_bytes,
            c.live_record_bytes + c.slot_bytes,
            c.reserved_bytes,
            d.geometry_live,
            d.geometry_reserved,
            d.tree_live,
            d.tree_reserved,
            d.output_live,
            d.output_reserved,
            d.scratch_reserved,
            r.detected.bulk_order_bytes,
            s.rollback_live,
            s.rollback_reserved,
            s.constraint_live,
            s.constraint_reserved,
            s.cache_live,
            s.cache_reserved,
            usize::from(r.scratch_grew),
        ] {
            write!(output, ",{value}")?;
        }
        writeln!(output)?;
    }
    assert_eq!(world.completed_ticks(), STEPS as u64);
    let dt = world.step_config().interval_seconds();
    if let Some(before) = before {
        let after = momentum(&world);
        let absolute = 1e-9 * (n as f64).max(1.0);
        assert!((after[0] - before[0]).abs() <= absolute);
        assert!((after[1] - before[1] + 9.81 * n as f64 * dt * STEPS as f64).abs() <= absolute);
    }
    if fixture == "free" {
        let finished = world.body(first)?;
        let time = STEPS as f64 * dt;
        let expected = initial.pose.position[1] + initial.velocity.linear[1] * time
            - 9.81 * dt * dt * (STEPS * (STEPS + 1)) as f64 * 0.5;
        assert!((finished.pose.position[1] - expected).abs() < 1e-12);
    }
    assert!(world.bodies().all(|(_, b)| {
        b.pose
            .position
            .into_iter()
            .chain(b.velocity.linear)
            .all(f64::is_finite)
            && b.pose.angle.is_finite()
            && b.velocity.angular.is_finite()
            && (b.kind == BodyKind::Dynamic || b.inverse_mass() == 0.0)
    }));
    let detected = world.detect_collisions()?;
    let final_pairs = detected.candidates.len();
    let final_manifolds = detected.contacts.len();
    world.validate_collision_index()?;
    writeln!(
        output,
        "audit,{STEPS},{final_pairs},{final_manifolds},{}",
        usize::from(expected_momentum)
    )?;
    writeln!(output, "complete")?;
    output.flush()?;
    Ok(())
}
