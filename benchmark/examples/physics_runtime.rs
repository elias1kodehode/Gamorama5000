//! Headless comparison of identical physical ticks with and without ECS publication.

use std::error::Error;
use std::hint::black_box;
use std::time::{Duration, Instant};

use gamorama5000_engine::physics::runtime::{
    FixedStepScheduler, PhysicsRuntime2d, PresentationScale2d,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsWorld2d, Pose2d, Shape2d,
    StepConfig2d, Velocity2d,
};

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

fn fixture(count: usize) -> Vec<(BodyDesc2d, ColliderDesc2d)> {
    let rect = |half_extents| Shape2d::Box { half_extents };
    let member = |position, mode, shape| {
        (
            BodyDesc2d {
                pose: Pose2d {
                    position,
                    angle: 0.0,
                },
                mode,
            },
            ColliderDesc2d::new(shape),
        )
    };
    if count == 8 {
        let mut objects = vec![member([0.0, -0.5], BodyMode2d::Static, rect([12.0, 0.5]))];
        for i in 0..5 {
            objects.push(member(
                [3.0, 0.499 + 0.999 * f64::from(i)],
                dynamic([0.0; 2]),
                rect([0.5; 2]),
            ));
        }
        let mut ball = member(
            [-2.0, 2.5],
            dynamic([0.6, 0.0]),
            Shape2d::Circle { radius: 0.6 },
        );
        ball.1.material.restitution = 0.72;
        objects.push(ball);
        objects.push(member(
            [-3.0, 1.0],
            BodyMode2d::Kinematic {
                velocity: Velocity2d {
                    linear: [0.7, 0.0],
                    angular: 0.0,
                },
            },
            rect([0.7, 0.2]),
        ));
        return objects;
    }
    (0..count)
        .map(|i| {
            member(
                [(i % 100) as f64 * 2.5, (i / 100) as f64 * 2.5],
                dynamic([(i % 5) as f64 * 0.21, 0.0]),
                Shape2d::Circle { radius: 0.44 },
            )
        })
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(count), None) = (args.next(), args.next()) else {
        return Err("usage: physics_runtime 8|1000|10000".into());
    };
    let count: usize = count.parse()?;
    if ![8, 1000, 10000].contains(&count) {
        return Err("supported populations are 8, 1000 and 10000".into());
    }
    let config = StepConfig2d::default();
    let mut integrated = PhysicsRuntime2d::new(config, PresentationScale2d::default(), 4)?;
    let mut direct = PhysicsWorld2d::with_step_config(config)?;
    let mut pairs = Vec::with_capacity(count);
    for (desc, collider) in fixture(count) {
        let entity = integrated.ecs_mut().spawn(())?;
        let body = integrated.create_body(desc)?;
        integrated.attach_collider(body, collider)?;
        let reference = direct.create_body(desc)?;
        direct.attach_collider(reference, collider)?;
        pairs.push((entity, body));
    }
    let capacity_before = integrated.binding_storage();
    let start = Instant::now();
    for &(e, b) in &pairs {
        integrated.bind(e, b)?;
    }
    let bind = start.elapsed();
    let storage = integrated.binding_storage();
    let mut checksum = 0;
    let start = Instant::now();
    for _ in 0..20 {
        for &(e, b) in black_box(&pairs) {
            checksum += usize::from(integrated.body_for(e) == Some(b));
            checksum += usize::from(integrated.entity_for(b) == Some(e));
        }
    }
    let lookup = start.elapsed();
    assert_eq!(black_box(checksum), 40 * count);
    let mut scheduler = FixedStepScheduler::default();
    let elapsed = Duration::from_nanos(16_666_667);
    let start = Instant::now();
    let mut executed = 0;
    for _ in 0..100_000 {
        let (report, error) = scheduler.execute(black_box(elapsed), false, || Ok::<(), ()>(()))?;
        assert!(error.is_none());
        executed += u64::from(black_box(report).completed);
    }
    let scheduling = start.elapsed();
    assert_eq!(executed, 100_000);
    println!(
        "setup,{count},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        bind.as_nanos(),
        lookup.as_nanos(),
        40 * count,
        scheduling.as_nanos(),
        100_000,
        storage.live,
        storage.live_payload_bytes,
        storage.reserved_payload_bytes,
        storage.row_capacity,
        storage.entity_index_capacity,
        storage.body_index_capacity,
        usize::from(storage.reserved_payload_bytes > capacity_before.reserved_payload_bytes),
        capacity_before.reserved_payload_bytes
    );
    println!(
        "columns,tick,phase,direct_ns,total_ns,physics_ns,reconcile_ns,dispatch_ns,publish_ns,poses,physical,sensor,rows,capacity_grew"
    );
    for tick in 1..=17 {
        let step = |world: &mut PhysicsWorld2d| {
            let start = Instant::now();
            let report = world.step();
            let elapsed = start.elapsed();
            (report, elapsed)
        };
        let integrated_step =
            |runtime: &mut PhysicsRuntime2d| runtime.update_profiled(elapsed, false, |_| Ok(()));
        let ((expected, direct_time), (observed, times)) = if tick % 2 == 0 {
            let actual = integrated_step(&mut integrated)?;
            (step(&mut direct), actual)
        } else {
            (step(&mut direct), integrated_step(&mut integrated)?)
        };
        let expected = expected?;
        assert_eq!(observed.schedule.completed, 1);
        assert!(observed.failure.is_none());
        let step = observed.last_step.unwrap();
        assert_eq!(
            (
                step.tick,
                step.detected.physical_manifolds,
                step.prepared_points
            ),
            (
                expected.tick,
                expected.detected.physical_manifolds,
                expected.prepared_points
            )
        );
        for (((entity, body), (_, reference)), (actual, state)) in pairs
            .iter()
            .copied()
            .zip(direct.bodies())
            .zip(integrated.physics().bodies())
        {
            assert_eq!(actual, body);
            assert_eq!(
                (state.pose, state.velocity),
                (reference.pose, reference.velocity)
            );
            assert_eq!(
                integrated.presentation(entity).unwrap().position(),
                [state.pose.position[0], -state.pose.position[1]]
            );
        }
        let phase = match tick {
            1 => "cold",
            2..=7 => "warmup",
            _ => "measured",
        };
        println!(
            "sample,{tick},{phase},{},{},{},{},{},{},{},{},{},{},{}",
            direct_time.as_nanos(),
            times.total.as_nanos(),
            times.physics.as_nanos(),
            times.reconcile.as_nanos(),
            (times.schedule_and_ticks - times.physics - times.inputs).as_nanos(),
            times.publication.as_nanos(),
            observed.published_poses,
            step.detected.physical_manifolds,
            step.detected.sensor_manifolds,
            step.prepared_points,
            usize::from(integrated.binding_storage() != storage)
        );
    }
    println!("complete");
    Ok(())
}
