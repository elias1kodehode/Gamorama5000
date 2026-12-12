//! Sustained factory, indexed clearance and hot snapshot measurements.

use std::error::Error;
use std::hint::black_box;
use std::time::{Duration, Instant};

use gamorama5000_engine::physics::ccd::CcdAdvancement2d;
use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, BodyPatch2d, ClearancePolicy2d, ColliderDesc2d, ColliderId,
    ColliderPatch2d, MassProperties2d, PhysicsEdit2d, PhysicsError, PhysicsWorld2d, Pose2d,
    Shape2d, StepConfig2d, Velocity2d,
};
use gamorama5000_engine::physics::{PhysicsExecutionConfig2d, PhysicsExecutor2d};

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
fn pose(position: [f64; 2], angle: f64) -> Pose2d {
    Pose2d { position, angle }
}

fn kinematic(linear: [f64; 2], angular: f64) -> BodyMode2d {
    BodyMode2d::Kinematic {
        velocity: Velocity2d { linear, angular },
    }
}

fn dynamic(linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}

fn add(
    w: &mut PhysicsWorld2d,
    at: Pose2d,
    shape: Shape2d,
    mode: BodyMode2d,
    sensor: bool,
) -> Result<(BodyId, ColliderId), PhysicsError> {
    let body = w.create_body(BodyDesc2d { pose: at, mode })?;
    let mut desc = ColliderDesc2d::new(shape);
    desc.sensor = sensor;
    desc.material.restitution = 0.46;
    desc.material.friction = 0.22;
    let collider = w.attach_collider(body, desc)?;
    Ok((body, collider))
}

struct LiveFactory {
    world: PhysicsWorld2d,
    projectiles: Vec<BodyId>,
    pegs: Vec<ColliderId>,
    tick: usize,
    ccd_ratio: usize,
    lanes: usize,
    dense: bool,
}

impl LiveFactory {
    fn new(hz: u32, count: usize, ccd_ratio: usize, layout: &str) -> Result<Self, PhysicsError> {
        let dense = layout == "dense";
        let mut w = world(hz)?;
        w.set_detailed_contact_tracking(true);
        let lanes = count.div_ceil(match layout {
            "dense" => 16,
            "distributed" => 2,
            _ => 8,
        });
        let mut pegs = Vec::with_capacity(lanes);
        for lane in 0..lanes {
            let y = 5.0 * lane as f64;
            for x in [-4.5, 4.5] {
                add(
                    &mut w,
                    pose([x, y], 0.0),
                    rect(0.07, 1.3),
                    BodyMode2d::Static,
                    false,
                )?;
            }
            for dy in [-1.32, 1.32] {
                add(
                    &mut w,
                    pose([0.0, y + dy], 0.0),
                    rect(4.5, 0.08),
                    BodyMode2d::Static,
                    false,
                )?;
            }
            let (_, peg) = add(
                &mut w,
                pose([0.18, y + 0.25], 0.0),
                disk(0.24),
                BodyMode2d::Static,
                false,
            )?;
            pegs.push(peg);
            add(
                &mut w,
                pose([2.0, y - 0.45], 0.15),
                rect(0.55, 0.045),
                kinematic([0.0; 2], if dense { 210.0 } else { 70.0 }),
                false,
            )?;
            add(
                &mut w,
                pose([-1.7, y + 0.82], 0.0),
                disk(0.13),
                kinematic([0.04, 0.0], 0.0),
                false,
            )?;
            let (_, gate) = add(
                &mut w,
                pose([-0.95, y], 0.0),
                rect(0.07, 0.93),
                BodyMode2d::Static,
                true,
            )?;
            w.set_sensor_continuous(gate, true)?;
            let (_, gate) = add(
                &mut w,
                pose([2.8, y + 0.73], 0.0),
                rect(0.42, 0.045),
                kinematic([0.0; 2], if dense { 105.0 } else { 35.0 }),
                true,
            )?;
            w.set_sensor_continuous(gate, true)?;
        }
        let mut projectiles = Vec::with_capacity(count);
        for i in 0..count {
            let lane = i % lanes;
            let row = i / lanes;
            let at = [
                -3.9 + row as f64 * if dense { 0.45 } else { 0.85 },
                lane as f64 * 5.0 + if row.is_multiple_of(2) { -0.27 } else { 0.12 },
            ];
            projectiles.push(launch(&mut w, at, i, ccd_ratio)?);
        }
        Ok(Self {
            world: w,
            projectiles,
            pegs,
            tick: 0,
            ccd_ratio,
            lanes,
            dense,
        })
    }

