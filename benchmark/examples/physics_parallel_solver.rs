//! Headless replay and timing for independent velocity components.

#[path = "../../experiments/physics-parallel-solver/fixtures.rs"]
mod fixtures;

use std::error::Error;
use std::fmt::Write;

use fixtures::{SCENES, Scene};
use gamorama5000_engine::physics::{
    PhysicsExecutionConfig2d, PhysicsExecutor2d, SensorTransition2d,
};

struct Motion {
    digest: u64,
    max_speed: f64,
    max_angular: f64,
    kinetic: f64,
    depth: f64,
    center: [f64; 2],
    max_displacement: f64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [name, count, height, hz, iterations, ticks, workers, mode] = args.as_slice() else {
        return Err("use SCENE COUNT HEIGHT HZ ITERATIONS TICKS WORKERS serial|geometry|solver|both|observe".into());
    };
    if !SCENES.contains(&name.as_str()) {
        return Err("unknown solver scene".into());
    }
    let config = PhysicsExecutionConfig2d {
        angular_geometry: matches!(mode.as_str(), "geometry" | "both"),
        velocity_islands: matches!(mode.as_str(), "solver" | "both" | "observe"),
    };
    let mut scene = Scene::new(
        name,
        count.parse()?,
        height.parse()?,
        hz.parse()?,
        iterations.parse()?,
    )?;
    let mut executor = match mode.as_str() {
        "serial" => None,
        "geometry" | "solver" | "both" | "observe" | "graph" => {
            Some(PhysicsExecutor2d::new(workers.parse()?, config)?)
        }
        _ => return Err("unknown solver execution mode".into()),
    };
    let observe = mode == "observe";
    scene.world.set_detailed_contact_tracking(observe);
    scene.world.set_contact_tracking(observe);
    if let Some(pool) = &mut executor {
        pool.set_island_inspection(observe || mode == "graph");
    }
    let ticks = ticks.parse::<usize>()?;
    if mode == "graph" {
        let pool = executor.as_mut().unwrap();
        for _ in 0..ticks.max(1) {
            scene.prepare_tick()?;
            scene.world.step_with_executor(pool)?;
        }
        let bodies: Vec<_> = scene.world.bodies().map(|(id, _)| id).collect();
        println!("island,a,b,points");
        for group in pool.inspected_contacts() {
            let [a, b] = std::array::from_fn(|i| {
                if group.dynamic[i] {
                    bodies
                        .iter()
                        .position(|&body| body == group.bodies[i])
                        .unwrap() as isize
                } else {
                    -1
                }
            });
            println!("{},{a},{b},{}", group.island, group.points);
        }
        return Ok(());
    }
    let warmup = 24;
    println!(
        "attempt,commit,step_ns,prepare_ns,match_ns,warm_ns,velocity_ns,position_ns,refresh_ns,lifecycle_ns,detail_ns,network_ns,ccd_prepare_ns,ccd_velocity_ns,ccd_observe_ns,ccd_toi_ns,graph_ns,gather_ns,dispatch_ns,wait_ns,worker_ns,peak_worker_ns,scatter_ns,physical,points,velocity_work,cache_hits,corrections,impacts,advances,angular_samples,geometry_tasks,ccd_work,sensor_transitions,sensor_gaps,islands,largest,largest_points,batches,fallbacks,parallel_points,peak_batch_points,inspect,bytes,stack_bytes,digest,max_speed,max_angular,kinetic,max_contact_depth,center_drift,max_displacement,outcome"
    );
    let initial: Vec<_> = scene.world.bodies().map(|(_, b)| b.pose.position).collect();
    let center = state(&scene, false, &initial).center;
    let mut line = String::new();
    for attempt in 0..ticks + warmup {
        scene.prepare_tick()?;
        let start = std::time::Instant::now();
        let step = if let Some(pool) = &mut executor {
            scene.world.step_with_executor_profiled(pool)
        } else {
            scene.world.step_profiled()
        };
        let wall = start.elapsed();
        if attempt < warmup {
            continue;
        }
        let (report, t, outcome) = match step {
            Ok((report, timings)) => (report, timings, String::from("ok")),
            Err(error) => {
                let mut report = gamorama5000_engine::physics::StepReport::default();
                report.ccd = scene.world.failed_ccd_work().unwrap_or_default();
                (
                    report,
                    Default::default(),
                    error.to_string().replace(',', " "),
                )
            }
        };
        let a = report.solver;
        let b = report.ccd.solver;
        let u = t.solver;
        let v = t.ccd.solver;
        let Motion {
            digest,
            max_speed,
            max_angular,
            kinetic,
            depth,
            center: now,
            max_displacement,
        } = state(&scene, observe, &initial);
        line.clear();
        write!(
            line,
            "{},{}",
            attempt - warmup,
            scene.world.completed_ticks()
        )?;
        let times = [
            wall,
            t.prepare,
            t.cache_matching,
            t.warm_start,
            t.velocity,
            t.position,
            t.cache_refresh,
            t.event_preparation + t.event_publication,
            t.detailed_contacts,
            t.ccd.touching_network,
            t.ccd.constraint_preparation,
            t.ccd.velocity_solve,
            t.ccd.impact_observations,
            t.ccd.time_of_impact,
            u.graph + v.graph,
            u.gather + v.gather,
            u.dispatch + v.dispatch,
            u.wait + v.wait,
            u.worker_sum + v.worker_sum,
            u.worker_peak.max(v.worker_peak),
            u.scatter + v.scatter,
        ];
        for elapsed in times {
            write!(line, ",{}", elapsed.as_nanos())?;
        }
        let counts = [
            report.detected.physical_manifolds,
            report.prepared_points,
            report.velocity_work,
            report.cache_hits,
            report.correction_points,
            report.ccd.impacts,
            report.ccd.advances,
            report.ccd.angular_samples,
            report.ccd.parallel.tasks,
            report.ccd.velocity_work,
            report.sensors.transitions,
            scene
                .world
                .sensor_observation_batches()
                .flat_map(|b| b.observations)
                .filter(|event| event.transition == SensorTransition2d::CoverageLost)
                .count(),
            a.islands + b.islands,
            a.largest_island_bodies.max(b.largest_island_bodies),
            a.largest_island_points.max(b.largest_island_points),
            a.batches + b.batches,
            a.fallbacks + b.fallbacks,
            a.parallel_points + b.parallel_points,
            a.peak_batch_points.max(b.peak_batch_points),
            a.inspections + b.inspections,
            executor
                .as_ref()
                .map_or(0, PhysicsExecutor2d::solver_reserved_bytes),
            executor
                .as_ref()
                .map_or(0, |p| p.geometry_storage().requested_stack_bytes),
        ];
        for value in counts {
            write!(line, ",{value}")?;
        }
        let drift = (now[0] - center[0]).hypot(now[1] - center[1]);
        println!(
            "{line},{digest:016x},{max_speed:.9},{max_angular:.9},{kinetic:.9},{depth:.9},{drift:.9},{max_displacement:.9},{outcome}"
        );
    }
    Ok(())
}

