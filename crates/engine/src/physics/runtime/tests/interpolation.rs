use std::f64::consts::PI;

use crate::physics::query::{QueryFilter, SpatialQuery};

use super::super::history::PosePair;
use super::*;
use PoseSampling2d::{Interpolated, Latest};

fn moving(x: f64) -> BodyDesc2d {
    desc(
        [x, -2.0],
        BodyMode2d::Kinematic {
            velocity: Velocity2d {
                linear: [60.0, 0.0],
                angular: 0.0,
            },
        },
    )
}

fn sample(r: &PhysicsRuntime2d, e: Entity) -> PresentationPose2d {
    r.presentation_sampler(Interpolated).pose(e).unwrap()
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-10,
        "{actual} differs from {expected}"
    );
}

#[test]
fn pose_pair_endpoints_wrap_and_physical_half_turn_tie() {
    assert_eq!(size_of::<PosePair>(), 48);
    let previous = Pose2d {
        position: [-4.0, 3.0],
        angle: 179_f64.to_radians(),
    };
    let current = Pose2d {
        position: [4.0, -1.0],
        angle: -previous.angle,
    };
    let pair = PosePair { previous, current };
    assert_eq!(pair.sample(0.0), previous);
    assert_eq!(pair.sample(1.0), current);
    assert_eq!(pair.sample(0.25).position, [-2.0, 2.0]);
    near(pair.sample(0.5).angle, PI);
    near(
        PosePair {
            previous: current,
            current: previous,
        }
        .sample(0.5)
        .angle,
        -PI,
    );
    for angle in [-PI, PI] {
        let pair = PosePair {
            previous: Pose2d::default(),
            current: Pose2d {
                angle,
                ..Pose2d::default()
            },
        };
        near(pair.sample(0.5).angle, -PI / 2.0);
        near(
            PresentationScale2d::default()
                .pose(pair.sample(0.5))
                .angle(),
            PI / 2.0,
        );
    }
    assert_eq!(
        PosePair {
            previous,
            current: previous
        }
        .sample(0.6),
        previous
    );
    #[cfg(debug_assertions)]
    for invalid in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
        assert!(std::panic::catch_unwind(|| pair.sample(invalid)).is_err());
    }
}

#[test]
fn final_consecutive_ticks_zero_tick_progress_and_hold_between_admissions() {
    let mut r = runtime([0.0; 2]);
    let (e, b) = r.spawn_bound(moving(-2.0), None).unwrap();
    assert_eq!(r.pose_history_stats(), PoseHistoryStats::default());
    assert_eq!(sample(&r, e), r.presentation(e).unwrap());
    r.set_pose_history_enabled(true).unwrap();
    assert_eq!(sample(&r, e).position(), [-80.0, 80.0]);
    let report = r.update(ms(50), false, |_| Ok(())).unwrap();
    assert_eq!(
        (report.schedule.completed, report.schedule.discarded),
        (3, 0)
    );
    assert_eq!(r.presentation_sampler(Interpolated).alpha(), Some(0.0));
    assert_eq!(sample(&r, e).position(), [0.0, 80.0]);
    assert_eq!(
        r.presentation_sampler(Latest).pose(e).unwrap().position(),
        [40.0, 80.0]
    );
    let report = r.update(ms(10), false, |_| Ok(())).unwrap();
    assert_eq!(report.schedule.completed, 0);
    assert_eq!(r.presentation_sampler(Interpolated).alpha(), Some(0.6));
    for _ in 0..5 {
        assert_eq!(sample(&r, e).position(), [24.0, 80.0]);
    }
    assert_eq!(r.physics().body(b).unwrap().pose.position, [1.0, -2.0]);
    assert_eq!(r.pose_history_stats().captures, 3);
    let counts = r.pose_history_stats();
    r.set_pose_history_enabled(true).unwrap();
    assert_eq!(r.pose_history_stats(), counts);
    let report = r.update(ms(200), false, |_| Ok(())).unwrap();
    assert_eq!(
        (report.schedule.completed, report.schedule.discarded),
        (4, 8)
    );
    assert_eq!(r.pose_history_stats().remainder, 600_000_000);
    assert_eq!(sample(&r, e), r.presentation(e).unwrap());
    r.update(ms(10), false, |_| Ok(())).unwrap();
    near(sample(&r, e).position()[0], 208.0);
}

