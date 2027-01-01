use std::f64::consts::FRAC_PI_2;
use std::time::Duration;

use crate::Camera2d;
use crate::physics::{BodyDesc2d, BodyMode2d, MassProperties2d, Shape2d};

use super::*;

mod interpolation;
#[cfg(feature = "profiling")]
mod interpolation_performance;

mod queries_and_contacts;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}
fn idle() -> Result<(), ()> {
    Ok(())
}

#[test]
fn integer_reference_matches_uniform_and_irregular_partitions() {
    for partitions in [vec![10; 100], [13, 19, 7, 51, 10].repeat(10)] {
        let mut scheduler = FixedStepScheduler::default();
        let (mut ns, mut ticks) = (0, 0);
        for millis in partitions {
            ns += millis * 1_000_000;
            let (r, _) = scheduler.execute(ms(millis), false, idle).unwrap();
            ticks += u64::from(r.completed);
            assert_eq!(r.discarded, 0);
            assert_eq!(ticks, (ns * 60) / 1_000_000_000);
            assert_eq!(u64::from(r.remainder), (ns * 60) % 1_000_000_000);
        }
        assert_eq!(ticks, 60);
    }
}

#[test]
fn scheduler_bounds_time_and_partitions_work_after_failure() {
    let mut scheduler = FixedStepScheduler::default();
    let mut attempts = 0;
    let (r, error) = scheduler
        .execute(ms(1234), false, || {
            attempts += 1;
            if attempts == 2 { Err("second") } else { Ok(()) }
        })
        .unwrap();
    assert_eq!(
        (r.admitted, r.planned, r.completed, r.failed, r.unexecuted),
        (ms(1234), 4, 1, 1, 2)
    );
    assert_eq!(
        (r.discarded, r.remainder, error),
        (70, 40_000_000, Some("second"))
    );
    let (zero, _) = scheduler.execute(Duration::ZERO, false, idle).unwrap();
    assert_eq!((zero.planned, zero.remainder), (0, r.remainder));
    assert!(matches!(
        scheduler.execute(Duration::MAX, false, idle),
        Err(ScheduleError::ElapsedOverflow)
    ));
    assert_eq!(
        scheduler.execute(Duration::ZERO, false, idle).unwrap().0,
        zero
    );
    assert!(matches!(
        FixedStepScheduler::new(0, 4),
        Err(ScheduleError::Frequency)
    ));
    assert!(matches!(
        FixedStepScheduler::new(241, 4),
        Err(ScheduleError::Frequency)
    ));
    assert!(matches!(
        FixedStepScheduler::new(60, 0),
        Err(ScheduleError::CatchUpLimit)
    ));
    assert!(matches!(
        FixedStepScheduler::new(60, 33),
        Err(ScheduleError::CatchUpLimit)
    ));
}

#[test]
fn pause_manual_and_reset_preserve_or_clear_fraction_deliberately() {
    let mut scheduler = FixedStepScheduler::default();
    assert!(matches!(
        scheduler.execute(ms(20), true, idle),
        Err(ScheduleError::ManualWhileRunning)
    ));
    assert_eq!(
        scheduler
            .execute(Duration::from_nanos(1), false, idle)
            .unwrap()
            .0
            .remainder,
        60
    );
    scheduler.set_paused(true);
    let (paused, _) = scheduler.execute(ms(1000), false, idle).unwrap();
    let (manual, _) = scheduler.execute(ms(1000), true, idle).unwrap();
    assert_eq!(paused.ignored_while_paused, ms(1000));
    assert_eq!(
        (manual.admitted, manual.completed, manual.remainder),
        (Duration::ZERO, 1, 60)
    );
    assert_eq!((paused.completed, paused.remainder), (0, 60));
    scheduler.set_paused(false);
    let (resumed, _) = scheduler
        .execute(Duration::from_nanos(16_666_666), false, idle)
        .unwrap();
    assert_eq!(
        (resumed.completed, resumed.discarded, resumed.remainder),
        (1, 0, 20)
    );
    scheduler.set_paused(true);
    scheduler.reset();
    assert!(!scheduler.is_paused());
    assert_eq!(
        scheduler.execute(Duration::ZERO, false, idle).unwrap().0,
        ScheduleReport::default()
    );
}

