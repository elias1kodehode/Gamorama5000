use std::time::Duration;

use gamorama5000_engine::physics::Force2d;

use super::*;

fn fixtures(drop_speed: f64) -> (PhysicsRuntime2d, BodyId) {
    let mut world = runtime().unwrap();
    let box_shape = Shape2d::Box {
        half_extents: [1.0, 0.5],
    };
    add_body(&mut world, [-4.0, 0.0], BodyMode2d::Static, box_shape, true).unwrap();
    let mover = add_body(
        &mut world,
        [-4.0, 0.0],
        dynamic(0.0),
        Shape2d::Circle { radius: 0.5 },
        false,
    )
    .unwrap();
    add_body(
        &mut world,
        [4.0, -1.0],
        BodyMode2d::Static,
        box_shape,
        false,
    )
    .unwrap();
    let ball = add_body(
        &mut world,
        [4.0, if drop_speed == 0.0 { 0.0 } else { 0.15 }],
        dynamic(0.0),
        Shape2d::Circle { radius: 0.5 },
        false,
    )
    .unwrap();
    world
        .inputs()
        .set_velocity(
            ball,
            Velocity2d {
                linear: [0.0, -drop_speed],
                angular: 0.0,
            },
        )
        .unwrap();
    (world, mover)
}

#[test]
fn catch_up_delivers_later_tick_events_once_even_when_admission_rejects() {
    let (mut world, _) = fixtures(12.0);
    let report = world
        .update(Duration::from_millis(50), false, |_| Ok(()))
        .unwrap();
    assert_eq!(report.event_batches, 3);
    assert!(report.failure.is_none());
    {
        let mut ticks = world.contact_batches();
        assert_eq!(
            ticks.next().unwrap().events[0].transition,
            ContactTransition::SensorEnter
        );
        assert!(ticks.any(|batch| {
            batch
                .events
                .iter()
                .any(|event| event.transition == ContactTransition::PhysicalBegin)
        }));
    }

    let mut delivery = ContactDelivery::default();
    let mut seen = Vec::new();
    let counts = delivery.consume(&world, &report, |kind, [x, y]| {
        seen.push(kind);
        assert!(y.abs() < 1.0);
        if kind == ContactTransition::PhysicalBegin {
            assert_eq!(x, 4.0);
            Err(AudioError::Capacity("effects"))
        } else {
            assert_eq!(x, -4.0);
            Ok(None)
        }
    });
    assert_eq!(
        seen,
        [
            ContactTransition::SensorEnter,
            ContactTransition::PhysicalBegin
        ]
    );
    assert_eq!(
        (
            counts.impacts,
            counts.sensor_enters,
            counts.rejected,
            counts.silent
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(
        delivery.consume(&world, &report, |_, _| panic!("duplicate")),
        ContactAudioCounts::default()
    );
    let zero = world.update(Duration::ZERO, false, |_| Ok(())).unwrap();
    assert!(world.contact_batches().next().is_some());
    assert_eq!(
        delivery.consume(&world, &zero, |_, _| panic!("retained batch replay")),
        ContactAudioCounts::default()
    );
}

#[test]
fn only_committed_ticks_publish_consequences_on_failure() {
    let (mut world, mover) = fixtures(12.0);
    let mut delivery = ContactDelivery::default();
    let fail_after_first = world
        .update(Duration::from_millis(50), false, |inputs| {
            if inputs.completed_ticks() == 1 {
                inputs.set_force(
                    mover,
                    Force2d {
                        linear: [1_000_000.0, 0.0],
                        torque: 0.0,
                    },
                )?;
            }
            Ok(())
        })
        .unwrap();
    assert!(fail_after_first.failure.is_some());
    assert_eq!(fail_after_first.event_batches, 1);
    let counts = delivery.consume(&world, &fail_after_first, |transition, _| {
        assert_eq!(transition, ContactTransition::SensorEnter);
        Ok(None)
    });
    assert_eq!((counts.sensor_enters, counts.impacts), (1, 0));
    let fail_first = world
        .update(Duration::from_millis(17), false, |_| Ok(()))
        .unwrap();
    assert!(fail_first.failure.is_some());
    assert_eq!(fail_first.event_batches, 0);
    assert_eq!(
        delivery.consume(&world, &fail_first, |_, _| panic!("failed tick published")),
        ContactAudioCounts::default()
    );
}

#[test]
fn resting_contact_requests_its_begin_only_and_bad_stage_leaves_active_world() {
    let (mut world, _) = fixtures(0.0);
    let mut delivery = ContactDelivery::default();
    let mut impacts = 0;
    for _ in 0..16 {
        let report = world
            .update(Duration::from_millis(17), false, |_| Ok(()))
            .unwrap();
        assert!(report.failure.is_none());
        impacts += delivery.consume(&world, &report, |_, _| Ok(None)).impacts;
    }
    assert_eq!(impacts, 1);
    let mut active = Stage::build(false, false).unwrap();
    active
        .runtime
        .update(Duration::from_millis(17), false, |_| Ok(()))
        .unwrap();
    assert!(Stage::build(true, true).is_err());
    assert_eq!(active.runtime.physics().completed_ticks(), 1);
    assert!(!active.variant);
}
