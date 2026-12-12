//! Reproducible continuous sensor and world branch workloads.

use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, SensorTransition2d, Shape2d, StepConfig2d, Velocity2d,
};
use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

fn world(hz: u32, gravity: [f64; 2]) -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: hz,
        gravity,
        velocity_iterations: 16,
        ..StepConfig2d::default()
    })
    .unwrap()
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}

fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}

fn moving(linear: [f64; 2], angular: f64, is_dynamic: bool) -> BodyMode2d {
    let velocity = Velocity2d { linear, angular };
    if is_dynamic {
        BodyMode2d::Dynamic {
            velocity,
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        }
    } else {
        BodyMode2d::Kinematic { velocity }
    }
}

fn add(
    w: &mut PhysicsWorld2d,
    at: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
    sensor: bool,
) -> (BodyId, ColliderId) {
    let body = w
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: at,
                angle: 0.0,
            },
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.sensor = sensor;
    desc.material.restitution = 1.0;
    desc.material.friction = 0.6;
    (body, w.attach_collider(body, desc).unwrap())
}

fn matrix() {
    println!(
        "hz,geometry,case,width_a,width_b,travel_a,travel_b,offset,expected,actual,entry_error,exit_error,candidates,rejected"
    );
    for hz in [30, 60, 120, 240] {
        let rate = f64::from(hz);
        for geometry in 0..4 {
            for i in 0..48 {
                let mut w = world(hz, [0.0; 2]);
                let circle_a = geometry < 2;
                let circle_b = geometry % 2 == 0;
                let a = [0.005, 0.018, 0.06, 0.25][i % 4];
                let b = [0.006, 0.02, 0.15, 0.21][i / 4 % 4];
                let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
                let sensor_travel = [-0.55, 0.0, 0.45][i / 16];
                let other_travel = [2.2, 4.0, 8.0][i / 4 % 3];
                let sum = a + b;
                let y = [0.0, sum * 0.98, sum, sum * 1.02][i / 3 % 4];
                let (shape_a, shape_b) = (
                    if circle_a { disk(a) } else { rect(a, a) },
                    if circle_b { disk(b) } else { rect(b, b) },
                );
                let reach = match (circle_a, circle_b) {
                    (true, true) if y < sum => sum * (1.0_f64 - (y / sum).powi(2)).sqrt(),
                    (false, false) if y < sum => sum,
                    (true, false) if y < sum => {
                        b + (a * a - (y - b).max(0.0).powi(2)).max(0.0).sqrt()
                    }
                    (false, true) if y < sum => {
                        a + (b * b - (y - a).max(0.0).powi(2)).max(0.0).sqrt()
                    }
                    _ => 0.0,
                };
                let from = [-1.5, -0.18, 0.0][i % 3];
                let expected = if reach == 0.0 {
                    Vec::new()
                } else {
                    expected_events(from, other_travel - sensor_travel, reach)
                };
                let (_, zone) = add(
                    &mut w,
                    [0.0; 2],
                    shape_a,
                    moving([dir * sensor_travel * rate, 0.0], 0.0, false),
                    true,
                );
                add(
                    &mut w,
                    [dir * from, y],
                    shape_b,
                    moving([dir * other_travel * rate, 0.0], 0.0, true),
                    false,
                );
                w.set_sensor_continuous(zone, true).unwrap();
                let result = w.step();
                let actual: Vec<_> = w
                    .sensor_observation_batches()
                    .flat_map(|b| b.observations)
                    .map(|e| (e.transition, e.fraction))
                    .collect();
                let mut errors = [f64::NAN; 2];
                for ((kind, at), (_, when)) in expected
                    .iter()
                    .zip(&actual)
                    .filter(|((e, _), (a, _))| e == a)
                {
                    errors[usize::from(*kind == SensorTransition2d::Exit)] = (at - when).abs();
                }
                let describe = |entries: &[(SensorTransition2d, f64)]| {
                    entries
                        .iter()
                        .map(|(kind, at)| format!("{kind:?}@{at:.12}"))
                        .collect::<Vec<_>>()
                        .join("|")
                };
                println!(
                    "{hz},{geometry},{i},{a},{b},{sensor_travel},{other_travel},{y},{},{},{},{},{},{}",
                    describe(&expected),
                    describe(&actual),
                    errors[0],
                    errors[1],
                    result.as_ref().map_or(0, |r| r.sensors.candidates),
                    result
                        .err()
                        .map_or_else(String::new, |e| e.to_string().replace(',', " "))
                );
            }
        }
    }
}

