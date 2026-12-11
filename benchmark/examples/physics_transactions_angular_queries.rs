//! Independent interval fixtures and sustained edit, query and sensor profiles.

#[path = "physics_rotational_ccd_support/reference.rs"]
mod reference;

use gamorama5000_engine::physics::query::{
    AngularSweepOutcome2d, GeometryFilter2d, RotationalSweep2d,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, BodyPatch2d, ClearancePolicy2d, ColliderDesc2d, ColliderId,
    ColliderPatch2d, MassProperties2d, PhysicsEdit2d, PhysicsWorld2d, Pose2d, SensorTransition2d,
    Shape2d, StepConfig2d, Velocity2d,
};
use std::f64::consts::{PI, TAU};
use std::hint::black_box;
use std::time::Instant;

const CLEARANCE: ClearancePolicy2d = ClearancePolicy2d::Require {
    allow_touching: true,
    include_sensors: false,
    respect_filters: true,
};

#[derive(Clone, Copy)]
struct FixtureBody {
    pose: Pose2d,
    velocity: Velocity2d,
    shape: Shape2d,
}

fn world(hz: u32) -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: hz,
        gravity: [0.0; 2],
        velocity_iterations: 16,
        ..Default::default()
    })
    .unwrap()
}

fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}
fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}
fn polar(r: f64, angle: f64) -> [f64; 2] {
    [r * angle.cos(), r * angle.sin()]
}

fn body(at: [f64; 2], angle: f64, shape: Shape2d, linear: [f64; 2], angular: f64) -> FixtureBody {
    FixtureBody {
        pose: Pose2d {
            position: at,
            angle,
        },
        velocity: Velocity2d { linear, angular },
        shape,
    }
}

fn add(
    w: &mut PhysicsWorld2d,
    b: FixtureBody,
    dynamic: bool,
    sensor: bool,
    track: bool,
) -> (BodyId, ColliderId) {
    let mode = if dynamic {
        BodyMode2d::Dynamic {
            velocity: b.velocity,
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        }
    } else if b.velocity != Velocity2d::default() {
        BodyMode2d::Kinematic {
            velocity: b.velocity,
        }
    } else {
        BodyMode2d::Static
    };
    let id = w.create_body(BodyDesc2d { pose: b.pose, mode }).unwrap();
    let mut desc = ColliderDesc2d::new(b.shape);
    desc.material.restitution = 1.0;
    desc.material.friction = 0.0;
    desc.sensor = sensor;
    let collider = w.attach_collider(id, desc).unwrap();
    if track {
        w.set_sensor_continuous(collider, true).unwrap();
    }
    (id, collider)
}

fn random(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> 40) as f64 / f64::from(1 << 24)
}