#[test]
fn row_synchronization_rebind_deferred_destruction_and_reused_identities() {
    let mut r = runtime([0.0; 2]);
    r.set_pose_history_enabled(true).unwrap();
    let [a, b, c, d] = [1.0, 2.0, 3.0, 4.0].map(|x| r.spawn_bound(moving(x), None).unwrap());
    r.update(ms(25), false, |_| Ok(())).unwrap();
    let c_before = sample(&r, c.0);
    let d_before = sample(&r, d.0);
    assert_eq!(r.unbind(b.0), Some(b.1));
    assert_eq!(r.presentation_sampler(Interpolated).pose(b.0), None);
    assert_eq!(sample(&r, d.0), d_before);
    r.bind(b.0, b.1).unwrap();
    assert_eq!(sample(&r, b.0), r.presentation(b.0).unwrap());
    assert_eq!(sample(&r, b.0).position()[0], 120.0);
    r.ecs_mut().despawn(a.0).unwrap();
    assert_eq!(r.presentation_sampler(Interpolated).pose(a.0), None);
    let mut commands = CommandBuffer::new();
    commands.despawn(d.0).unwrap();
    r.flush(&mut commands).unwrap();
    assert_eq!(sample(&r, c.0), c_before);
    assert!(r.physics().body(a.1).is_err() && r.physics().body(d.1).is_err());
    let replacement = r.spawn_bound(moving(8.0), None).unwrap();
    assert_eq!(sample(&r, replacement.0).position()[0], 320.0);
    assert_ne!(replacement.0, d.0);
    assert_eq!(replacement.1.local.slot(), d.1.local.slot());
    assert_ne!(replacement.1, d.1);
    let mut foreign = runtime([0.0; 2]);
    let (other, _) = foreign.spawn_bound(moving(0.0), None).unwrap();
    for e in [a.0, d.0, other] {
        assert_eq!(r.presentation_sampler(Interpolated).pose(e), None);
    }
    let stats = r.pose_history_stats();
    assert_eq!(
        (stats.live_rows, stats.live_payload_bytes, stats.removals),
        (3, 144, 3)
    );
    assert!(stats.row_capacity >= 4);
    assert_eq!(stats.row_capacity * 48, stats.reserved_payload_bytes);
    r.set_pose_history_enabled(false).unwrap();
    assert_eq!(r.pose_history_stats().reserved_payload_bytes, 0);
}

#[test]
fn optional_storage_failure_preserves_accepted_bind_and_can_be_retried() {
    let mut r = runtime([0.0; 2]);
    let (e, _) = r.spawn_bound(moving(2.0), None).unwrap();
    r.pose_history.fail_next_reservation = true;
    assert!(matches!(
        r.set_pose_history_enabled(true),
        Err(PoseHistoryError::Reservation(_))
    ));
    assert_eq!(r.pose_history_stats().status, PoseHistoryStatus::Disabled);
    r.set_pose_history_enabled(true).unwrap();
    let capacity = r.pose_history_stats().row_capacity;
    for _ in 1..capacity {
        r.spawn_bound(moving(3.0), None).unwrap();
    }
    r.pose_history.fail_next_reservation = true;
    let (next, body) = r.spawn_bound(moving(6.0), None).unwrap();
    assert_eq!(r.body_for(next), Some(body));
    let stats = r.pose_history_stats();
    assert_eq!(
        (stats.status, stats.storage_failures),
        (PoseHistoryStatus::StorageUnavailable, 2)
    );
    assert_eq!(
        (
            stats.live_rows,
            stats.row_capacity,
            stats.reserved_payload_bytes
        ),
        (0, 0, 0)
    );
    assert_eq!(r.presentation_sampler(Interpolated).alpha(), None);
    assert_eq!(sample(&r, e), r.presentation(e).unwrap());
    assert_eq!(sample(&r, next).position()[0], 240.0);
    assert_eq!(
        r.update(ms(25), false, |_| Ok(())).unwrap().published_poses,
        capacity + 1
    );
    r.set_pose_history_enabled(true).unwrap();
    assert_eq!(sample(&r, next).position()[0], 280.0);
    assert_eq!(r.pose_history_stats().live_rows, capacity + 1);
}