fn expected_events(from: f64, travel: f64, radius: f64) -> Vec<(SensorTransition2d, f64)> {
    let start = (-radius - from) / travel;
    let end = (radius - from) / travel;
    if end <= 0.0 || start >= 1.0 {
        return Vec::new();
    }
    let mut result = vec![(SensorTransition2d::Enter, start.max(0.0))];
    if end <= 1.0 {
        result.push((SensorTransition2d::Exit, end));
    }
    result
}

fn machinery(w: &mut PhysicsWorld2d, x: f64, y: f64) {
    add(
        w,
        [x, y],
        rect(1.65, 0.04),
        moving([0.1, 0.0], 65.0, false),
        false,
    );
    let (id, _) = add(
        w,
        [x + 0.9, y + 0.75],
        disk(0.11),
        moving([0.0; 2], 0.0, true),
        false,
    );
    w.set_body_ccd(id, true).unwrap();
}

fn factory(w: &mut PhysicsWorld2d, rows: i32, continuous: bool) {
    for i in 0..rows {
        let y = f64::from(i) * 9.0;
        let (_, zone) = add(
            w,
            [-1.1, y + 0.35],
            rect(0.06, 0.65),
            BodyMode2d::Static,
            true,
        );
        if continuous {
            w.set_sensor_continuous(zone, true).unwrap();
        }
        add(w, [0.0, y], disk(0.25), BodyMode2d::Static, false);
        add(w, [1.3, y], rect(0.06, 1.25), BodyMode2d::Static, false);
        machinery(w, 0.0, y + 4.0);
    }
}

fn launch(w: &mut PhysicsWorld2d, linear: [f64; 2]) -> BodyId {
    let (projectile, _) = add(w, [-2.1, 0.3], disk(0.15), moving(linear, 0.0, true), false);
    w.set_body_ccd(projectile, true).unwrap();
    projectile
}

fn prediction() -> Result<(), PhysicsError> {
    let mut live = world(60, [0.0; 2]);
    factory(&mut live, 3, true);
    live.set_detailed_contact_tracking(true);
    let snapshot = live.capture_snapshot()?;
    let mut first = snapshot.fork()?;
    let projectile = launch(&mut first.world, [220.0, 0.0]);
    let predicted = replay(&mut first.world, projectile)?;
    assert_eq!(live.completed_ticks(), snapshot.info().tick);
    assert_eq!(live.body_count(), snapshot.info().bodies);
    drop(first);
    let actual_id = launch(&mut live, [220.0, 0.0]);
    let actual = replay(&mut live, actual_id)?;
    assert_eq!(predicted, actual);
    let mut divergent = snapshot.fork()?;
    let other = launch(&mut divergent.world, [220.0, 0.0]);
    divergent.world.apply_impulse(other, [0.0, -7.0])?;
    let changed = replay(&mut divergent.world, other)?;
    assert_ne!(predicted, changed);
    println!("tick,prediction,actual,changed");
    for (i, ((a, b), c)) in predicted.iter().zip(&actual).zip(&changed).enumerate() {
        println!("{},{a},{b},{c}", i + 1);
    }
    Ok(())
}

