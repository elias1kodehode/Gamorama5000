//! Headless replay of the 011F startup demo for the isolated workspaces.
use std::env;
use std::fmt::Write as _;
use std::time::Duration;

use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, Pose2d, Shape2d, StepConfig2d,
    Velocity2d,
};

const START: [f64; 2] = [2.0, -5.5];
const PROBE_SPEED: f64 = 6.0;
const GRAVITY: f64 = 9.81;
const FLOOR_TOP: f64 = -13.3;

fn actor(position: [f64; 2], mode: BodyMode2d) -> BodyDesc2d {
    BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    }
}

fn replay_elapsed(sequence: &str, call: u64, hz: u64) -> Duration {
    let ns = match sequence {
        "uniform" => {
            let through = |i: u64| (i * 1_000_000_000).div_ceil(hz);
            through(call + 1) - through(call)
        }
        "native60" | "recovery" => {
            let through = |i: u64| (i * 1_000_000_000).div_ceil(60);
            through(call + 1) - through(call)
        }
        "irregular" => [5, 12, 17, 33, 1, 16, 20, 18][call as usize % 8] * 1_000_000,
        "clamped" => {
            // Model a 100 ms delivered application delta after a wall-clock stall.
            if call > 0 && call.is_multiple_of(997) {
                100_000_000
            } else {
                16_666_667
            }
        }
        "budget" => {
            // Deliberately exceed the native 100 ms wall-clock clamp.
            if call > 0 && call.is_multiple_of(997) {
                205_000_000
            } else {
                16_666_667
            }
        }
        _ => panic!("unrecognized sequence"),
    };
    Duration::from_nanos(ns)
}