#[test]
fn teleport_pause_manual_resume_reset_and_initial_failure() {
    let mut r = runtime([0.0; 2]);
    let (e, b) = r.spawn_bound(moving(1.0), None).unwrap();
    r.set_pose_history_enabled(true).unwrap();
    r.update(ms(25), false, |_| Ok(())).unwrap();
    let before = sample(&r, e);
    assert!(
        r.teleport(
            b,
            Pose2d {
                angle: f64::NAN,
                ..Pose2d::default()
            }
        )
        .is_err()
    );
    assert_eq!(sample(&r, e), before);
    r.teleport(
        b,
        Pose2d {
            position: [12.0, 1.0],
            angle: 0.5,
        },
    )
    .unwrap();
    assert_ne!(r.presentation(e), Some(sample(&r, e)));
    assert_eq!(sample(&r, e).position(), [480.0, -40.0]);
    assert_eq!(sample(&r, e).angle(), -0.5);
    let report = r
        .update(ms(10), false, |_| Err(PhysicsError::BodyKindMismatch))
        .unwrap();
    assert!(matches!(report.failure, Some(TickFailure::Input(_))));
    assert_eq!(
        (report.schedule.completed, report.schedule.remainder),
        (0, 100_000_000)
    );
    assert_eq!(r.pose_history_stats().captures, 1);
    assert_eq!(sample(&r, e), r.presentation(e).unwrap());
    r.set_paused(true);
    assert_eq!(r.presentation_sampler(Interpolated).alpha(), Some(1.0));
    let before = r.pose_history_stats();
    r.set_paused(true);
    r.update(ms(100), false, |_| Ok(())).unwrap();
    assert_eq!(r.pose_history_stats(), before);
    assert_eq!(
        r.update(ms(100), true, |_| Ok(()))
            .unwrap()
            .schedule
            .completed,
        1
    );
    assert_eq!(sample(&r, e).position()[0], 520.0);
    r.set_paused(false);
    assert_eq!(sample(&r, e).position()[0], 520.0);
    r.update(ms(20), false, |_| Ok(())).unwrap();
    near(sample(&r, e).position()[0], 532.0);
    let remainder = r.pose_history_stats().remainder;
    r.reset_pose_history();
    assert_eq!(sample(&r, e).position()[0], 560.0);
    assert_eq!(r.pose_history_stats().remainder, remainder);
}