fn replay(w: &mut PhysicsWorld2d, projectile: BodyId) -> Result<Vec<String>, PhysicsError> {
    let mut trace = Vec::new();
    for _ in 0..120 {
        let r = w.step()?;
        let b = w.body(projectile)?;
        let mut hash = 0xcbf29ce484222325_u64;
        let mut mix = |value: u64| hash = (hash ^ value).wrapping_mul(0x100000001b3);
        for (_, b) in w.bodies() {
            for v in b
                .pose
                .position
                .into_iter()
                .chain([b.pose.angle])
                .chain(b.velocity.linear)
                .chain([b.velocity.angular])
                .chain(b.force.linear)
                .chain([b.force.torque])
            {
                mix(v.to_bits());
            }
        }
        for entry in w.ccd_impact_batches().flat_map(|b| b.impacts) {
            mix(entry.fraction.to_bits());
            mix(u64::from(entry.rotational));
            for x in entry
                .manifold
                .points()
                .iter()
                .flat_map(|p| p.witness_a.into_iter().chain(p.witness_b))
            {
                mix(x.to_bits());
            }
        }
        for entry in w.sensor_observation_batches().flat_map(|b| b.observations) {
            mix(entry.fraction.to_bits());
            mix(entry.transition as u64);
        }
        trace.push(format!(
            "\"{:016x} x={:.8} y={:.8} vx={:.8} vy={:.8} impacts={} sensors={}\"",
            hash,
            b.pose.position[0],
            b.pose.position[1],
            b.velocity.linear[0],
            b.velocity.linear[1],
            r.ccd.impacts,
            r.sensors.transitions
        ));
    }
    Ok(trace)
}

fn payload(case: &str) -> PhysicsWorld2d {
    let mut w = world(
        60,
        if case == "stack" {
            [0.0, -9.81]
        } else {
            [0.0; 2]
        },
    );
    match case {
        "empty" => {}
        "small" => factory(&mut w, 1, true),
        "machines" => factory(&mut w, 16, true),
        "stack" => {
            let mut material = ColliderDesc2d::new(rect(20.0, 0.5));
            material.material.friction = 0.6;
            let (floor, shape) = add(
                &mut w,
                [0.0, -0.5],
                material.shape,
                BodyMode2d::Static,
                false,
            );
            w.edit_collider(shape, material).unwrap();
            black_box(floor);
            for i in 0..40 {
                let x = f64::from(i % 10) * 1.1;
                let y = 0.4 + f64::from(i / 10) * 0.8;
                add(
                    &mut w,
                    [x, y],
                    rect(0.4, 0.4),
                    moving([0.0; 2], 0.0, true),
                    false,
                );
            }
            w.set_detailed_contact_tracking(true);
            for _ in 0..20 {
                w.step().unwrap();
            }
        }
        "mixed" | "large" => {
            let count = if case == "large" { 10_000 } else { 768 };
            for i in 0..count {
                let at = [f64::from(i % 100) * 1.6, f64::from(i / 100) * 1.6];
                let shape = if i % 3 == 0 {
                    disk(0.3)
                } else {
                    rect(0.4, 0.25)
                };
                let mode = if i % 2 == 0 || case == "large" {
                    BodyMode2d::Static
                } else {
                    moving([0.01, 0.0], 0.3, true)
                };
                add(&mut w, at, shape, mode, false);
            }
        }
        _ => panic!("unknown workload {case}"),
    }
    w
}

