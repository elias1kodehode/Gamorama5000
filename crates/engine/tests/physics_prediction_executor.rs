use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use gamorama5000_engine::physics::prediction::{
    PredictionExecutor2d, PredictionFailure2d, PredictionRequest2d, PredictionStage2d,
    PredictionSubmitError2d,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, Force2d, MassProperties2d, PhysicsBranch2d,
    PhysicsError, PhysicsWorld2d, PhysicsWorldSnapshot2d, Pose2d, Shape2d, StepConfig2d,
    Velocity2d,
};

fn request(horizon: u16, input_revision: u64) -> PredictionRequest2d {
    PredictionRequest2d {
        horizon,
        scene_revision: 37,
        input_revision,
    }
}

fn world() -> (PhysicsWorld2d, BodyId) {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
    .unwrap();
    let body = world
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: BodyMode2d::Dynamic {
                velocity: Velocity2d::default(),
                mass: MassProperties2d {
                    mass: 1.0,
                    bare_inertia: 1.0,
                },
            },
        })
        .unwrap();
    world
        .attach_collider(body, ColliderDesc2d::new(Shape2d::Circle { radius: 0.1 }))
        .unwrap();
    world.set_body_ccd(body, true).unwrap();
    world.set_detailed_contact_tracking(true);
    (world, body)
}

fn send_sync<T: Send + Sync>() {}

#[test]
fn branches_and_images_have_compiler_checked_thread_ownership() {
    send_sync::<PhysicsWorld2d>();
    send_sync::<PhysicsBranch2d>();
    send_sync::<PhysicsWorldSnapshot2d>();
    send_sync::<gamorama5000_engine::physics::runtime::PhysicsRuntime2d>();
}

#[test]
fn concurrent_replay_is_identical_and_different_inputs_remain_isolated() {
    let (mut live, body) = world();
    let mut pool = PredictionExecutor2d::new(4, 8).unwrap();
    let image = Arc::new(live.capture_snapshot().unwrap());
    let mut tickets = Vec::new();
    for id in 0..8 {
        tickets.push(
            pool.submit_snapshot(Arc::clone(&image), request(90, id), move |branch| {
                // Deliberately reverse the apparent cost and completion order.
                thread::sleep(Duration::from_millis(8 - id));
                let local = branch.handles.body(body)?;
                assert!(matches!(
                    branch.world.body(body),
                    Err(PhysicsError::ForeignWorld)
                ));
                branch
                    .world
                    .apply_impulse(local, [if id < 7 { 1.0 } else { -2.0 }, 0.25])?;
                if id == 7 {
                    let snapshot = branch.world.capture_snapshot()?;
                    let mut independent = snapshot.fork()?;
                    independent
                        .world
                        .destroy_body(independent.handles.body(local)?)?;
                    assert!(matches!(
                        independent.world.body(independent.handles.body(local)?),
                        Err(PhysicsError::StaleIdentity)
                    ));
                    branch.world.body(local)?;
                }
                Ok(Some(local))
            })
            .unwrap(),
        );
    }
    live.step().unwrap();
    assert_eq!(live.body(body).unwrap().pose, Pose2d::default());
    drop(live);
    let mut first = None;
    let mut handle = None;
    for (i, ticket) in tickets.into_iter().enumerate() {
        let completed = ticket.wait().unwrap();
        assert_eq!(completed.job.request, request(90, i as u64));
        assert_eq!(completed.job.source_tick, 0);
        let predicted = completed.outcome.unwrap();
        assert_eq!(predicted.branch.world.completed_ticks(), 90);
        assert_eq!(predicted.trajectory.len(), 91);
        let local = predicted.branch.handles.body(body).unwrap();
        if let Some(previous) = handle {
            assert!(matches!(
                predicted.branch.world.body(previous),
                Err(PhysicsError::ForeignWorld)
            ));
        }
        handle = Some(local);
        if i == 0 {
            first = Some(predicted.trajectory);
        } else if i == 7 {
            assert_ne!(first.as_ref().unwrap(), &predicted.trajectory);
        } else {
            assert_eq!(first.as_ref().unwrap(), &predicted.trajectory);
        }
    }
}