#[test]
fn authoritative_parity_including_contact_prefix_and_accepted_edits_on_solver_failure() {
    let setup = |enabled| {
        let mut r = runtime([0.0; 2]);
        r.set_pose_history_enabled(enabled).unwrap();
        r.set_contact_tracking(true);
        let circle = ColliderDesc2d::new(Shape2d::Circle { radius: 0.75 });
        let mut sensor = circle;
        sensor.sensor = true;
        let objects = [
            r.spawn_bound(desc([0.0, -2.0], BodyMode2d::Static), Some(sensor))
                .unwrap(),
            r.spawn_bound(moving(0.0), Some(circle)).unwrap(),
            r.spawn_bound(desc([100.0, 20.0], dynamic()), Some(circle))
                .unwrap(),
        ];
        (r, objects)
    };
    let [(mut a, ids_a), (mut b, ids_b)] = [setup(false), setup(true)];
    for (elapsed, failure_tick) in [(ms(50), Some(2)), (ms(17), None), (ms(200), None)] {
        let step = |r: &mut PhysicsRuntime2d, ids: [(Entity, BodyId); 3]| {
            let mover = ids[2].1;
            r.update(elapsed, false, |inputs| {
                let failing = failure_tick == Some(inputs.completed_ticks());
                inputs.set_velocity(
                    mover,
                    Velocity2d {
                        linear: [if failing { 78.0 } else { 60.0 }, -1.0],
                        angular: 0.7,
                    },
                )?;
                inputs.set_force(
                    mover,
                    Force2d {
                        linear: [if failing { 1_000_000.0 } else { 0.0 }, 0.0],
                        torque: 0.0,
                    },
                )
            })
            .unwrap()
        };
        let ra = step(&mut a, ids_a);
        let rb = step(&mut b, ids_b);
        assert_eq!(ra.schedule, rb.schedule);
        assert_eq!(ra.last_step, rb.last_step);
        assert_eq!(ra.published_poses, rb.published_poses);
        assert_eq!(ra.event_batches, rb.event_batches);
        assert_eq!(
            ra.failure.as_ref().map(ToString::to_string),
            rb.failure.as_ref().map(ToString::to_string)
        );
        println!(
            "schedule {:?} batches {} failure {:?}",
            rb.schedule, rb.event_batches, rb.failure
        );
        for ((ea, ba), (eb, bb)) in ids_a.into_iter().zip(ids_b) {
            assert_eq!(a.body_for(ea), Some(ba));
            assert_eq!(b.body_for(eb), Some(bb));
            assert_eq!(a.entity_for(ba), Some(ea));
            assert_eq!(b.entity_for(bb), Some(eb));
            assert_eq!(ba.local, bb.local);
            let mut sa = a.physics().body(ba).unwrap();
            let mut sb = b.physics().body(bb).unwrap();
            assert_eq!(
                sa.collider.take().map(|c| c.local),
                sb.collider.take().map(|c| c.local)
            );
            assert_eq!(sa, sb);
            println!("body {:?} {:?}", bb.local, sb);
            assert_eq!(a.presentation(ea), b.presentation(eb));
            assert_eq!(
                a.presentation_sampler(Latest).pose(ea),
                b.presentation_sampler(Latest).pose(eb)
            );
        }
        let contacts = |r: &PhysicsRuntime2d| {
            r.contact_batches()
                .map(|batch| {
                    (
                        batch.tick,
                        batch
                            .events
                            .iter()
                            .map(|e| {
                                (
                                    e.transition,
                                    e.bodies.map(|b| b.local),
                                    e.pair.a.local,
                                    e.pair.b.local,
                                )
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let observed = contacts(&b);
        assert_eq!(contacts(&a), observed);
        println!("contacts {observed:?}");
        let query = |r: &mut PhysicsRuntime2d| {
            let result = r
                .query(
                    SpatialQuery::Region {
                        min: [-10.0; 2],
                        max: [150.0; 2],
                    },
                    QueryFilter::default(),
                )
                .unwrap();
            (
                result.stats,
                result
                    .hits
                    .iter()
                    .map(|h| (h.body.local, h.collider.local, h.sensor, h.ray))
                    .collect::<Vec<_>>(),
            )
        };
        let query_result = query(&mut b);
        assert_eq!(query(&mut a), query_result);
        assert!(!query_result.1.is_empty());
        println!("query {query_result:?}");
        if failure_tick.is_some() {
            assert!(matches!(
                rb.failure,
                Some(TickFailure::Step(PhysicsError::SimulationNumerical(_)))
            ));
            assert_eq!((rb.schedule.completed, rb.event_batches), (2, 2));
            assert_eq!(observed[0].0, 1);
            assert!(!observed[0].1.is_empty());
            let accepted = b.physics().body(ids_b[2].1).unwrap();
            assert_eq!(accepted.velocity.linear, [78.0, -1.0]);
            assert_eq!(accepted.force.linear, [1_000_000.0, 0.0]);
            assert_eq!(accepted.pose.position[0], 102.0);
            assert_eq!(sample(&b, ids_b[2].0), b.presentation(ids_b[2].0).unwrap());
            assert_eq!(b.pose_history_stats().captures, 6);
        }
    }
}

#[test]
fn first_solver_failure_does_not_capture_a_rolled_back_pose() {
    let mut r = runtime([0.0; 2]);
    r.set_pose_history_enabled(true).unwrap();
    let (entity, body) = r.spawn_bound(desc([4.0, 5.0], dynamic()), None).unwrap();
    let before = sample(&r, entity);
    let report = r
        .update(ms(20), false, |tick| {
            tick.set_force(
                body,
                Force2d {
                    linear: [1_000_000.0, 0.0],
                    torque: 0.0,
                },
            )
        })
        .unwrap();
    assert!(matches!(
        report.failure,
        Some(TickFailure::Step(PhysicsError::SimulationNumerical(_)))
    ));
    assert_eq!(r.physics().completed_ticks(), 0);
    assert_eq!(r.pose_history_stats().captures, 0);
    assert_eq!(r.presentation_sampler(Interpolated).alpha(), Some(0.2));
    assert_eq!(sample(&r, entity), before);
}

#[test]
fn unwind_during_pose_history_push_preserves_existing_rows() {
    let mut r = runtime([0.0; 2]);
    r.set_pose_history_enabled(true).unwrap();
    let (e0, _) = r
        .spawn_bound(
            desc([1.0, 2.0], dynamic()),
            Some(ColliderDesc2d::new(Shape2d::Circle { radius: 0.25 })),
        )
        .unwrap();
    r.update(ms(16), false, |_| Ok(())).unwrap();
    let before_pose = sample(&r, e0);

    // Fill to current capacity so the next push triggers reserve_rows.
    let cap = r.pose_history_stats().row_capacity;
    while r.pose_history_stats().live_rows < cap {
        r.spawn_bound(desc([0.0, 0.0], BodyMode2d::Static), None)
            .unwrap();
    }
    let live_before = r.pose_history_stats().live_rows;

    // Trigger an unwind inside PoseHistory::push; rows must stay Some with all prior entries intact.
    r.pose_history.panic_next_reservation = true;
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        r.pose_history.push(Pose2d::default());
    }));
    assert!(unwound.is_err());
    assert!(r.pose_history.rows.is_some());
    assert_eq!(r.pose_history_stats().status, PoseHistoryStatus::Enabled);
    assert_eq!(r.pose_history_stats().live_rows, live_before);
    assert_eq!(sample(&r, e0), before_pose);
}

#[test]
fn unwind_in_runtime_update_callback_preserves_world_and_pose_history() {
    use crate::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};

    let custom = StepConfig2d {
        frequency_hz: 100,
        gravity: [0.0, -4.0],
        velocity_iterations: 6,
        position_iterations: 2,
        warm_start: true,
    };
    let mut r = PhysicsRuntime2d::new(custom, PresentationScale2d::default(), 4).unwrap();
    r.set_contact_tracking(true);
    r.set_detailed_contact_tracking(true);
    r.set_pose_history_enabled(true).unwrap();

    let (entity, _) = r
        .spawn_bound(
            desc([0.0, 1.0], dynamic()),
            Some(ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 })),
        )
        .unwrap();

    // First update advances 1 tick (10ms at 100 Hz) cleanly.
    let first = r.update(ms(10), false, |_| Ok(())).unwrap();
    assert_eq!(first.schedule.completed, 1);
    assert_eq!(r.physics().completed_ticks(), 1);

    // Second update panics inside the user callback after invoking a geometry query.
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = r.update(ms(10), false, |inputs| {
            let _ = inputs
                .query_geometry(
                    GeometryQuery2d::Point {
                        position: [0.0, 1.0],
                        mode: QueryMode2d::All,
                    },
                    GeometryFilter2d::default(),
                )
                .unwrap();
            panic!("user input callback panic");
        });
    }));
    assert!(unwound.is_err());
    assert_eq!(r.physics().completed_ticks(), 1);
    assert_eq!(r.physics().step_config(), custom);
    assert!(r.physics().detailed_contact_storage().is_some());
    assert_eq!(r.pose_history_stats().status, PoseHistoryStatus::Enabled);
    assert!(r.presentation_sampler(Interpolated).pose(entity).is_some());

    // Subsequent update continues cleanly.
    let next = r.update(ms(10), false, |_| Ok(())).unwrap();
    assert_eq!(next.schedule.completed, 1);
    assert_eq!(r.physics().completed_ticks(), 2);
}