fn matrix() {
    println!(
        "hz,family,case,length,width,radius,phase,angle,turn,relative_x,relative_y,reference,reference_first,expected,observed,counts_missing,counts_extra,timing_error,gaps,candidates,angular_samples,rejected"
    );
    let mut seed = 0xac51_05a3_da60_ca40_u64;
    for hz in [30, 60, 120, 240] {
        let rate = f64::from(hz);
        for family in 0..4 {
            for i in 0_usize..48 {
                let direction = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                let length = 1.0 + random(&mut seed) * 0.9;
                let width = [0.007, 0.02, 0.08, 0.13][i % 4];
                let radius = 0.012 + random(&mut seed) * 0.06;
                let phase = 0.55 + random(&mut seed) * 0.4;
                let angle = [0.0, 0.24, -0.81, 1.2][i / 2 % 4];
                let turn = [0.82, 1.35, TAU, 2.0 * TAU, 3.0 * TAU, 0.25][i / 4 % 6];
                let reach = if family == 1 {
                    length.hypot(width) + radius + [0.0002, -0.0002, 0.0, 0.001][i % 4]
                } else {
                    length * 0.7
                };
                let at = polar(reach, angle + direction * phase);
                let combined = family >= 2;
                let va = if combined {
                    [0.08 * rate, 0.03 * rate]
                } else {
                    [0.0; 2]
                };
                let vb = if combined {
                    [-0.09 * rate, 0.06 * rate]
                } else {
                    [0.0; 2]
                };
                let a = body(
                    [0.0; 2],
                    angle,
                    rect(length, width),
                    va,
                    direction * turn * rate,
                );
                let target = if family == 3 {
                    rect(radius * 1.8, radius)
                } else {
                    disk(radius)
                };
                let b = body(
                    at,
                    angle + 0.25,
                    target,
                    vb,
                    if family == 3 {
                        -direction * 0.65 * turn * rate
                    } else {
                        0.0
                    },
                );
                let reference = if family == 0 {
                    let width = ((width + radius) / reach).asin();
                    ("analytical", analytic_events(phase, width, turn))
                } else if family == 1 && i % 4 != 1 {
                    (
                        if i % 4 == 2 {
                            "analytical_tangent"
                        } else {
                            "analytical_clear"
                        },
                        Vec::new(),
                    )
                } else {
                    ("mesh_witnessed", sampled_events([a, b], rate))
                };
                let reference_first = match reference::entry([a, b], hz) {
                    reference::Entry::Hit(fraction) => fraction.to_string(),
                    reference::Entry::Clear => "clear".to_owned(),
                    reference::Entry::Persistent => "initial".to_owned(),
                    reference::Entry::Unresolved => "unresolved".to_owned(),
                };
                let mut w = world(hz);
                add(&mut w, a, false, true, true);
                add(&mut w, b, false, false, false);
                let result = w.step();
                let events: Vec<_> = w
                    .sensor_observation_batches()
                    .flat_map(|b| b.observations)
                    .filter(|e| e.transition != SensorTransition2d::CoverageLost)
                    .map(|e| (e.transition == SensorTransition2d::Enter, e.fraction))
                    .collect();
                let stats = result.as_ref().map(|r| r.sensors).unwrap_or_default();
                let count = |v: &[(bool, f64)], enters| v.iter().filter(|e| e.0 == enters).count();
                let differences = |a: &[(bool, f64)], b: &[(bool, f64)]| {
                    [true, false]
                        .into_iter()
                        .map(|kind| count(a, kind).saturating_sub(count(b, kind)))
                        .sum::<usize>()
                };
                let timing = if events.len() == reference.1.len() {
                    events
                        .iter()
                        .zip(&reference.1)
                        .map(|(a, b)| (a.1 - b.1).abs())
                        .fold(0.0, f64::max)
                } else {
                    f64::NAN
                };
                let fill = |v: &[(bool, f64)]| {
                    v.iter()
                        .map(|(inside, t)| format!("{}{t:.12}", if *inside { '+' } else { '-' }))
                        .collect::<Vec<_>>()
                        .join("|")
                };
                let gone = result
                    .err()
                    .map_or_else(String::new, |e| e.to_string().replace(',', " "));
                println!(
                    "{hz},{family},{i},{length},{width},{radius},{phase},{angle},{},{},{},{},{reference_first},{},{},{},{},{timing:.12e},{},{},{},{gone}",
                    turn * direction,
                    (vb[0] - va[0]) / rate,
                    (vb[1] - va[1]) / rate,
                    reference.0,
                    fill(&reference.1),
                    fill(&events),
                    differences(&reference.1, &events),
                    differences(&events, &reference.1),
                    stats.inconclusive_angular_pairs,
                    stats.candidates,
                    stats.angular_samples
                );
            }
        }
    }
}

fn analytic_events(phase: f64, width: f64, turn: f64) -> Vec<(bool, f64)> {
    let mut result = Vec::new();
    for i in -1..9 {
        let center = phase + f64::from(i) * PI;
        let (lo, hi) = (center - width, center + width);
        if lo < turn && hi > 0.0 {
            result.push((true, lo.max(0.0) / turn));
            if hi <= turn {
                result.push((false, hi / turn));
            }
        }
    }
    result
}