fn snapshots(case: &str, reps: usize) -> Result<(), PhysicsError> {
    let live = payload(case);
    let query = GeometryQuery2d::Point {
        position: [0.0; 2],
        mode: QueryMode2d::All,
    };
    println!(
        "trial,bodies,colliders,bytes,clone_payload_bytes,capture_ns,restore_ns,fork_ns,from_snapshot_ns,query_ns,first_tick_ns,destroy_ns"
    );
    for i in 0..reps + 15 {
        let t = Instant::now();
        let snapshot = live.capture_snapshot()?;
        let capture = t.elapsed();
        let t = Instant::now();
        let mut direct = live.fork()?;
        let fork = t.elapsed();
        let t = Instant::now();
        let mut from = snapshot.fork()?;
        let construct = t.elapsed();
        let t = Instant::now();
        black_box(from.world.restore_snapshot(&snapshot)?);
        let restore = t.elapsed();
        let t = Instant::now();
        black_box(
            from.world
                .query_geometry(query, GeometryFilter2d::default())?,
        );
        let query = t.elapsed();
        // The first query warms its destination's index. Use a separate
        // freshly restored world for the cold first-step sample.
        let map = direct.world.restore_snapshot(&snapshot)?;
        let t = Instant::now();
        black_box(direct.world.step()?);
        let step = t.elapsed();
        let info = snapshot.info();
        let t = Instant::now();
        let mapped_ids = info.bodies + info.colliders;
        let clone_payload = info.reserved_bytes + mapped_ids * std::mem::size_of::<[u32; 2]>();
        drop((direct, from, snapshot, map));
        let drop_ns = t.elapsed();
        if i >= 15 {
            println!(
                "{},{},{},{},{},{},{},{},{},{},{},{}",
                i - 15,
                info.bodies,
                info.colliders,
                info.reserved_bytes,
                clone_payload,
                capture.as_nanos(),
                restore.as_nanos(),
                fork.as_nanos(),
                construct.as_nanos(),
                query.as_nanos(),
                step.as_nanos(),
                drop_ns.as_nanos()
            );
        }
    }
    Ok(())
}

fn sensor_steps(case: &str, reps: usize) -> Result<(), PhysicsError> {
    let mut w = world(60, [0.0; 2]);
    let count = if case == "heavy" { 256 } else { 32 };
    let mut probes = Vec::new();
    for i in 0..count {
        let y = f64::from(i) * 2.0;
        let (_, z) = add(
            &mut w,
            [0.0, y],
            rect(0.06, 0.25),
            moving([0.0; 2], 0.0, false),
            true,
        );
        if case != "off" {
            w.set_sensor_continuous(z, true)?;
        }
        let (id, _) = add(
            &mut w,
            [-2.0, y],
            disk(0.1),
            moving([240.0, 0.0], 0.0, true),
            false,
        );
        if case == "ccd" {
            add(&mut w, [0.9, y], rect(0.07, 0.7), BodyMode2d::Static, false);
            w.set_body_ccd(id, true)?;
        }
        probes.push((
            id,
            [-2.0, if case == "clear" { y + 0.5 } else { y }],
            [240.0, 0.0],
        ));
        if case == "moving" {
            probes.push((w.collider(z)?.body, [0.0, y], [-45.0, 0.0]));
        }
    }
    println!("trial,wall_ns,observer_ns,candidates,transitions,active,reserved,ccd_impacts");
    for i in 0..reps + 35 {
        for &(id, at, linear) in &probes {
            w.teleport(
                id,
                Pose2d {
                    position: at,
                    angle: 0.0,
                },
            )?;
            w.set_velocity(
                id,
                Velocity2d {
                    linear,
                    angular: 0.0,
                },
            )?;
        }
        let t = Instant::now();
        let (r, time) = w.step_profiled()?;
        let wall = t.elapsed();
        if i >= 35 {
            println!(
                "{},{},{},{},{},{},{},{}",
                i - 35,
                wall.as_nanos(),
                time.sensors.as_nanos(),
                r.sensors.candidates,
                r.sensors.transitions,
                r.sensors.active_pairs,
                r.sensors.reserved_bytes,
                r.ccd.impacts
            );
        }
    }
    Ok(())
}