fn runtime(gravity: [f64; 2]) -> PhysicsRuntime2d {
    PhysicsRuntime2d::new(
        StepConfig2d {
            gravity,
            ..StepConfig2d::default()
        },
        PresentationScale2d::new(40.0).unwrap(),
        4,
    )
    .unwrap()
}

fn desc(position: [f64; 2], mode: BodyMode2d) -> BodyDesc2d {
    BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    }
}

fn dynamic() -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d::default(),
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}

#[test]
fn unique_bindings_reject_foreign_and_stale_handles_and_support_release() {
    let mut r = runtime([0.0; 2]);
    let mut foreign = runtime([0.0; 2]);
    let (other_entity, other_body) = foreign
        .spawn_bound(desc([0.0; 2], dynamic()), None)
        .unwrap();
    let (e, b) = r.spawn_bound(desc([0.0; 2], dynamic()), None).unwrap();
    let e2 = r.ecs_mut().spawn(()).unwrap();
    let b2 = r.create_body(desc([0.0; 2], dynamic())).unwrap();
    assert!(r.presentation(e2).is_none());
    assert_eq!(r.body_for(e), Some(b));
    assert_eq!(r.entity_for(b), Some(e));
    assert!(matches!(r.bind(e, b2), Err(RuntimeError::AlreadyBound)));
    assert!(matches!(r.bind(e2, b), Err(RuntimeError::AlreadyBound)));
    assert!(matches!(
        r.bind(e2, other_body),
        Err(RuntimeError::Physics(PhysicsError::ForeignWorld))
    ));
    assert!(matches!(
        r.bind(other_entity, b2),
        Err(RuntimeError::Entity(_))
    ));
    assert_eq!(r.unbind(e), Some(b));
    assert!(r.physics().body(b).is_ok() && r.presentation(e).is_none());
    r.bind(e2, b).unwrap();
    r.destroy_body(b).unwrap();
    assert!(r.ecs().is_alive(e2) && r.presentation(e2).is_none());
    assert!(matches!(
        r.bind(e2, b),
        Err(RuntimeError::Physics(PhysicsError::StaleIdentity))
    ));
    r.bind(e2, b2).unwrap();
    r.despawn(e2).unwrap();
    assert!(r.physics().body(b2).is_err());
    let (e3, b3) = r.spawn_bound(desc([0.0; 2], dynamic()), None).unwrap();
    assert_ne!(e3, e2);
    assert_ne!(b3, b2);
    assert!(matches!(r.bind(e2, b3), Err(RuntimeError::Entity(_))));
    let unbound = r.create_body(desc([2.0; 2], dynamic())).unwrap();
    r.destroy_body(unbound).unwrap();
    assert_eq!(r.binding_storage().live, 1);
}

#[test]
fn deferred_removals_reconcile_and_combined_failure_leaves_no_orphans() {
    let mut r = runtime([0.0; 2]);
    let body = desc([1.0; 2], dynamic());
    let (a, a_body) = r.spawn_bound(body, None).unwrap();
    let (b, b_body) = r.spawn_bound(body, None).unwrap();
    let mut commands = CommandBuffer::new();
    commands.despawn(a).unwrap();
    commands.remove::<PhysicsPresentation2d>(b).unwrap();
    r.flush(&mut commands).unwrap();
    assert!(r.physics().body(a_body).is_err());
    assert_eq!(r.body_for(b), Some(b_body));
    assert!(r.presentation(b).is_some());
    let before = r.binding_storage().live;
    let invalid = ColliderDesc2d::new(Shape2d::Circle { radius: f64::NAN });
    assert!(matches!(
        r.spawn_bound(body, Some(invalid)),
        Err(RuntimeError::Physics(_))
    ));
    assert_eq!(r.physics().body_count(), before);
    assert_eq!(r.binding_storage().live, before);
    r.ecs_mut().despawn(b).unwrap();
    assert_eq!(r.unbind(b), None);
    assert_eq!(
        r.update(Duration::ZERO, false, |_| Ok(()))
            .unwrap()
            .reconciled_bindings,
        1
    );
    assert!(r.physics().body(b_body).is_err());
    let (old_e, old_b) = r.spawn_bound(body, None).unwrap();
    let mut replacement = runtime([0.0; 2]);
    let (new_e, new_b) = replacement.spawn_bound(body, None).unwrap();
    r = replacement;
    assert_eq!(r.body_for(new_e), Some(new_b));
    assert!(r.body_for(old_e).is_none());
    assert!(matches!(
        r.physics().body(old_b),
        Err(PhysicsError::ForeignWorld)
    ));
    assert_eq!(r.physics().completed_ticks(), 0);
}