    fn edit(&mut self) -> Result<(), Box<dyn Error>> {
        if self.tick.is_multiple_of(19) {
            let id = self.pegs[self.tick / 19 % self.pegs.len()];
            let mut desc = self.world.collider(id)?.desc;
            desc.shape = disk(if desc.shape == disk(0.24) { 0.31 } else { 0.24 });
            let mut patch = ColliderPatch2d::default();
            patch.desc = Some(desc);
            self.world.apply_edits(
                &[PhysicsEdit2d::Collider(id, patch)],
                ClearancePolicy2d::Ignore,
            )?;
        }
        Ok(())
    }

    fn recycle(&mut self) -> Result<(), PhysicsError> {
        if self.tick.is_multiple_of(if self.dense { 3 } else { 7 }) {
            let slot = (self.tick * 13) % self.projectiles.len();
            self.world.destroy_body(self.projectiles[slot])?;
            let at = [-4.12, (slot % self.lanes) as f64 * 5.0 + 0.47];
            self.projectiles[slot] = launch(&mut self.world, at, slot + self.tick, self.ccd_ratio)?;
        }
        Ok(())
    }
}

fn launch(
    w: &mut PhysicsWorld2d,
    at: [f64; 2],
    i: usize,
    ratio: usize,
) -> Result<BodyId, PhysicsError> {
    let d = if i.is_multiple_of(3) { -1.0 } else { 1.0 };
    let (body, _) = add(
        w,
        pose(at, 0.0),
        disk(0.10 + (i % 3) as f64 * 0.018),
        dynamic([
            d * (21.0 + (i % 17) as f64 * 5.0),
            (i % 5) as f64 * 0.15 - 0.3,
        ]),
        false,
    )?;
    if i * 37 % 100 < ratio {
        w.set_body_ccd(body, true)?;
    }
    Ok(body)
}

fn digest(w: &PhysicsWorld2d) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let mut mix = |bits: u64| hash = (hash ^ bits).wrapping_mul(0x100000001b3);
    mix(w.completed_ticks());
    for (_, b) in w.bodies() {
        for v in b
            .pose
            .position
            .into_iter()
            .chain([b.pose.angle])
            .chain(b.velocity.linear)
            .chain([b.velocity.angular])
        {
            mix(v.to_bits());
        }
    }
    for h in w.ccd_impact_batches().flat_map(|b| b.impacts) {
        mix(h.fraction.to_bits());
        mix(h.sequence as u64);
        for point in h.point_motion() {
            if let Some(impulse) = point.solved_impulse {
                mix(impulse.normal.to_bits());
                mix(impulse.tangent.to_bits());
            }
        }
    }
    for h in w.sensor_observation_batches().flat_map(|b| b.observations) {
        mix(h.fraction.to_bits());
        mix(h.transition as u64);
    }
    hash
}