fn prediction_cost(case: &str, reps: usize) -> Result<(), PhysicsError> {
    let mut live = world(60, [0.0; 2]);
    factory(&mut live, if case == "single" { 1 } else { 16 }, true);
    live.set_detailed_contact_tracking(true);
    let steps = if case == "long" { 240 } else { 30 };
    let branches = if case == "several" { 4 } else { 1 };
    println!(
        "trial,steps,branches,capture_ns,initialization_ns,simulation_ns,destruction_ns,live_step_ns"
    );
    for i in 0..reps + 8 {
        let t = Instant::now();
        let snapshot = live.capture_snapshot()?;
        let capture = t.elapsed();
        let t = Instant::now();
        let mut states = Vec::new();
        for _ in 0..branches {
            let mut branch = snapshot.fork()?;
            launch(&mut branch.world, [220.0, 0.0]);
            states.push(branch);
        }
        let initialize = t.elapsed();
        let t = Instant::now();
        for _ in 0..steps {
            for branch in &mut states {
                black_box(branch.world.step()?);
            }
        }
        let simulation = t.elapsed();
        let t = Instant::now();
        drop((states, snapshot));
        let destruction = t.elapsed();
        let t = Instant::now();
        if case == "live" {
            black_box(live.step()?);
        }
        let live_step = t.elapsed();
        if i >= 8 {
            println!(
                "{},{steps},{branches},{},{},{},{},{}",
                i - 8,
                capture.as_nanos(),
                initialize.as_nanos(),
                simulation.as_nanos(),
                destruction.as_nanos(),
                live_step.as_nanos()
            );
        }
    }
    Ok(())
}

fn prediction_batch(
    style: &str,
    workers: usize,
    jobs: usize,
    horizon: u16,
    repetitions: usize,
) -> Result<(), Box<dyn Error>> {
    use gamorama5000_engine::physics::prediction::PredictionExecutor2d;
    use std::sync::Arc;

    let mut live = world(60, [0.0; 2]);
    factory(&mut live, 32, true);
    live.set_detailed_contact_tracking(true);
    let mut pool = if style == "pool" {
        Some(PredictionExecutor2d::new(workers, jobs)?)
    } else {
        None
    };
    println!(
        "trial,jobs,horizon,elapsed_ns,capture_ns,submit_ns,queue_ns,fork_ns,inputs_ns,simulation_ns,collect_ns,destruction_ns,job_max_ns,image_bytes,queue_bytes,stack_bytes,digest"
    );
    for trial in 0..repetitions + 3 {
        let start = Instant::now();
        let image = Arc::new(live.capture_snapshot()?);
        let captured = start.elapsed();
        let bytes = image.info().reserved_bytes;
        let mut submit = 0;
        let collect_start;
        let results = if let Some(pool) = &mut pool {
            let mut tickets = Vec::with_capacity(jobs);
            let t = Instant::now();
            for id in 0..jobs {
                use gamorama5000_engine::physics::prediction::PredictionRequest2d;
                tickets.push(pool.submit_snapshot(
                    Arc::clone(&image),
                    PredictionRequest2d {
                        horizon,
                        scene_revision: trial as u64,
                        input_revision: id as u64,
                    },
                    move |branch| Ok(Some(launch(&mut branch.world, [210.0 + id as f64, 0.0]))),
                )?);
            }
            submit = t.elapsed().as_nanos();
            collect_start = Instant::now();
            tickets
                .into_iter()
                .map(|ticket| {
                    let result = ticket.wait()?;
                    Ok((result.outcome?, result.timings))
                })
                .collect::<Result<Vec<_>, Box<dyn Error>>>()?
        } else if style == "scoped" {
            collect_start = Instant::now();
            std::thread::scope(|scope| {
                let width = jobs.div_ceil(workers);
                let mut handles = Vec::new();
                for begin in (0..jobs).step_by(width) {
                    let image = &image;
                    handles.push(scope.spawn(move || {
                        (begin..(begin + width).min(jobs))
                            .map(|id| predict_inline(image, horizon, id))
                            .collect::<Result<Vec<_>, _>>()
                    }));
                }
                let mut results = Vec::with_capacity(jobs);
                for handle in handles {
                    results.extend(handle.join().unwrap()?);
                }
                Ok::<_, PhysicsError>(results)
            })?
        } else {
            collect_start = Instant::now();
            (0..jobs)
                .map(|id| predict_inline(&image, horizon, id))
                .collect::<Result<Vec<_>, _>>()?
        };
        let collected = collect_start.elapsed();
        let wall_end = start.elapsed().as_nanos();
        let mut hash = 0xcbf29ce484222325_u64;
        let mut mix = |value: u64| hash = (hash ^ value).wrapping_mul(0x100000001b3);
        let [mut queue, mut fork, mut inputs, mut simulation, mut longest] = [0; 5];
        for (prediction, timings) in &results {
            queue += timings.queued.as_nanos();
            fork += timings.fork.as_nanos();
            inputs += timings.inputs.as_nanos();
            simulation += timings.simulation.as_nanos();
            longest = longest.max(timings.total.as_nanos());
            for pose in &prediction.trajectory {
                pose.position
                    .into_iter()
                    .chain([pose.angle])
                    .for_each(|x| mix(x.to_bits()));
            }
            assert_eq!(
                prediction.branch.world.completed_ticks(),
                u64::from(horizon)
            );
            for hit in prediction
                .branch
                .world
                .ccd_impact_batches()
                .flat_map(|batch| batch.impacts)
            {
                mix(hit.fraction.to_bits());
            }
            for event in prediction
                .branch
                .world
                .sensor_observation_batches()
                .flat_map(|batch| batch.observations)
            {
                mix(event.fraction.to_bits());
                mix(event.transition as u64);
            }
        }
        let t = Instant::now();
        drop((results, image));
        let destroyed = t.elapsed().as_nanos();
        let (queue_bytes, stack_bytes) = pool.as_ref().map_or((0, 0), |p| {
            let bytes = p.storage();
            (bytes.queue_reserved_bytes, bytes.requested_stack_bytes)
        });
        if trial >= 3 {
            println!(
                "{},{jobs},{horizon},{},{},{submit},{queue},{fork},{inputs},{simulation},{},{destroyed},{longest},{bytes},{queue_bytes},{stack_bytes},{hash:016x}",
                trial - 3,
                wall_end + destroyed,
                captured.as_nanos(),
                collected.as_nanos()
            );
        }
    }
    Ok(())
}