#[test]
fn body_destruction_after_a_direct_despawn_clears_both_indexes() {
    let mut r = runtime([0.0; 2]);
    let object = desc([1.0; 2], dynamic());
    let (old_entity, old_body) = r.spawn_bound(object, None).unwrap();
    r.ecs_mut().despawn(old_entity).unwrap();
    r.destroy_body(old_body).unwrap();
    let (new_entity, new_body) = r.spawn_bound(object, None).unwrap();
    r.update(ms(17), false, |_| Ok(())).unwrap();
    assert_eq!(r.binding_storage().live, 1);
    assert_eq!(r.body_for(new_entity), Some(new_body));
    assert_eq!(r.entity_for(old_body), None);
}

#[test]
fn destructor_panic_defers_owned_body_cleanup_to_reconciliation() {
    struct Panicking;
    impl Drop for Panicking {
        fn drop(&mut self) {
            panic!("controlled component destructor");
        }
    }
    let mut r = runtime([0.0; 2]);
    r.ecs_mut().register::<Panicking>().unwrap();
    let (entity, body) = r.spawn_bound(desc([0.0; 2], dynamic()), None).unwrap();
    r.ecs_mut().insert(entity, Panicking).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.despawn(entity)));
    assert!(result.is_err());
    assert!(!r.ecs().is_alive(entity));
    assert!(r.physics().body(body).is_ok());
    assert_eq!(r.reconcile().unwrap(), 1);
    assert!(r.physics().body(body).is_err());
}

#[test]
fn presentation_reflects_y_rotation_and_dimensions_without_camera_state() {
    let mut r = runtime([0.0; 2]);
    let (entity, body) = r.spawn_bound(desc([1.0, -2.0], dynamic()), None).unwrap();
    let first = r.presentation(entity).unwrap();
    assert_eq!(first.position(), [40.0, 80.0]);
    r.teleport(
        body,
        Pose2d {
            position: [-3.0, 4.0],
            angle: FRAC_PI_2,
        },
    )
    .unwrap();
    assert_eq!(r.presentation(entity), Some(first));
    r.update(Duration::ZERO, false, |_| Ok(())).unwrap();
    let pose = r.presentation(entity).unwrap();
    assert_eq!(pose.position(), [-120.0, -160.0]);
    assert_eq!(pose.angle(), -FRAC_PI_2);
    let p = pose.transform().transform_point([40.0, 0.0]).unwrap();
    assert!((p[0] + 120.0).abs() < 1e-12 && (p[1] + 200.0).abs() < 1e-12);
    assert_eq!(r.scale().length(0.25), 10.0);
    assert_eq!([0.75, 1.25].map(|v| r.scale().length(v)), [30.0, 50.0]);
    assert!(
        PresentationScale2d::new(0.0).is_none()
            && PresentationScale2d::new(f64::INFINITY).is_none()
    );
    let a = Camera2d::new([0.0; 2], 0.0, 1.0).unwrap();
    let b = Camera2d::new([20.0, 40.0], 0.0, 2.0).unwrap();
    assert_ne!(
        a.world_to_screen(p, (1280., 720.)),
        b.world_to_screen(p, (1280., 720.))
    );
    assert_eq!(r.presentation(entity), Some(pose));
    assert_eq!(r.physics().body(body).unwrap().pose.position, [-3.0, 4.0]);
}

#[test]
fn publishes_last_success_on_late_failure_then_recovers_without_replaying() {
    let mut r = runtime([0.0; 2]);
    let (e, body) = r.spawn_bound(desc([0.0; 2], dynamic()), None).unwrap();
    let report = r
        .update(ms(50), false, |commands| {
            if commands.completed_ticks() == 0 {
                commands.set_velocity(
                    body,
                    Velocity2d {
                        linear: [60.0, 0.0],
                        angular: 0.0,
                    },
                )
            } else {
                commands.set_force(
                    body,
                    Force2d {
                        linear: [1_000_000.0, 0.0],
                        torque: 0.0,
                    },
                )
            }
        })
        .unwrap();
    assert!(matches!(
        report.failure,
        Some(TickFailure::Step(PhysicsError::SimulationNumerical(_)))
    ));
    assert_eq!(
        (
            report.schedule.completed,
            report.schedule.failed,
            report.schedule.unexecuted
        ),
        (1, 1, 1)
    );
    assert_eq!(report.last_step.unwrap().tick, 1);
    assert_eq!(r.presentation(e).unwrap().position(), [40.0, 0.0]);
    let physics = r.physics().body(body).unwrap();
    assert_eq!(physics.pose.position, [1.0, 0.0]);
    assert_eq!(physics.velocity.linear, [60.0, 0.0]);
    r.inputs().set_force(body, Force2d::default()).unwrap();
    let report = r.update(ms(17), false, |_| Ok(())).unwrap();
    assert_eq!(report.schedule.completed, 1);
    assert_eq!(r.physics().completed_ticks(), 2);
    assert_eq!(r.presentation(e).unwrap().position(), [80.0, 0.0]);
}