fn state(scene: &Scene, observe: bool, initial: &[[f64; 2]]) -> Motion {
    let world = &scene.world;
    let mut hash = 0xcbf29ce484222325_u64;
    let mut mix = |bits| {
        hash ^= bits;
        hash = hash.wrapping_mul(0x100000001b3);
    };
    let mut speed: f64 = 0.;
    let mut angular: f64 = 0.;
    let mut energy: f64 = 0.;
    let mut depth: f64 = 0.;
    let mut total_mass = 0.;
    let mut center = [0.; 2];
    let mut max_displacement: f64 = 0.;
    for ((_, body), &[x0, y0]) in world.bodies().zip(initial) {
        for f in body
            .pose
            .position
            .into_iter()
            .chain([body.pose.angle])
            .chain(body.velocity.linear)
            .chain([body.velocity.angular])
        {
            mix(f.to_bits());
        }
        if let Some(mass) = body.mass {
            let [x, y] = body.velocity.linear;
            speed = speed.max(x.hypot(y));
            angular = angular.max(body.velocity.angular.abs());
            energy +=
                0.5 * (mass.mass * (x * x + y * y) + body.inertia * body.velocity.angular.powi(2));
            total_mass += mass.mass;
            let [x, y] = body.pose.position;
            center[0] += mass.mass * x;
            center[1] += mass.mass * y;
            max_displacement = max_displacement.max((x - x0).hypot(y - y0));
        }
    }
    for batch in world.ccd_impact_batches() {
        for impact in batch.impacts {
            mix(impact.fraction.to_bits());
            mix(impact.sequence as u64);
            for f in impact.manifold.normal {
                mix(f.to_bits());
            }
            for p in impact.point_motion() {
                if let Some(j) = p.solved_impulse {
                    for f in [j.normal, j.tangent, j.target_normal_speed] {
                        mix(f.to_bits());
                    }
                }
            }
        }
    }
    for batch in world.sensor_observation_batches() {
        for event in batch.observations {
            mix(event.fraction.to_bits());
            mix(event.transition as u64);
        }
    }
    if observe {
        for batch in world.detailed_contact_batches() {
            for contact in batch.contacts {
                for point in contact.manifold.points() {
                    depth = depth.max(-point.separation);
                }
                for byte in format!("{contact:?}").bytes() {
                    mix(u64::from(byte));
                }
            }
            for byte in format!("{:?}", batch.ended).bytes() {
                mix(u64::from(byte));
            }
        }
        for batch in world.contact_batches() {
            for byte in format!("{batch:?}").bytes() {
                mix(u64::from(byte));
            }
        }
    }
    Motion {
        digest: hash,
        max_speed: speed,
        max_angular: angular,
        kinetic: energy,
        depth,
        center: center.map(|v| v / total_mass.max(f64::MIN_POSITIVE)),
        max_displacement,
    }
}
