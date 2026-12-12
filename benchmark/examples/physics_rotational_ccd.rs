//! Seeded rotational CCD reference comparisons and sustained step profiles.

#[path = "physics_rotational_ccd_support/reference.rs"]
mod reference;

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, BodyState2d, ColliderDesc2d, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
};
use std::error::Error;
use std::f64::consts::TAU;
use std::hint::black_box;

#[derive(Clone, Copy, Debug)]
struct FixtureBody {
    pose: Pose2d,
    velocity: Velocity2d,
    shape: Shape2d,
    mass: Option<f64>,
}

fn fixture(
    at: [f64; 2],
    angle: f64,
    shape: Shape2d,
    linear: [f64; 2],
    angular: f64,
    mass: Option<f64>,
) -> FixtureBody {
    FixtureBody {
        pose: Pose2d {
            position: at,
            angle,
        },
        velocity: Velocity2d { linear, angular },
        shape,
        mass,
    }
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}

fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}

fn world(hz: u32) -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: hz,
        gravity: [0.0; 2],
        velocity_iterations: 16,
        ..StepConfig2d::default()
    })
    .unwrap()
}

fn add(w: &mut PhysicsWorld2d, f: FixtureBody, restitution: f64, ccd: bool) -> BodyId {
    let mode = match f.mass {
        Some(mass) => BodyMode2d::Dynamic {
            mass: MassProperties2d {
                mass,
                bare_inertia: 1.0,
            },
            velocity: f.velocity,
        },
        None if f.velocity == Velocity2d::default() => BodyMode2d::Static,
        None => BodyMode2d::Kinematic {
            velocity: f.velocity,
        },
    };
    let id = w.create_body(BodyDesc2d { pose: f.pose, mode }).unwrap();
    let mut desc = ColliderDesc2d::new(f.shape);
    desc.material.friction = 0.0;
    desc.material.restitution = restitution;
    w.attach_collider(id, desc).unwrap();
    if ccd && f.mass.is_some() {
        w.set_body_ccd(id, true).unwrap();
    }
    id
}

fn random(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> 40) as f64 / f64::from(1 << 24)
}

fn pair(hz: u32, category: usize, i: usize, seed: &mut u64) -> [FixtureBody; 2] {
    let mut r = || random(seed);
    let direction = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
    let length = 0.65 + r() * 1.2;
    let width = [0.005, 0.016, 0.04, 0.19][i % 4];
    let size = 0.005 + 0.065 * r();
    let shift = [0.0, 0.35, -0.45, 1.5][i % 4];
    let turn = [0.8, 1.5, TAU, 2.0 * TAU][i / 4 % 4] * direction;
    let phase = shift + direction * (0.43 + r() * 0.22);
    let reach = match category {
        1 => length.hypot(width) + size + [1e-3, 1e-4, -1e-4, -1e-3][i % 4],
        // These analytically separated targets may still be inside the swept AABB.
        5 => length.hypot(width) + size + 0.15,
        _ => length * (0.6 + 0.15 * r()),
    };
    let center = [reach * phase.cos(), reach * phase.sin()];
    let rate = f64::from(hz);
    let moving = category == 2 || category == 4;
    let linear_a = if moving {
        [0.12 * rate, -0.04 * rate]
    } else {
        [0.0; 2]
    };
    let linear_b = if moving {
        [-0.08 * rate, 0.13 * rate]
    } else {
        [0.0; 2]
    };
    let mass_a = (!i.is_multiple_of(3)).then(|| 0.7 + 2.0 * r());
    let mass_b = Some(0.4 + 1.6 * r());
    [
        fixture(
            [0.0; 2],
            shift,
            rect(length, width),
            linear_a,
            turn * rate,
            mass_a,
        ),
        fixture(
            center,
            shift + 0.1,
            if (3..=4).contains(&category) {
                rect(size * 2.0, size * 1.3)
            } else {
                disk(size)
            },
            linear_b,
            if category == 4 {
                -0.7 * turn * rate
            } else {
                0.0
            },
            mass_b,
        ),
    ]
}

fn invariants(bodies: [BodyState2d; 2]) -> [f64; 4] {
    let mut total = [0.0; 4];
    for b in bodies {
        let m = b.mass.unwrap().mass;
        let [x, y] = b.pose.position;
        let [vx, vy] = b.velocity.linear;
        let omega = b.velocity.angular;
        total[0] += m * vx;
        total[1] += m * vy;
        total[2] += m * (x * vy - y * vx) + b.inertia * omega;
        total[3] += 0.5 * (m * (vx * vx + vy * vy) + b.inertia * omega * omega);
    }
    total
}