fn factory(
    hz: u32,
    count: usize,
    ratio: usize,
    ticks: usize,
    layout: &str,
    policy: Option<&str>,
    (workers, mode): (usize, Option<&str>),
) -> Result<(), Box<dyn Error>> {
    let mut lab = LiveFactory::new(hz, count, ratio, layout)?;
    let mut executor = (workers > 0)
        .then(|| {
            PhysicsExecutor2d::new(
                workers,
                PhysicsExecutionConfig2d {
                    angular_geometry: mode != Some("solver"),
                    velocity_islands: matches!(mode, Some("solver" | "both")),
                },
            )
        })
        .transpose()?;
    if matches!(policy, Some("causal" | "causal32")) {
        let mut config = lab.world.ccd_config();
        config.advancement = CcdAdvancement2d::CausalGroups;
        if policy == Some("causal32") {
            config.max_advances = 32;
        }
        lab.world.set_ccd_config(config)?;
    }
    print!(
        "tick,step_ns,sensor_ns,toi_ns,resolve_ns,query_sync_ns,edit_ns,recycle_ns,predict_ns,bodies,impacts,candidates,angular_samples,sensor_samples,transitions,gaps,bytes,digest,outcome,batches,groups,largest_group,unions,peak_group_batches,extra_batches,budget_ns,ccd_prepare_ns,ccd_traverse_ns,ccd_advance_ns,tree_visits,toi_tests,prefix_checks,prefix_exclusions"
    );
    if mode.is_some() {
        print!(
            ",solver_points,velocity_work,solver_ns,graph_ns,solver_islands,solver_batches,solver_fallbacks,geometry_tasks,solver_bytes"
        );
    }
    println!();
    let warm = if std::env::var_os("GAMORAMA_CCD_RECORD_WARM").is_some() {
        0
    } else {
        40
    };
    for i in 0..ticks + 40 {
        lab.tick = i;
        let t = Instant::now();
        lab.edit()?;
        let edit = t.elapsed();
        let t = Instant::now();
        lab.recycle()?;
        let recycle = t.elapsed();
        let mut prediction = 0;
        if i.is_multiple_of(60) {
            let t = Instant::now();
            let mut branch = lab.world.fork()?;
            launch(&mut branch.world, [-3.7, -0.78], i, 100)?;
            for _ in 0..30 {
                if black_box(branch.world.step()).is_err() {
                    break;
                }
            }
            drop(branch);
            prediction = t.elapsed().as_nanos();
        }
        let t = Instant::now();
        let result = if let Some(pool) = &mut executor {
            lab.world.step_with_executor_profiled(pool)
        } else {
            lab.world.step_profiled()
        };
        let step = t.elapsed();
        if i < warm {
            continue;
        }
        let bodies = lab.world.body_count();
        let hash = digest(&lab.world);
        match &result {
            Ok((r, t)) => print!(
                "{},{},{},{},{},{},{},{},{prediction},{bodies},{},{},{},{},{},{},{},{hash:016x},ok,{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                i - warm,
                step.as_nanos(),
                t.sensors.as_nanos(),
                t.ccd.time_of_impact.as_nanos(),
                t.ccd.resolution.as_nanos(),
                (t.detection.geometry_refresh + t.detection.tree_maintenance).as_nanos(),
                edit.as_nanos(),
                recycle.as_nanos(),
                r.ccd.impacts,
                r.ccd.candidates,
                r.ccd.angular_samples,
                r.sensors.angular_samples,
                r.sensors.transitions,
                r.sensors.inconclusive_angular_pairs + r.sensors.unsupported_rotating_pairs,
                r.ccd.reserved_bytes + r.sensors.reserved_bytes,
                r.ccd.advances,
                r.ccd.causal_groups,
                r.ccd.largest_causal_group,
                r.ccd.causal_unions,
                r.ccd.peak_group_advances,
                r.ccd.advances_after_global_budget,
                t.ccd.causal_budget.as_nanos(),
                t.ccd.preparation.as_nanos(),
                t.ccd.traversal.as_nanos(),
                t.ccd.advancement.as_nanos(),
                r.ccd.tree_visits,
                r.ccd.toi_tests,
                r.ccd.angular_prefix_checks,
                r.ccd.angular_prefix_exclusions,
            ),
            Err(e) => {
                let ccd = lab.world.failed_ccd_work().unwrap_or_default();
                print!(
                    "{},{},,,,,{},{},{prediction},{bodies},{},{},{},,,,{},{hash:016x},{},{},{},{},{},{},,,,,,{},{},{},{}",
                    i - warm,
                    step.as_nanos(),
                    edit.as_nanos(),
                    recycle.as_nanos(),
                    ccd.impacts,
                    ccd.candidates,
                    ccd.angular_samples,
                    ccd.reserved_bytes,
                    e.to_string().replace(',', " "),
                    ccd.advances,
                    ccd.causal_groups,
                    ccd.largest_causal_group,
                    ccd.causal_unions,
                    ccd.peak_group_advances,
                    ccd.tree_visits,
                    ccd.toi_tests,
                    ccd.angular_prefix_checks,
                    ccd.angular_prefix_exclusions,
                );
            }
        }
        if mode.is_some() {
            let (r, t) = result.unwrap_or_else(|_| {
                let mut r = gamorama5000_engine::physics::StepReport::default();
                r.ccd = lab.world.failed_ccd_work().unwrap_or_default();
                (r, Default::default())
            });
            print!(
                ",{},{},{},{},{},{},{},{},{}",
                r.prepared_points,
                r.velocity_work + r.ccd.velocity_work,
                (t.velocity + t.ccd.velocity_solve).as_nanos(),
                (t.solver.graph + t.ccd.solver.graph).as_nanos(),
                r.solver.islands + r.ccd.solver.islands,
                r.solver.batches + r.ccd.solver.batches,
                r.solver.fallbacks + r.ccd.solver.fallbacks,
                r.ccd.parallel.tasks,
                executor
                    .as_ref()
                    .map_or(0, PhysicsExecutor2d::solver_reserved_bytes)
            );
        }
        println!();
    }
    Ok(())
}