fn mix(hash: &mut u64, word: u64) {
    for byte in word.to_le_bytes() {
        *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let [hz, restitution, seconds, sequence, history, warm, trace] = args.as_slice() else {
        panic!("expected hz restitution seconds sequence history warm trace-path-or-dash");
    };
    let hz: u32 = hz.parse().unwrap();
    let restitution: f64 = restitution.parse().unwrap();
    let seconds: u64 = seconds.parse().unwrap();
    let history: bool = history.parse().unwrap();
    let warm_start: bool = warm.parse().unwrap();
    let config = StepConfig2d {
        frequency_hz: hz,
        warm_start,
        ..StepConfig2d::default()
    };
    let mut runtime =
        PhysicsRuntime2d::new(config, PresentationScale2d::new(40.0).unwrap(), 4).unwrap();
    // @enable-history
    runtime.set_contact_tracking(true);
    // @start-trace
    let probe = runtime
        .spawn_bound(
            actor(
                START,
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [PROBE_SPEED, 0.0],
                        angular: 2.0,
                    },
                },
            ),
            None,
        )
        .unwrap();
    let mut create = |p, extents, mode| {
        let mut collider = ColliderDesc2d::new(Shape2d::Box {
            half_extents: extents,
        });
        collider.material.restitution = restitution;
        runtime.spawn_bound(actor(p, mode), Some(collider)).unwrap()
    };
    let dynamic = |angular| BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: [0.0; 2],
            angular,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 0.3,
        },
    };
    let floor = create([10.0, -13.6], [9.6, 0.30], BodyMode2d::Static);
    let a = create([10.0, -9.5], [0.55, 0.45], dynamic(2.25));
    let b = create([14.0, -9.0], [0.65, 0.40], dynamic(-1.9));
    let ids = [probe, floor, a, b];

    let mut hash = 0xcbf29ce484222325;
    let mut call = 0;
    let mut clock = Duration::ZERO;
    let mut attempts = 0;
    let mut begins = 0;
    let mut failed = 0;
    let mut first_error = None;
    let mut discarded = 0;
    let mut first_failure_state = String::new();
    let mut last_failure_state = String::new();
    let mut failure_repeats = 0;
    let mut recovered = false;
    let mut phase_at_first_failure = None;
    let mut min_phase_after_failure = u32::MAX;
    let mut max_phase_after_failure = 0;
    let mut admissions_after_failure = 0;
    let mut rollbacks_equal = 0;
    let mut history_collapses = 0;
    let mut first_failure_admitted_ns = 0;
    let mut first_failure_schedule = None;
    let mut first_failure_elapsed_ns = 0;
    let mut alphas_sampled = 0;
    let mut pose_hash = 0xcbf29ce484222325_u64;
    while clock < Duration::from_secs(seconds) {
        let elapsed = replay_elapsed(sequence, call, u64::from(hz));
        if sequence == "recovery" && failure_repeats == 1 && !recovered {
            runtime
                .teleport(
                    a.1,
                    Pose2d {
                        position: [10.0, -9.5],
                        angle: 0.0,
                    },
                )
                .unwrap();
            runtime
                .inputs()
                .set_velocity(a.1, Velocity2d::default())
                .unwrap();
        }
        let pose = runtime.physics().body(probe.1).unwrap().pose;
        if pose.position[0] >= 17.0 {
            runtime
                .teleport(
                    probe.1,
                    Pose2d {
                        position: START,
                        angle: 0.0,
                    },
                )
                .unwrap();
        }
        let mut pre_attempt = ids.map(|(_, body)| runtime.physics().body(body).unwrap());
        let result = runtime
            .update(elapsed, false, |tick| {
                attempts += 1;
                pre_attempt = ids.map(|(_, body)| tick.body(body).unwrap());
                Ok(())
            })
            .unwrap();
        let after = ids.map(|(_, body)| runtime.physics().body(body).unwrap());
        clock += elapsed;
        call += 1;
        let sched = result.schedule;
        let tick = runtime.physics().completed_ticks();
        // @log-admission
        discarded += sched.discarded;
        for word in [
            tick,
            u64::from(sched.remainder),
            u64::from(sched.completed),
            sched.discarded,
            u64::from(sched.failed),
            u64::from(sched.unexecuted),
            u64::from(result.event_batches),
        ] {
            mix(&mut hash, word);
        }
        for state in &after {
            for value in state
                .pose
                .position
                .into_iter()
                .chain([state.pose.angle])
                .chain(state.velocity.linear)
                .chain([state.velocity.angular])
            {
                mix(&mut hash, value.to_bits());
            }
        }
        if result.event_batches > 0 {
            for batch in runtime.contact_batches() {
                mix(&mut hash, batch.tick);
                for event in batch.events {
                    begins += u64::from(event.transition == ContactTransition::PhysicalBegin);
                    mix(&mut hash, event.transition as u64);
                    for id in event.bodies {
                        mix(
                            &mut hash,
                            ids.iter().position(|&(_, body)| body == id).unwrap() as u64,
                        );
                    }
                }
            }
        }
        if let Some(error) = &result.failure {
            failed += 1;
            rollbacks_equal += u64::from(pre_attempt == after);
            let mut state = String::new();
            for b in &after[2..] {
                write!(state, "{:?} {:?}; ", b.pose, b.velocity).unwrap();
            }
            if first_error.is_none() {
                first_error = Some((tick + 1, call, format!("{error:?}")));
                first_failure_state = state.clone();
                phase_at_first_failure = Some(sched.remainder);
                first_failure_admitted_ns = sched.admitted.as_nanos();
                first_failure_schedule = Some(sched);
                first_failure_elapsed_ns = clock.as_nanos();
            }
            failure_repeats += u64::from(first_error.as_ref().unwrap().0 == tick + 1);
            last_failure_state = state;
            // @history-failure-check
        }
        if first_error.is_some() {
            min_phase_after_failure = min_phase_after_failure.min(sched.remainder);
            max_phase_after_failure = max_phase_after_failure.max(sched.remainder);
            admissions_after_failure += u64::from(!sched.admitted.is_zero());
            recovered |= sched.completed > 0 && result.failure.is_none();
        }
        // @sample-history
    }
    // @finish-trace

    let states = [a, b].map(|(_, body)| runtime.physics().body(body).unwrap());
    println!(
        "case hz={hz} restitution={restitution} sequence={sequence} history={history} warm={warm_start} elapsed_ns={} updates={call} attempts={attempts} committed={} discarded={discarded} begins={begins} digest={hash:016x} pose_digest={pose_hash:016x} sampled={alphas_sampled}",
        clock.as_nanos(),
        runtime.physics().completed_ticks()
    );
    println!(
        "failure first={first_error:?} failed={failed} same_tick={failure_repeats} rollback_equal={rollbacks_equal} history_collapsed={history_collapses} recovered={recovered} first_remainder={phase_at_first_failure:?} min_remainder={min_phase_after_failure} max_remainder={max_phase_after_failure} admissions={admissions_after_failure}"
    );
    if first_error.is_some() {
        println!(
            "first_failed_schedule {first_failure_schedule:?} admitted_ns={first_failure_admitted_ns} at_ns={first_failure_elapsed_ns}"
        );
        println!("first_failed_state {first_failure_state}");
        println!("last_failed_state {last_failure_state}");
    }
    for (i, state) in states.iter().enumerate() {
        let u = GRAVITY * (state.pose.position[1] - FLOOR_TOP);
        let kt = 0.5 * state.velocity.linear.iter().map(|v| v * v).sum::<f64>();
        let kr = 0.5 * state.inertia * state.velocity.angular.powi(2);
        println!(
            "body {} {:?} {:?} kt={kt} kr={kr} u={u}",
            i + 1,
            state.pose,
            state.velocity
        );
    }
    let _ = trace;
}