#[test]
fn cancellation_frees_queue_admission_and_discards_running_state() {
    let (live, body) = world();
    let image = Arc::new(live.capture_snapshot().unwrap());
    let (started, running) = mpsc::sync_channel(1);
    let (release, paused) = mpsc::sync_channel(1);
    let mut pool = PredictionExecutor2d::new(1, 1).unwrap();
    let active = pool
        .submit_snapshot(Arc::clone(&image), request(20, 0), move |branch| {
            branch
                .world
                .apply_impulse(branch.handles.body(body)?, [4.0, 0.0])?;
            started.send(()).unwrap();
            paused.recv().unwrap();
            Ok(None)
        })
        .unwrap();
    running.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(active.try_take().unwrap().is_none());
    let queued = pool
        .submit_snapshot(Arc::clone(&image), request(1, 1), |_| Ok(None))
        .unwrap();
    assert!(matches!(
        pool.submit_snapshot(Arc::clone(&image), request(1, 2), |_| Ok(None)),
        Err(PredictionSubmitError2d::QueueFull)
    ));
    queued.cancel();
    assert!(matches!(
        queued.wait().unwrap().outcome,
        Err(PredictionFailure2d::Cancelled)
    ));
    let next = pool
        .submit_snapshot(image, request(2, 3), |_| Ok(None))
        .unwrap();
    active.cancel();
    release.send(()).unwrap();
    assert!(matches!(
        active.wait().unwrap().outcome,
        Err(PredictionFailure2d::Cancelled)
    ));
    assert_eq!(
        next.wait()
            .unwrap()
            .outcome
            .unwrap()
            .branch
            .world
            .completed_ticks(),
        2
    );
    assert_eq!(live.completed_ticks(), 0);
    assert_eq!(live.body(body).unwrap().pose, Pose2d::default());
}

#[test]
fn panic_and_physics_rejection_stay_on_the_right_ticket() {
    let (live, body) = world();
    let image = Arc::new(live.capture_snapshot().unwrap());
    let mut pool = PredictionExecutor2d::new(1, 4).unwrap();
    let panic = pool
        .submit_snapshot(Arc::clone(&image), request(1, 1), |_| panic!("test panic"))
        .unwrap();
    let failed = pool
        .submit_snapshot(Arc::clone(&image), request(1, 2), move |branch| {
            branch.world.set_force(
                branch.handles.body(body)?,
                Force2d {
                    linear: [1_000_000.0, 0.0],
                    torque: 0.0,
                },
            )?;
            Ok(None)
        })
        .unwrap();
    let foreign = pool
        .submit_snapshot(image, request(1, 3), move |_| Ok(Some(body)))
        .unwrap();
    let prepared = live.fork().unwrap();
    let prepared_id = prepared.handles.body(body).unwrap();
    let success = pool
        .submit_branch(prepared, request(1, 4), Some(prepared_id))
        .unwrap();
    assert!(matches!(
        panic.wait().unwrap().outcome,
        Err(PredictionFailure2d::WorkerPanicked)
    ));
    assert!(matches!(
        failed.wait().unwrap().outcome,
        Err(PredictionFailure2d::Physics {
            stage: PredictionStage2d::Step,
            completed: 0,
            error: PhysicsError::SimulationNumerical(_),
        })
    ));
    assert!(matches!(
        foreign.wait().unwrap().outcome,
        Err(PredictionFailure2d::Physics {
            stage: PredictionStage2d::Tracking,
            completed: 0,
            error: PhysicsError::ForeignWorld,
        })
    ));
    assert_eq!(success.wait().unwrap().outcome.unwrap().trajectory.len(), 2);
    assert_eq!(live.completed_ticks(), 0);
}

#[test]
fn shutdown_reports_queued_and_active_jobs_without_committing_partial_results() {
    let (live, _) = world();
    let image = Arc::new(live.capture_snapshot().unwrap());
    let mut pool = PredictionExecutor2d::new(1, 1).unwrap();
    let (started, running) = mpsc::sync_channel(1);
    let (release, paused) = mpsc::sync_channel(1);
    let active = pool
        .submit_snapshot(Arc::clone(&image), request(100, 1), move |_| {
            started.send(()).unwrap();
            paused.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(None)
        })
        .unwrap();
    running.recv_timeout(Duration::from_secs(3)).unwrap();
    let queued = pool
        .submit_snapshot(image, request(1, 2), |_| Ok(None))
        .unwrap();
    let closed = thread::spawn(move || drop(pool));
    assert!(matches!(
        queued.wait().unwrap().outcome,
        Err(PredictionFailure2d::ExecutorClosed)
    ));
    release.send(()).unwrap();
    closed.join().unwrap();
    assert!(matches!(
        active.wait().unwrap().outcome,
        Err(PredictionFailure2d::ExecutorClosed)
    ));
}