fn indexed(count: usize, ticks: usize, snapshot: bool) -> Result<(), Box<dyn Error>> {
    let mut w = world(60)?;
    for i in 0..count {
        add(
            &mut w,
            pose([3.0 * (i % 100) as f64, 8.0 + 3.0 * (i / 100) as f64], 0.0),
            rect(0.36, 0.4),
            BodyMode2d::Static,
            false,
        )?;
    }
    let (body, _) = add(
        &mut w,
        pose([0.0; 2], 0.0),
        disk(0.2),
        dynamic([0.0; 2]),
        false,
    )?;
    let point = GeometryQuery2d::Point {
        position: [0.0; 2],
        mode: QueryMode2d::All,
    };
    w.query_geometry(point, GeometryFilter2d::default())?;
    println!("tick,ns,query_ns,step_ns,checks,bytes");
    for i in 0..ticks + 30 {
        let watch = Instant::now();
        let fields = if snapshot {
            let image = w.capture_snapshot()?;
            let mut branch = image.fork()?;
            let time = watch.elapsed();
            let t = Instant::now();
            black_box(
                branch
                    .world
                    .query_geometry(point, GeometryFilter2d::default())?,
            );
            let query = t.elapsed();
            let t = Instant::now();
            black_box(branch.world.step()?);
            (
                time,
                query.as_nanos(),
                t.elapsed().as_nanos(),
                0,
                image.info().reserved_bytes,
            )
        } else {
            let mut patch = BodyPatch2d::default();
            patch.pose = Some(pose(
                [if i.is_multiple_of(2) { 0.03 } else { -0.03 }, 0.0],
                0.0,
            ));
            let report = w.apply_edits(
                &[PhysicsEdit2d::Body(body, patch)],
                ClearancePolicy2d::Require {
                    allow_touching: true,
                    include_sensors: false,
                    respect_filters: true,
                },
            )?;
            (
                watch.elapsed(),
                0,
                0,
                report.clearance_checks,
                report.temporary_bytes,
            )
        };
        if i >= 30 {
            println!(
                "{},{},{},{},{},{}",
                i - 30,
                fields.0.as_nanos(),
                fields.1,
                fields.2,
                fields.3,
                fields.4
            );
        }
    }
    Ok(())
}