#[test]
fn rejection_policy_pauses_automatic_retries_and_preserves_committed_progress() {
    let mut r = runtime([0.0; 2]);
    let body = r.create_body(desc([0.0; 2], dynamic())).unwrap();
    r.set_rejection_policy(PhysicsRejectionPolicy2d::PauseOnRejection);
    let report = r
        .update(ms(50), false, |inputs| {
            if inputs.completed_ticks() == 0 {
                return Ok(());
            }
            inputs.set_force(
                body,
                Force2d {
                    linear: [1_000_000.0, 0.0],
                    torque: 0.0,
                },
            )
        })
        .unwrap();
    assert!(matches!(report.failure, Some(TickFailure::Step(_))));
    let progress = report.physics_progress;
    assert_eq!(
        (progress.attempted, progress.committed, progress.rejected),
        (2, 1, 1)
    );
    assert_eq!(progress.consecutive_rejections, 1);
    assert_eq!(progress.committed_ticks, 1);
    assert_eq!(progress.simulated_seconds, 1.0 / 60.0);
    assert!(progress.paused_on_rejection && r.is_paused());
    let blocked = r
        .update(ms(100), false, |_| panic!("paused tick callback"))
        .unwrap();
    assert_eq!(blocked.physics_progress.attempted, 0);
    assert_eq!(blocked.physics_progress.consecutive_rejections, 1);
    let manual = r
        .update(Duration::ZERO, true, |inputs| {
            inputs.set_force(body, Force2d::default())
        })
        .unwrap();
    assert_eq!(manual.physics_progress.committed_ticks, 2);
    assert_eq!(manual.physics_progress.consecutive_rejections, 0);
    assert!(r.is_paused());
    r.set_paused(false);
    let input = r
        .update(ms(17), false, |_| {
            Err(PhysicsError::InvalidNumber("test input"))
        })
        .unwrap();
    assert!(matches!(input.failure, Some(TickFailure::Input(_))));
    assert_eq!(input.physics_progress.attempted, 0);
    assert!(!r.is_paused());
}

#[test]
fn immediate_and_tick_boundary_impulses_use_the_same_body_state() {
    let mut runtime = runtime([0.0; 2]);
    let (entity, id) = runtime
        .spawn_bound(desc([0.0; 2], dynamic()), None)
        .unwrap();
    let before = runtime.presentation(entity).unwrap();
    runtime.set_restitution_combine(RestitutionCombine2d::Average);
    assert_eq!(
        runtime.physics().restitution_combine(),
        RestitutionCombine2d::Average
    );
    runtime.inputs().apply_impulse(id, [1.0, 0.0]).unwrap();
    assert_eq!(runtime.presentation(entity), Some(before));
    let report = runtime
        .update(ms(50), false, |inputs| {
            if inputs.completed_ticks() == 0 {
                inputs.apply_impulse_at_point(id, [2.0, 0.0], [0.0, -0.5])?;
                inputs.apply_angular_impulse(id, 1.0)?;
            }
            Ok(())
        })
        .unwrap();
    assert!(report.failure.is_none());
    assert_eq!(report.schedule.completed, 3);
    let body = runtime.physics().body(id).unwrap();
    assert_eq!(body.velocity.linear, [3.0, 0.0]);
    assert_eq!(body.velocity.angular, 2.0);
    assert!((body.pose.position[0] - 0.15).abs() < 1e-12);
    assert!((body.pose.angle - 0.1).abs() < 1e-12);
}