fn predict_inline(
    image: &gamorama5000_engine::physics::PhysicsWorldSnapshot2d,
    horizon: u16,
    id: usize,
) -> Result<
    (
        gamorama5000_engine::physics::prediction::PredictedBranch2d,
        gamorama5000_engine::physics::prediction::PredictionTimings2d,
    ),
    PhysicsError,
> {
    use gamorama5000_engine::physics::prediction::{PredictedBranch2d, PredictionTimings2d};
    let start = Instant::now();
    let mut timings = PredictionTimings2d::default();
    let mut branch = image.fork()?;
    timings.fork = start.elapsed();
    let t = Instant::now();
    let shot = launch(&mut branch.world, [210.0 + id as f64, 0.0]);
    timings.inputs = t.elapsed();
    let t = Instant::now();
    let mut trajectory = Vec::with_capacity(usize::from(horizon) + 1);
    trajectory.push(branch.world.body(shot)?.pose);
    for _ in 0..horizon {
        branch.world.step()?;
        trajectory.push(branch.world.body(shot)?.pose);
    }
    timings.simulation = t.elapsed();
    timings.total = start.elapsed();
    Ok((PredictedBranch2d { branch, trajectory }, timings))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().collect();
    match args.as_slice() {
        [_, mode, style, workers, jobs, horizon, reps] if mode == "parallel-prediction" => {
            prediction_batch(style, workers.parse()?, jobs.parse()?, horizon.parse()?, reps.parse()?)?;
        }
        [_, mode] if mode == "matrix" => matrix(),
        [_, mode] if mode == "prediction" => prediction()?,
        [_, mode, case, reps] if mode == "snapshots" => snapshots(case, reps.parse()?)?,
        [_, mode, case, reps] if mode == "sensors" => sensor_steps(case, reps.parse()?)?,
        [_, mode, case, reps] if mode == "prediction-cost" => prediction_cost(case, reps.parse()?)?,
        _ => return Err("usage: physics_sensors_snapshots matrix | prediction | snapshots CASE REPS | sensors CASE REPS | prediction-cost CASE REPS".into()),
    }
    Ok(())
}