fn prediction(horizon: usize, count: usize, trials: usize) -> Result<(), Box<dyn Error>> {
    let mut factory = LiveFactory::new(120, 64, 12, "ordinary")?;
    let point = GeometryQuery2d::Point {
        position: [-3.7, -0.78],
        mode: QueryMode2d::Closest,
    };
    println!(
        "trial,horizon,branches,ns,capture_ns,fork_ns,query_ns,insertion_ns,first_tick_ns,simulation_ns,destruction_ns,live_ns,completed,bytes,digest"
    );
    for i in 0..trials + 8 {
        let at = Instant::now();
        let snapshot = factory.world.capture_snapshot()?;
        let capture = at.elapsed();
        let memory = snapshot.info().reserved_bytes;
        let mut branches = Vec::with_capacity(count);
        let [mut fork, mut query, mut insert, mut first] = [Duration::ZERO; 4];
        for branch in 0..count {
            let phase = Instant::now();
            let mut branch_world = snapshot.fork()?.world;
            fork += phase.elapsed();
            let phase = Instant::now();
            black_box(branch_world.query_geometry(point, GeometryFilter2d::default())?);
            query += phase.elapsed();
            let phase = Instant::now();
            let y = -0.78 + branch as f64 * 0.11;
            launch(&mut branch_world, [-3.7, y], 2, 100)?;
            insert += phase.elapsed();
            let phase = Instant::now();
            let first_ok = black_box(branch_world.step()).is_ok();
            first += phase.elapsed();
            branches.push((branch_world, usize::from(first_ok), first_ok));
        }
        let phase = Instant::now();
        for _ in 1..horizon {
            for (world, completed, running) in &mut branches {
                if *running {
                    *running = black_box(world.step()).is_ok();
                    *completed += usize::from(*running);
                }
            }
        }
        let simulation = phase.elapsed();
        let completed = branches.iter().map(|(_, n, _)| n).sum::<usize>();
        let branch_digest = branches.iter().fold(0u64, |hash, (world, _, _)| {
            hash.rotate_left(7) ^ digest(world)
        });
        let phase = Instant::now();
        drop((snapshot, branches));
        let destruction = phase.elapsed();
        let total = at.elapsed();
        let phase = Instant::now();
        black_box(factory.world.step())?;
        let live = phase.elapsed();
        if i >= 8 {
            println!(
                "{},{horizon},{count},{},{},{},{},{},{},{},{},{},{completed},{memory},{branch_digest:016x}",
                i - 8,
                total.as_nanos(),
                capture.as_nanos(),
                fork.as_nanos(),
                query.as_nanos(),
                insert.as_nanos(),
                first.as_nanos(),
                simulation.as_nanos(),
                destruction.as_nanos(),
                live.as_nanos(),
            );
        }
    }
    Ok(())
}