fn matrix(causal: bool) {
    println!(
        "hz,category,case,restitution,a,b,ref_status,expected,observed,rotational,miss,false_positive,outcome,reference_fraction,actual_fraction,fraction_error,normal_error,reference_gap_at_hit,momentum_error,angular_momentum_error,energy_error,candidates,angular_samples,advances,deterministic,rollback"
    );
    let mut seed = 0xcad9_5000_79f1_b533;
    for hz in [30, 60, 120, 240] {
        for category in 0..6 {
            for i in 0..32 {
                let bodies = pair(hz, category, i, &mut seed);
                let e = [1.0, 0.6, 0.0, 1.0][i / 2 % 4];
                let reference = reference::entry(bodies, hz);
                let (status, expected) = match reference {
                    reference::Entry::Hit(time) => ("witnessed", Some(time)),
                    reference::Entry::Clear => ("certified_clear", None),
                    reference::Entry::Persistent => ("initial_contact", None),
                    reference::Entry::Unresolved => ("reference_unresolved", None),
                };
                let (mut w, ids) = build(hz, bodies, e, i, false);
                let (mut checked, checked_ids) = build(hz, bodies, e, i, true);
                if causal {
                    for world in [&mut w, &mut checked] {
                        let mut config = world.ccd_config();
                        config.advancement =
                            gamorama5000_engine::physics::ccd::CcdAdvancement2d::CausalGroups;
                        world.set_ccd_config(config).unwrap();
                    }
                }
                let old = ids.map(|id| w.body(id).unwrap());
                let result = w.step();
                let repeat = queried_step(&mut checked);
                let actual = w
                    .ccd_impact_batches()
                    .last()
                    .and_then(|batch| batch.impacts.first().copied());
                let deterministic = result
                    .as_ref()
                    .map(|report| report.ccd)
                    .map_err(ToString::to_string)
                    == repeat
                        .as_ref()
                        .map(|report| report.ccd)
                        .map_err(ToString::to_string)
                    && same_bodies(&w, ids, &checked, checked_ids)
                    && digest(&w) == digest(&checked);
                let new = ids.map(|id| w.body(id).unwrap());
                let rollback = result.is_ok()
                    || (w.completed_ticks() == 0
                        && old == new
                        && w.ccd_impact_batches().count() == 0);
                let (mut momentum, mut angular, mut energy) = (f64::NAN, f64::NAN, f64::NAN);
                if bodies[0].mass.is_some() && result.is_ok() {
                    let before = invariants(old);
                    let after = invariants(new);
                    momentum = (before[0] - after[0]).hypot(before[1] - after[1]);
                    angular = (before[2] - after[2]).abs();
                    if e == 1.0 {
                        energy = (before[3] - after[3]).abs();
                    }
                }
                let mut normal_error = f64::NAN;
                let mut gap = f64::NAN;
                if let Some(hit) = actual {
                    let geometry = reference::geometry(bodies, f64::from(hz), hit.fraction);
                    gap = geometry.0;
                    normal_error = (geometry.1[0] - hit.manifold.normal[0])
                        .hypot(geometry.1[1] - hit.manifold.normal[1]);
                }
                let stats = result.as_ref().map(|r| r.ccd).unwrap_or_default();
                let outcome = result
                    .as_ref()
                    .err()
                    .map_or_else(|| "ok".to_owned(), ToString::to_string)
                    .replace(',', " ");
                let fraction = actual.map_or(f64::NAN, |hit| hit.fraction);
                let expected_time = expected.unwrap_or(f64::NAN);
                let a = format!("{:?}", bodies[0]);
                let b = format!("{:?}", bodies[1]);
                println!(
                    "{hz},{category},{i},{e},\"{a}\",\"{b}\",{status},{},{},{},{},{},{outcome},{expected_time:.16e},{fraction:.16e},{:.16e},{normal_error:.12e},{gap:.12e},{momentum:.12e},{angular:.12e},{energy:.12e},{},{},{},{deterministic},{rollback}",
                    expected.is_some(),
                    actual.is_some(),
                    actual.is_some_and(|h| h.rotational),
                    expected.is_some() && actual.is_none() && result.is_ok(),
                    status == "certified_clear" && actual.is_some(),
                    (fraction - expected_time).abs(),
                    stats.candidates,
                    stats.angular_samples,
                    stats.advances,
                );
            }
        }
    }
}