#[test]
fn integrated_fixture_replays_and_publishes_static_dynamic_and_kinematic_poses() {
    fn replay() -> Vec<(PresentationPose2d, Velocity2d)> {
        let mut r = runtime([0.0, -9.81]);
        let circle = |radius| ColliderDesc2d::new(Shape2d::Circle { radius });
        let rectangle = |half_extents| ColliderDesc2d::new(Shape2d::Box { half_extents });
        let removed = r.spawn_bound(desc([-100.0; 2], dynamic()), None).unwrap().0;
        let floor = r
            .spawn_bound(
                desc([0.0, -0.5], BodyMode2d::Static),
                Some(rectangle([12.0, 0.5])),
            )
            .unwrap();
        let mut ball = circle(0.4);
        ball.material.restitution = 0.8;
        let ball = r
            .spawn_bound(desc([-1.0, 4.0], dynamic()), Some(ball))
            .unwrap();
        let box_body = r
            .spawn_bound(desc([2.0, 0.499], dynamic()), Some(rectangle([0.5; 2])))
            .unwrap();
        let platform = r
            .spawn_bound(
                desc(
                    [4.0, 2.0],
                    BodyMode2d::Kinematic {
                        velocity: Velocity2d {
                            linear: [0.5, 0.0],
                            angular: 0.25,
                        },
                    },
                ),
                Some(rectangle([0.75, 0.2])),
            )
            .unwrap();
        r.despawn(removed).unwrap();
        let bodies = [floor, ball, box_body, platform];
        let mut observed = Vec::new();
        let mut bounced = false;
        let mut tick_commands = 0;
        let mut one_shot = 0;
        for elapsed in [11, 23, 17, 42, 7].into_iter().cycle().take(200) {
            let report = r
                .update(ms(elapsed), false, |inputs| {
                    tick_commands += 1;
                    if inputs.completed_ticks() == 0 {
                        one_shot += 1;
                        inputs.set_velocity(
                            ball.1,
                            Velocity2d {
                                linear: [0.0, 0.0],
                                angular: 2.0,
                            },
                        )?;
                    }
                    Ok(())
                })
                .unwrap();
            assert!(report.failure.is_none());
            for (e, b) in bodies {
                let state = r.physics().body(b).unwrap();
                let pose = r.presentation(e).unwrap();
                assert_eq!(
                    pose.position(),
                    [
                        40.0 * state.pose.position[0],
                        -40.0 * state.pose.position[1]
                    ]
                );
                assert_eq!(pose.angle(), -state.pose.angle);
                observed.push((pose, state.velocity));
            }
            bounced |= r.physics().body(ball.1).unwrap().velocity.linear[1] > 0.5;
        }
        assert!(bounced);
        assert_eq!(one_shot, 1);
        assert_eq!(tick_commands, r.physics().completed_ticks());
        assert_eq!(r.physics().completed_ticks(), 240);
        assert_eq!(r.presentation(floor.0).unwrap().position(), [0.0, 20.0]);
        assert!((r.physics().body(box_body.1).unwrap().pose.position[1] - 0.5).abs() < 0.003);
        assert!((r.physics().body(platform.1).unwrap().pose.position[0] - 6.0).abs() < 1e-10);
        assert!((r.physics().body(platform.1).unwrap().pose.angle - 1.0).abs() < 1e-10);
        observed
    }
    assert_eq!(replay(), replay());
}

#[test]
fn runtime_forwards_body_and_collider_user_data_getters_and_setters() {
    let mut r = runtime([0.0, -9.81]);
    let (_entity, body) = r
        .spawn_bound(
            BodyDesc2d::new(Pose2d::default(), BodyMode2d::Static).with_user_data(11),
            Some(ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 }).with_user_data(22)),
        )
        .unwrap();
    let collider = r.physics().body(body).unwrap().collider.unwrap();
    assert_eq!(r.body_user_data(body).unwrap(), 11);
    assert_eq!(r.collider_user_data(collider).unwrap(), 22);

    r.set_body_user_data(body, 101).unwrap();
    r.set_collider_user_data(collider, 202).unwrap();
    assert_eq!(r.body_user_data(body).unwrap(), 101);
    assert_eq!(r.collider_user_data(collider).unwrap(), 202);
    assert_eq!(r.physics().body_user_data(body).unwrap(), 101);
    assert_eq!(r.physics().collider_user_data(collider).unwrap(), 202);

    r.destroy_body(body).unwrap();
    assert!(matches!(
        r.body_user_data(body),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        r.collider_user_data(collider),
        Err(PhysicsError::StaleIdentity)
    ));
}