fn sampled_events(bodies: [FixtureBody; 2], rate: f64) -> Vec<(bool, f64)> {
    let inside = |f| reference::geometry(bodies, rate, f).0 < 0.0;
    let mut result = Vec::new();
    let mut previous = inside(0.0);
    if previous {
        result.push((true, 0.0));
    }
    for i in 1..=32_768 {
        let end = f64::from(i) / 32768.0;
        let state = inside(end);
        if state != previous {
            let (mut lo, mut hi) = (end - 1.0 / 32768.0, end);
            for _ in 0..38 {
                let mid = lo.midpoint(hi);
                if inside(mid) == previous {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            result.push((state, lo.midpoint(hi)));
            previous = state;
        }
    }
    result
}

fn edits(case: &str, count: usize) {
    let mut w = world(60);
    if case == "active" {
        w.set_gravity([0.0, -9.81]).unwrap();
        let floor = body([-1.0, -0.7], 0.0, rect(5.0, 0.5), [0.0; 2], 0.0);
        add(&mut w, floor, false, false, false);
        w.set_detailed_contact_tracking(true);
    }
    if case == "large-clearance" {
        for i in 0..10_000 {
            let at = [2.0 * f64::from(i % 100), 6.0 + 2.0 * f64::from(i / 100)];
            add(
                &mut w,
                body(at, 0.0, rect(0.4, 0.2), [0.0; 2], 0.0),
                false,
                false,
                false,
            );
        }
    }
    let objects: Vec<_> = (0..if case == "multi" { 64 } else { 1 })
        .map(|i| {
            add(
                &mut w,
                body([-1.0, f64::from(i) * 2.0], 0.0, disk(0.2), [0.0; 2], 0.0),
                true,
                false,
                false,
            )
        })
        .collect();
    add(
        &mut w,
        body([0.0; 2], 0.0, rect(0.05, 1.0), [0.0; 2], 0.0),
        false,
        false,
        false,
    );
    if case == "active" {
        for _ in 0..20 {
            w.step().unwrap();
        }
    }
    println!("trial,time_ns,checks,changed,bytes,rejected");
    for i in 0..count + 50 {
        let value = if i.is_multiple_of(2) { 0.27 } else { 0.37 };
        let mut batch = Vec::new();
        for &(id, col) in &objects {
            let mut p = BodyPatch2d::default();
            let mut q = ColliderPatch2d::default();
            let mut desc = w.collider(col).unwrap().desc;
            if matches!(case, "velocity" | "individual-velocity") {
                p.velocity = Some(Velocity2d {
                    linear: [value, 0.0],
                    angular: value,
                });
            } else if matches!(case, "material" | "active") {
                desc.material.restitution = value;
                q.desc = Some(desc);
            } else {
                p.mass = Some(MassProperties2d {
                    mass: 1.0 + value,
                    bare_inertia: 1.0,
                });
                desc.shape = disk(if case == "rejected" { 1.4 } else { value });
                q.desc = Some(desc);
            }
            batch.push(PhysicsEdit2d::Body(id, p));
            if q.desc.is_some() {
                batch.push(PhysicsEdit2d::Collider(col, q));
            }
        }
        let now = Instant::now();
        let result = if matches!(case, "individual" | "individual-velocity") {
            for edit in &batch {
                match *edit {
                    PhysicsEdit2d::Body(id, p) => {
                        if let Some(velocity) = p.velocity {
                            w.set_velocity(id, velocity).unwrap();
                        } else {
                            w.set_mass(id, p.mass.unwrap()).unwrap();
                        }
                    }
                    PhysicsEdit2d::Collider(id, p) => w.edit_collider(id, p.desc.unwrap()).unwrap(),
                    _ => unreachable!(),
                }
            }
            None
        } else {
            Some(w.apply_edits(
                &batch,
                if matches!(case, "clearance" | "large-clearance" | "rejected") {
                    CLEARANCE
                } else {
                    ClearancePolicy2d::Ignore
                },
            ))
        };
        let time = now.elapsed().as_nanos();
        let rejected = result.as_ref().is_some_and(Result::is_err);
        let report = result.and_then(Result::ok);
        if i >= 50 {
            println!(
                "{},{time},{},{},{},{rejected}",
                i - 50,
                report.map_or(0, |r| r.clearance_checks),
                report.map_or(0, |r| r.changed_bodies + r.changed_colliders),
                report.map_or(0, |r| r.temporary_bytes)
            );
        }
    }
}

fn queries(case: &str, count: usize) {
    let mut w = world(60);
    let long = 1.8_f64;
    let width = 0.03_f64;
    if case == "large" {
        for i in 0..10_000 {
            add(
                &mut w,
                body(
                    [f64::from(i % 100) * 2.0, f64::from(i / 100) * 2.0 + 6.0],
                    0.0,
                    disk(0.2),
                    [0.0; 2],
                    0.0,
                ),
                false,
                false,
                false,
            );
        }
    } else if case == "dense" {
        for i in 0..220 {
            add(
                &mut w,
                body(
                    polar(1.4 + f64::from(i % 3) * 0.08, 0.4 + f64::from(i) * 0.003),
                    0.0,
                    disk(0.035),
                    [0.0; 2],
                    0.0,
                ),
                false,
                false,
                false,
            );
        }
    }
    let reach = if matches!(case, "clear" | "tangent") {
        long.hypot(width) + 0.09 + if case == "clear" { 0.0001 } else { 0.0 }
    } else {
        1.2
    };
    add(
        &mut w,
        body(polar(reach, 0.8), 0.0, disk(0.09), [0.0; 2], 0.0),
        false,
        false,
        false,
    );
    let mut sweep = RotationalSweep2d::new(
        Pose2d::default(),
        rect(long, width),
        [0.0; 2],
        if case == "small-angle" { 0.001 } else { TAU },
    );
    if case == "budget" {
        sweep.max_angular_samples = 2;
    }
    println!("trial,time_ns,candidates,samples,visits,status");
    for i in 0..count + 50 {
        let t = Instant::now();
        let result = black_box(
            w.query_rotational_sweep(sweep, GeometryFilter2d::default())
                .unwrap(),
        );
        let time = t.elapsed().as_nanos();
        if i >= 50 {
            let status = match result.outcome {
                AngularSweepOutcome2d::Clear => "clear",
                AngularSweepOutcome2d::Impact(_) => "hit",
                AngularSweepOutcome2d::InitialOverlap(_) => "initial",
                _ => "inconclusive",
            };
            println!(
                "{},{time},{},{},{},{status}",
                i - 50,
                result.stats.narrow_tests,
                result.angular_samples,
                result.stats.node_visits
            );
        }
    }
}

fn sensors(case: &str, count: usize) {
    let mut w = world(60);
    let mut reset = Vec::new();
    let lanes = if matches!(case, "dense" | "details" | "ccd") {
        24
    } else {
        1
    };
    for i in 0..lanes {
        let origin = f64::from(i) * 6.0;
        let a = body(
            [0.0, origin],
            0.0,
            rect(1.8, 0.03),
            [0.0; 2],
            match case {
                "multi-revolution" => 3.0 * TAU * 60.0,
                "single" => 1.3 * 60.0,
                _ => TAU * 60.0,
            },
        );
        let target = polar(if case == "clear" { 1.96 } else { 1.25 }, 0.8);
        let (arm, _) = add(&mut w, a, false, true, case != "off");
        reset.push((arm, a));
        add(
            &mut w,
            body(
                [target[0], origin + target[1]],
                0.0,
                disk(0.09),
                [0.0; 2],
                0.0,
            ),
            false,
            false,
            false,
        );
        if case == "ccd" {
            let shot = body([-2.0, origin - 0.65], 0.0, disk(0.12), [220.0, 0.0], 0.0);
            let (ball, _) = add(&mut w, shot, true, false, false);
            reset.push((ball, shot));
            add(
                &mut w,
                body([1.1, origin - 0.65], 0.0, rect(0.04, 0.4), [0.0; 2], 0.0),
                false,
                false,
                false,
            );
            w.set_body_ccd(ball, true).unwrap();
        }
    }
    w.set_detailed_contact_tracking(case == "details");
    if case == "budget" {
        let mut cfg = w.continuous_sensor_config();
        cfg.max_angular_samples_per_tick = 1;
        w.set_continuous_sensor_config(cfg).unwrap();
    }
    println!("trial,time_ns,observe_ns,candidates,samples,transitions,gaps,bytes,ccd");
    for i in 0..count + 50 {
        for &(id, b) in &reset {
            w.teleport(id, b.pose).unwrap();
            w.set_velocity(id, b.velocity).unwrap();
        }
        let t = Instant::now();
        let (r, span) = black_box(w.step_profiled().unwrap());
        let time = t.elapsed().as_nanos();
        if i >= 50 {
            let s = r.sensors;
            println!(
                "{},{time},{},{},{},{},{},{},{}",
                i - 50,
                span.sensors.as_nanos(),
                s.candidates,
                s.angular_samples,
                s.transitions,
                s.inconclusive_angular_pairs,
                s.reserved_bytes,
                r.ccd.impacts
            );
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args[1] == "matrix" {
        matrix();
        return;
    }
    let count = args[3].parse().unwrap();
    match args[1].as_str() {
        "edits" => edits(&args[2], count),
        "queries" => queries(&args[2], count),
        "sensors" => sensors(&args[2], count),
        _ => panic!("expected matrix, edits, queries or sensors"),
    }
}