fn build(
    hz: u32,
    bodies: [FixtureBody; 2],
    e: f64,
    i: usize,
    detail: bool,
) -> (PhysicsWorld2d, [BodyId; 2]) {
    let mut w = world(hz);
    w.set_contact_tracking(detail);
    w.set_detailed_contact_tracking(detail);
    let ids = [
        add(&mut w, bodies[0], e, i % 3 != 1),
        add(
            &mut w,
            bodies[1],
            e,
            !i.is_multiple_of(3) || bodies[0].mass.is_none(),
        ),
    ];
    (w, ids)
}

fn queried_step(
    w: &mut PhysicsWorld2d,
) -> Result<gamorama5000_engine::physics::StepReport, PhysicsError> {
    use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
    for _ in 0..3 {
        black_box(w.query_geometry(
            GeometryQuery2d::Point {
                position: [0.0; 2],
                mode: QueryMode2d::All,
            },
            GeometryFilter2d::default(),
        )?);
    }
    w.step()
}

fn same_bodies(
    a: &PhysicsWorld2d,
    a_ids: [BodyId; 2],
    b: &PhysicsWorld2d,
    b_ids: [BodyId; 2],
) -> bool {
    a_ids.into_iter().zip(b_ids).all(|(ia, ib)| {
        let a = a.body(ia).unwrap();
        let b = b.body(ib).unwrap();
        a.pose == b.pose && a.velocity == b.velocity
    })
}

#[derive(PartialEq)]
struct ImpactState {
    fraction: u64,
    sequence: usize,
    rotational: bool,
    poses: [Pose2d; 2],
    normal: [f64; 2],
    motion: Vec<[f64; 4]>,
}

fn digest(w: &PhysicsWorld2d) -> Vec<ImpactState> {
    w.ccd_impact_batches()
        .flat_map(|batch| batch.impacts)
        .map(|h| {
            let motion = h
                .point_motion()
                .iter()
                .map(|p| {
                    let impulse = p.solved_impulse.unwrap();
                    [
                        p.normal_speed,
                        p.tangent_speed,
                        impulse.normal,
                        impulse.tangent,
                    ]
                })
                .collect();
            ImpactState {
                fraction: h.fraction.to_bits(),
                sequence: h.sequence,
                rotational: h.rotational,
                poses: h.poses,
                normal: h.manifold.normal,
                motion,
            }
        })
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("matrix") => matrix(args.get(2).is_some_and(|arg| arg == "causal")),
        Some("measure") => measure(
            &args[2],
            args[3].parse()?,
            args.get(4).is_some_and(|arg| arg == "causal"),
            None,
        ),
        Some("parallel" | "combined") => measure(
            &args[2],
            args[3].parse()?,
            args.get(4).is_some_and(|arg| arg == "causal"),
            Some((args[5].parse()?, args.get(6).map(String::as_str))),
        ),
        _ => return Err("usage: physics_rotational_ccd matrix | measure WORKLOAD TICKS".into()),
    }
    Ok(())
}

