use super::experiment_fixtures::{Fixture, PERF, SHORT};
use super::{experiment_settings, experiment_trace};
use crate::physics::BodyState2d;
use std::env;
use std::fs::{self, File};
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

#[derive(Default)]
struct BodyMeasure {
    start_x: f64,
    last_moving: u64,
    x_path: f64,
    k_peak: f64,
    omega_peak: f64,
    post_contact_peak_y: f64,
    first_contact: Option<[f64; 3]>,
    escaped_tick: u64,
    // (lin², angular², translational KE, rotational KE, gravitational PE)
    samples: Vec<[f64; 5]>,
}

fn mix(hash: &mut u64, value: u64) {
    for b in value.to_le_bytes() {
        *hash = (*hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
}

fn state_sample(state: BodyState2d, gravity: [f64; 2]) -> [f64; 5] {
    let [vx, vy] = state.velocity.linear;
    let [x, y] = state.pose.position;
    let mass = state.mass.unwrap().mass;
    let v2 = vx * vx + vy * vy;
    let w2 = state.velocity.angular.powi(2);
    [
        v2,
        w2,
        0.5 * mass * v2,
        0.5 * state.inertia * w2,
        -mass * (x * gravity[0] + y * gravity[1]),
    ]
}

fn case(
    out: &mut impl Write,
    directory: &Path,
    name: &str,
    hz: u32,
    e: f64,
    seconds: u32,
    raw: bool,
) {
    let mut fixture = Fixture::new(name, hz, e, 8);
    let mut last: Vec<_> = fixture
        .dynamic
        .iter()
        .map(|id| fixture.world.body(*id).unwrap())
        .collect();
    let mut measures: Vec<_> = last
        .iter()
        .map(|s| BodyMeasure {
            start_x: s.pose.position[0],
            post_contact_peak_y: f64::NEG_INFINITY,
            ..BodyMeasure::default()
        })
        .collect();
    let static_states: Vec<_> = fixture
        .fixed
        .iter()
        .map(|b| fixture.world.body(*b).unwrap())
        .collect();
    let motor_states: Vec<_> = fixture
        .kinematic
        .iter()
        .map(|b| fixture.world.body(*b).unwrap().velocity)
        .collect();
    let key = format!("{name}-{hz}-{e}-{seconds}");
    let output = (experiment_settings::TRACE && raw).then(|| {
        Box::new(BufWriter::new(
            File::create(directory.join(format!("{key}.psv"))).unwrap(),
        )) as Box<dyn Write>
    });
    experiment_trace::start(output, fixture.gravity);
    let cap = u64::from(hz) * u64::from(seconds);
    let mut digest = 0xcbf29ce484222325;
    let mut failure = String::new();
    let mut first_contact = 0;
    let mut prepared = 0;
    let mut correction = 0;
    for attempt in 1..=cap {
        fixture.tick_input();
        let report = match fixture.world.step() {
            Ok(report) => report,
            Err(error) => {
                failure = format!("{attempt}:{error:?}");
                for (&id, state) in fixture.dynamic.iter().zip(&last) {
                    assert_eq!(fixture.world.body(id).unwrap(), *state);
                }
                break;
            }
        };
        let tick = report.tick;
        mix(&mut digest, tick);
        mix(&mut digest, report.prepared_points as u64);
        mix(&mut digest, report.cache_hits as u64);
        if first_contact == 0 && report.prepared_points > 0 {
            first_contact = tick;
        }
        prepared += report.prepared_points;
        correction += report.correction_points;
        for ((&id, last), m) in fixture.dynamic.iter().zip(&mut last).zip(&mut measures) {
            let state = fixture.world.body(id).unwrap();
            let [x, y] = state.pose.position;
            let [vx, vy] = state.velocity.linear;
            let angular = state.velocity.angular;
            for value in [x, y, state.pose.angle, vx, vy, angular] {
                mix(&mut digest, value.to_bits());
            }
            let sample = state_sample(state, fixture.gravity);
            if sample[0] > 1e-8 || sample[1] > 1e-8 {
                m.last_moving = tick;
            }
            if m.escaped_tick == 0 && fixture.floor_right.is_some() && y < -24.0 {
                m.escaped_tick = tick;
            }
            if first_contact > 0 {
                m.post_contact_peak_y = m.post_contact_peak_y.max(y);
                if first_contact == tick {
                    m.first_contact = Some([vx, vy, angular]);
                }
            }
            m.k_peak = m.k_peak.max(sample[2] + sample[3]);
            m.omega_peak = m.omega_peak.max(angular.abs());
            m.x_path += (x - last.pose.position[0]).abs();
            m.samples.push(sample);
            *last = state;
        }
        for (&id, state) in fixture.fixed.iter().zip(&static_states) {
            assert_eq!(fixture.world.body(id).unwrap(), *state);
        }
        for (&id, v) in fixture.kinematic.iter().zip(&motor_states) {
            assert_eq!(fixture.world.body(id).unwrap().velocity, *v);
        }
    }
    let n = fixture.world.completed_ticks();
    let counts = experiment_trace::finish();
    assert!(counts.min_normal >= 0.0);
    writeln!(out, "case|{key}|{name}|{hz}|{e}|{seconds}|{n}|{digest:016x}|{first_contact}|{prepared}|{correction}|{failure}").unwrap();
    for (i, (m, state)) in measures.iter().zip(&last).enumerate() {
        let window = m.samples.len().saturating_sub(5 * hz as usize);
        let mean = |values: &[[f64; 5]]| {
            if values.is_empty() {
                return [0.0; 5];
            }
            std::array::from_fn(|index| {
                values.iter().map(|row| row[index]).sum::<f64>() / values.len() as f64
            })
        };
        writeln!(
            out,
            "body|{key}|{i}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{:?}",
            m.last_moving,
            m.escaped_tick,
            state.pose.position[0] - m.start_x,
            m.x_path,
            m.k_peak,
            m.omega_peak,
            state.pose.position,
            state.velocity.linear,
            mean(&m.samples),
            mean(&m.samples[window..]),
            m.samples.last().copied().unwrap_or([0.0; 5]),
            state.velocity.angular,
            m.post_contact_peak_y,
            m.first_contact.unwrap_or([0.0; 3]),
        )
        .unwrap();
    }
    if experiment_settings::TRACE {
        writeln!(
            out,
            "contacts|{key}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}",
            counts.points,
            counts.pairs,
            counts.targets,
            counts.persistent,
            counts.feature_changes,
            counts.eligible,
            counts.two,
            counts.suppressed,
            counts.warm_eligible,
            counts.warm_hits,
            counts.cache_misses,
            counts.cache_rejected,
            counts.active,
            counts.fallback,
            counts.max_local_residual,
            counts.max_global_residual,
            counts.global_residual_sum_sq,
            counts.max_complementarity_product,
            counts.min_normal,
            counts.depth_sq,
            counts.depth_max,
            counts.cache_invalidated
        )
        .unwrap();
        writeln!(
            out,
            "energy|{key}|{:?}|{:?}|{}|{}|{}",
            counts.energy,
            counts.external,
            counts.max_energy_closure,
            counts.max_normal,
            counts.max_tangent
        )
        .unwrap();
    }
}

#[test]
fn research_matrix() {
    let Ok(path) = env::var("CONTACT_MATRIX") else {
        return;
    };
    let directory = Path::new(&path);
    fs::create_dir_all(directory).unwrap();
    let mut out = BufWriter::new(File::create(directory.join("matrix.psv")).unwrap());
    writeln!(
        out,
        "configuration|{}|{}",
        experiment_settings::MODE,
        experiment_settings::TRACE
    )
    .unwrap();
    for name in ["finite", "extended"] {
        for hz in [30, 60, 120] {
            for e in [0.0, 0.4, 0.65, 0.9] {
                let raw = hz == 30 && e == 0.65;
                case(&mut out, directory, name, hz, e, 240, raw);
            }
        }
    }
    for name in ["finite", "extended"] {
        case(&mut out, directory, name, 60, 0.9, 1800, false);
    }
    for &(name, seconds) in SHORT {
        let e = if matches!(name, "circle_repeat" | "reentry") {
            0.9
        } else {
            0.65
        };
        case(
            &mut out,
            directory,
            name,
            60,
            e,
            seconds,
            matches!(
                name,
                "supported_corner"
                    | "corner"
                    | "circle_floor"
                    | "kinematic_support"
                    | "small_gravity_corner"
            ),
        );
    }
    if experiment_settings::TRACE {
        for &name in PERF {
            case(&mut out, directory, name, 60, 0.0, 5, false);
        }
    }
    out.flush().unwrap();
}

#[test]
fn research_sensitivity_and_benchmark_counters() {
    let Ok(path) = env::var("CONTACT_EXTRA") else {
        return;
    };
    let directory = Path::new(&path);
    let mut out = BufWriter::new(File::create(directory.join("supplement.psv")).unwrap());
    writeln!(
        out,
        "configuration|{}|{}",
        experiment_settings::MODE,
        experiment_settings::TRACE
    )
    .unwrap();
    for delta in [-4, -3, -2, -1, 1, 2, 3, 4] {
        case(
            &mut out,
            directory,
            &format!("perturb_{delta}"),
            30,
            0.65,
            240,
            false,
        );
    }
    case(&mut out, directory, "extended", 30, 0.9, 1800, false);
    // The 300-step scout spans the 280 profiled steps and an additional 20.
    for name in PERF {
        case(&mut out, directory, name, 60, 0.0, 280 / 60 + 1, false);
    }
    out.flush().unwrap();
}

#[test]
fn research_performance() {
    let Ok(path) = env::var("CONTACT_PERF") else {
        return;
    };
    assert!(!experiment_settings::TRACE);
    let mut out = BufWriter::new(File::create(path).unwrap());
    writeln!(out, "variant,workload,iteration,prepare_ns,velocity_ns,step_ns,normal_kernel_ns,tangent_kernel_ns,points,groups,two_points,rollback_reserved,constraint_reserved,cache_reserved,prepared_live,cache_live").unwrap();
    for &name in PERF {
        let mut f = Fixture::new(name, 60, 0.0, 8);
        for _ in 0..100 {
            f.world.step().unwrap();
        }
        let mut velocities = Vec::new();
        let mut impulses = Vec::new();
        for sample in 0..180 {
            let (report, timing) = f.world.step_profiled().unwrap();
            let s = &mut f.world.simulation.constraints;
            let groups = s.groups.len();
            let two = s.groups.iter().filter(|group| group.len == 2).count();
            velocities.clear();
            velocities.extend(f.world.bodies.iter().map(|(_, body)| body.velocity));
            impulses.clear();
            impulses.extend(s.rows.iter().map(|row| row.impulse));
            let work = s.rows.len();
            let mut kernels = [0; 2];
            for i in [sample % 2, (sample + 1) % 2] {
                let start = Instant::now();
                s.bench_component(&mut f.world.bodies, i == 0).unwrap();
                kernels[i] = start.elapsed().as_nanos();
                black_box(work);
                for (body, &velocity) in f.world.bodies.values_mut().zip(&velocities) {
                    body.velocity = velocity;
                }
                for (row, &impulse) in s.rows.iter_mut().zip(&impulses) {
                    row.impulse = impulse;
                }
            }
            writeln!(
                out,
                "{},{name},{sample},{},{},{},{},{},{work},{groups},{two},{},{},{},{},{}",
                experiment_settings::MODE,
                timing.prepare.as_nanos(),
                timing.velocity.as_nanos(),
                timing.total.as_nanos(),
                kernels[0],
                kernels[1],
                report.storage.rollback_reserved,
                report.storage.constraint_reserved,
                report.storage.cache_reserved,
                report.storage.constraint_live,
                report.storage.cache_live,
            )
            .unwrap();
        }
    }
    out.flush().unwrap();
}