fn scalability(causal: bool) -> Result<(), Box<dyn Error>> {
    println!(
        "hz,count,ratio,layout,trial,step_ns,outcome,batches,groups,largest,depth,impacts,angular_samples,toi_tests,transitions,gaps,bytes,digest,rollback"
    );
    let mut cases = Vec::new();
    for hz in [30, 60, 120, 240] {
        for count in [32, 64, 128, 256, 512] {
            for ratio in [0, 4, 8, 25, 50, 75, 100] {
                cases.push((hz, count, ratio, "lanes"));
            }
        }
    }
    for layout in [
        "shared-wall",
        "moving-wall",
        "rotors",
        "sensors",
        "network",
        "dense",
    ] {
        for ratio in [0, 4, 8, 25, 50, 75, 100] {
            cases.push((240, 128, ratio, layout));
        }
    }
    for (hz, count, ratio, layout) in cases {
        let mut w = world(hz)?;
        if causal {
            let mut config = w.ccd_config();
            config.advancement = CcdAdvancement2d::CausalGroups;
            w.set_ccd_config(config)?;
        }
        let speed = 90.0;
        let dt = w.step_config().interval_seconds();
        let spacing = match layout {
            "dense" => 0.24,
            "shared-wall" | "moving-wall" => 1.35,
            _ => 2.5,
        };
        if matches!(layout, "shared-wall" | "moving-wall" | "dense") {
            let mode = if layout == "moving-wall" {
                kinematic([0.7, 0.0], 0.0)
            } else {
                BodyMode2d::Static
            };
            let span = spacing * f64::from(count);
            add(
                &mut w,
                pose([0.0, span * 0.5], 0.0),
                rect(0.05, span * 0.55),
                mode,
                false,
            )?;
        }
        for i in 0..count {
            let y = f64::from(i) * spacing;
            let arrival = f64::from(i % 48 + 1) * dt / 50.0;
            match layout {
                "rotors" => {
                    add(
                        &mut w,
                        pose([0.18, y + 0.34], 0.37),
                        rect(0.63, 0.04),
                        kinematic([0.0; 2], 53.0),
                        false,
                    )?;
                }
                "network" => {
                    for x in [0.04, 0.24, 0.44] {
                        add(
                            &mut w,
                            pose([x, y], 0.0),
                            disk(0.1),
                            dynamic([0.0; 2]),
                            false,
                        )?;
                    }
                }
                "lanes" | "sensors" => {
                    add(
                        &mut w,
                        pose([0.0, y], 0.0),
                        rect(0.05, 0.35),
                        BodyMode2d::Static,
                        false,
                    )?;
                    if layout == "sensors" {
                        let (_, gate) = add(
                            &mut w,
                            pose([-0.33, y + 0.15], 0.0),
                            rect(0.065, 0.28),
                            kinematic([0.0; 2], 18.0),
                            true,
                        )?;
                        w.set_sensor_continuous(gate, true)?;
                    }
                }
                _ => {}
            }
            let ball = add(
                &mut w,
                pose([-0.15 - speed * arrival, y], 0.0),
                disk(0.10),
                dynamic([speed, 0.0]),
                false,
            )?
            .0;
            w.set_body_ccd(ball, i * 37 % 100 < ratio)?;
        }
        let image = w.capture_snapshot()?;
        for trial in 0..3 {
            let mut branch = image.fork()?.world;
            let before = digest(&branch);
            let timer = Instant::now();
            let result = branch.step();
            let ns = timer.elapsed().as_nanos();
            let (outcome, ccd, sensors) = match result {
                Ok(report) => ("ok".to_owned(), report.ccd, report.sensors),
                Err(error) => (
                    error.to_string().replace(',', " "),
                    branch.failed_ccd_work().unwrap_or_default(),
                    Default::default(),
                ),
            };
            let after = digest(&branch);
            let rollback = outcome == "ok" || (before == after && branch.completed_ticks() == 0);
            println!(
                "{hz},{count},{ratio},{layout},{trial},{ns},{outcome},{},{},{},{},{},{},{},{},{},{},{after:016x},{rollback}",
                ccd.advances,
                ccd.causal_groups,
                ccd.largest_causal_group,
                ccd.peak_group_advances,
                ccd.impacts,
                ccd.angular_samples,
                ccd.toi_tests,
                sensors.transitions,
                sensors.inconclusive_angular_pairs,
                ccd.reserved_bytes + sensors.reserved_bytes
            );
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("scalability") => scalability(args.get(2).is_some_and(|arg| arg == "causal")),
        Some("factory") => factory(args[2].parse()?, args[3].parse()?, args[4].parse()?, args[5].parse()?, &args[6], args.get(7).map(String::as_str), (args.get(8).map(|s| s.parse()).transpose()?.unwrap_or(0), args.get(9).map(String::as_str))),
        Some("clearance" | "snapshot") => indexed(args[2].parse()?, args[3].parse()?, args[1] == "snapshot"),
        Some("prediction") => prediction(args[2].parse()?, args[3].parse()?, args[4].parse()?),
        _ => Err("use factory HZ COUNT CCD_PERCENT TICKS ordinary|dense, clearance COUNT TICKS, snapshot COUNT TICKS or prediction HORIZON BRANCHES TRIALS".into()),
    }
}