fn measure(name: &str, ticks: usize, causal: bool, workers: Option<(usize, Option<&str>)>) {
    use gamorama5000_engine::physics::{PhysicsExecutionConfig2d, PhysicsExecutor2d};
    let mut w = world(60);
    let mut pool = workers.filter(|&(n, _)| n > 0).map(|(n, mode)| {
        PhysicsExecutor2d::new(
            n,
            PhysicsExecutionConfig2d {
                angular_geometry: mode != Some("solver"),
                velocity_islands: matches!(mode, Some("solver" | "both")),
            },
        )
        .unwrap()
    });
    let solver_stats = workers.is_some_and(|(_, mode)| mode.is_some());
    w.set_detailed_contact_tracking(name == "factory-detail");
    w.set_contact_tracking(name == "factory-detail");
    if name == "advance-limit" || causal {
        let mut limits = w.ccd_config();
        if name == "advance-limit" {
            limits.max_advances = 1;
        }
        if causal {
            limits.advancement = gamorama5000_engine::physics::ccd::CcdAdvancement2d::CausalGroups;
        }
        w.set_ccd_config(limits).unwrap();
    }
    let mut reset = Vec::new();
    if name.starts_with("large") {
        for i in 0..10_000 {
            add(
                &mut w,
                fixture(
                    [3.0 * f64::from(i % 100), 8.0 + 3.0 * f64::from(i / 100)],
                    0.0,
                    rect(0.25, 0.25),
                    [0.0; 2],
                    0.0,
                    None,
                ),
                0.5,
                false,
            );
        }
    }
    let groups = match name {
        "factory" | "factory-detail" | "factory-skew" => 32,
        "factory-wide" => 96,
        "exhaustion-wide" => 48,
        "exhaustion-budget" => 432,
        "dynamic" | "mixed" => 128,
        _ => 1,
    };
    for group in 0..groups {
        let base = 8.0 * f64::from(group);
        let dynamic = matches!(name, "dynamic" | "mixed");
        let linear_only = name == "linear" || (name == "mixed" && group % 2 == 0);
        let spin = match name {
            "small-angle" => 0.02,
            "high-rate" => 1700.0,
            "multiple" | "advance-limit" | "factory" | "factory-detail" | "factory-wide"
            | "factory-skew" => 260.0,
            _ if linear_only => 0.0,
            _ => 75.0,
        };
        let rotor = fixture(
            [base, 0.0],
            if name == "factory-skew" {
                f64::from(group % 17) * 0.003
            } else {
                0.0
            },
            rect(1.8, 0.03),
            [0.0; 2],
            spin,
            (dynamic && !linear_only).then_some(4.0),
        );
        let ccd = name != "off" && name != "large-off";
        let arm = add(&mut w, rotor, 0.8, ccd);
        if rotor.velocity != Velocity2d::default() || rotor.mass.is_some() {
            reset.push((arm, rotor));
        }
        let circles = match name {
            "factory" | "factory-detail" | "factory-wide" | "factory-skew" => 8,
            "multiple" | "advance-limit" => 3,
            "exhaustion" | "exhaustion-wide" | "exhaustion-budget" => 2,
            _ => 1,
        };
        for i in 0..circles {
            let angle = 0.6 + f64::from(i) * 0.29;
            let reach = if name == "grazing" || name.starts_with("exhaustion") {
                1.8_f64.hypot(0.03) + 0.075 + if name == "grazing" { 1e-4 } else { 0.0 }
            } else {
                1.15 + f64::from(i % 2) * 0.28
            };
            let target = if linear_only {
                fixture([base, 2.0], 0.0, disk(0.075), [0.0, -240.0], 0.0, Some(1.0))
            } else {
                fixture(
                    [base + reach * angle.cos(), reach * angle.sin()],
                    0.0,
                    if dynamic {
                        rect(0.09, 0.035)
                    } else {
                        disk(0.075)
                    },
                    [0.0; 2],
                    if dynamic { -40.0 } else { 0.0 },
                    Some(1.0),
                )
            };
            let id = add(&mut w, target, 0.8, ccd);
            reset.push((id, target));
        }
    }
    if workers.is_some() {
        print!(
            "tick,wall_ns,toi_ns,dispatch_ns,wait_ns,reduction_ns,worker_sum_ns,worker_peak_ns,samples,worker_samples,applied_samples,tasks,waves,worker_batches,peak_worker_samples,repeated,proofs,exclusions,impacts,candidates,angular_tests,advances,bytes,executor_bytes,stack_bytes,digest,outcome"
        );
        if solver_stats {
            print!(
                ",network_ns,solver_prepare_ns,solver_ns,observe_ns,islands,solver_batches,solver_fallbacks,solver_bytes"
            );
        }
        println!();
    } else {
        println!(
            "tick,wall_ns,prepare_ns,traversal_ns,toi_ns,resolution_ns,advance_ns,candidates,angular_tests,angular_samples,advances,impacts,reserved_bytes,outcome,discrete_sync_ns,tree_visits,leaf_examinations,ordinary_scratch_grew,ccd_workspace_grew,prefix_checks,prefix_exclusions,groups,largest,depth,budget_ns"
        );
    }
    let mut previous_workspace = 0;
    for i in 0..ticks + 50 {
        for &(id, f) in &reset {
            w.teleport(id, f.pose).unwrap();
            w.set_velocity(id, f.velocity).unwrap();
        }
        let clock = std::time::Instant::now();
        let result = if let Some(pool) = &mut pool {
            w.step_with_executor_profiled(pool)
        } else {
            w.step_profiled()
        };
        let ns = clock.elapsed().as_nanos();
        let workspace = result
            .as_ref()
            .map_or(previous_workspace, |(report, _)| report.ccd.reserved_bytes);
        let grew = workspace > previous_workspace;
        previous_workspace = workspace;
        if i < 50 {
            continue;
        }
        let tick = i - 50;
        if workers.is_some() {
            let (s, t, status) = match result {
                Ok((report, timing)) => (report.ccd, timing.ccd, String::from("ok")),
                Err(error) => (
                    w.failed_ccd_work().unwrap_or_default(),
                    Default::default(),
                    error.to_string().replace(',', " "),
                ),
            };
            let bytes = pool.as_ref().map_or((0, 0), |pool| {
                let memory = pool.geometry_storage();
                (memory.reserved_bytes, memory.requested_stack_bytes)
            });
            print!(
                "{tick},{ns},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:016x},{status}",
                t.time_of_impact.as_nanos(),
                t.parallel.dispatch.as_nanos(),
                t.parallel.wait.as_nanos(),
                t.parallel.reduction.as_nanos(),
                t.parallel.worker_sum.as_nanos(),
                t.parallel.worker_peak.as_nanos(),
                s.angular_samples,
                s.parallel.worker_samples,
                s.parallel.applied_samples,
                s.parallel.tasks,
                s.parallel.waves,
                s.parallel.worker_batches,
                s.parallel.peak_worker_samples,
                s.parallel.repeated_on_caller,
                s.angular_prefix_checks,
                s.angular_prefix_exclusions,
                s.impacts,
                s.candidates,
                s.angular_tests,
                s.advances,
                s.reserved_bytes,
                bytes.0,
                bytes.1,
                state_hash(&w)
            );
            if solver_stats {
                print!(
                    ",{},{},{},{},{},{},{},{}",
                    t.touching_network.as_nanos(),
                    t.constraint_preparation.as_nanos(),
                    t.velocity_solve.as_nanos(),
                    t.impact_observations.as_nanos(),
                    s.solver.islands,
                    s.solver.batches,
                    s.solver.fallbacks,
                    pool.as_ref()
                        .map_or(0, PhysicsExecutor2d::solver_reserved_bytes)
                );
            }
            println!();
            continue;
        }
        match result {
            Ok((report, timing)) => {
                let s = report.ccd;
                let t = timing.ccd;
                println!(
                    "{tick},{ns},{},{},{},{},{},{},{},{},{},{},{},ok,{},{},{},{},{},{},{},{},{},{},{}",
                    t.preparation.as_nanos(),
                    t.traversal.as_nanos(),
                    t.time_of_impact.as_nanos(),
                    t.resolution.as_nanos(),
                    t.advancement.as_nanos(),
                    s.candidates,
                    s.angular_tests,
                    s.angular_samples,
                    s.advances,
                    s.impacts,
                    s.reserved_bytes,
                    (timing.detection.geometry_refresh + timing.detection.tree_maintenance)
                        .as_nanos(),
                    s.tree_visits,
                    s.leaf_examinations,
                    u8::from(report.scratch_grew),
                    u8::from(grew),
                    s.angular_prefix_checks,
                    s.angular_prefix_exclusions,
                    s.causal_groups,
                    s.largest_causal_group,
                    s.peak_group_advances,
                    t.causal_budget.as_nanos(),
                );
            }
            Err(error) => println!(
                "{tick},{ns},,,,,,,,,,,,{},,,,,,,,,,,",
                error.to_string().replace(',', " ")
            ),
        }
    }
}

fn state_hash(world: &PhysicsWorld2d) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let mut mix = |v: u64| hash = (hash ^ v).wrapping_mul(0x100000001b3);
    mix(world.completed_ticks());
    for (_, b) in world.bodies() {
        b.pose
            .position
            .into_iter()
            .chain([b.pose.angle])
            .chain(b.velocity.linear)
            .chain([b.velocity.angular])
            .for_each(|v| mix(v.to_bits()));
    }
    for hit in world.ccd_impact_batches().flat_map(|batch| batch.impacts) {
        mix(hit.fraction.to_bits());
        mix(hit.sequence as u64);
        hit.manifold
            .normal
            .into_iter()
            .for_each(|v| mix(v.to_bits()));
        for point in hit.point_motion() {
            if let Some(impulse) = point.solved_impulse {
                mix(impulse.normal.to_bits());
                mix(impulse.tangent.to_bits());
            }
        }
    }
    hash
}
