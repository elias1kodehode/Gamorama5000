use std::time::Duration;

use super::*;
use crate::ecs::CommandBuffer;
use crate::physics::runtime::{PhysicsRuntime2d, PresentationScale2d, TickFailure};
use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, ColliderId, Force2d, MassProperties2d, Pose2d, Shape2d,
    StepConfig2d, Velocity2d,
};

fn config() -> StepConfig2d {
    StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    }
}
fn dynamic(velocity: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: velocity,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}
fn body(position: [f64; 2], mode: BodyMode2d) -> BodyDesc2d {
    BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    }
}
fn box_collider(sensor: bool) -> ColliderDesc2d {
    let mut collider = ColliderDesc2d::new(Shape2d::Box {
        half_extents: [0.5; 2],
    });
    collider.sensor = sensor;
    collider
}
fn batches(world: &PhysicsWorld2d) -> Vec<(u64, Vec<ContactEvent>)> {
    world
        .contact_batches()
        .map(|batch| (batch.tick, batch.events.to_vec()))
        .collect()
}

#[test]
fn class_and_policy_transitions_ignore_contact_points_and_preserve_historical_endpoints() {
    let mut world = PhysicsWorld2d::with_step_config(config()).unwrap();
    let a = world
        .create_body(body([0.0; 2], BodyMode2d::Static))
        .unwrap();
    let b = world
        .create_body(body([0.0, 1.0], dynamic([0.0; 2])))
        .unwrap();
    let ca = world.attach_collider(a, box_collider(false)).unwrap();
    let cb = world.attach_collider(b, box_collider(false)).unwrap();
    world.set_contact_tracking(true);
    let report = world.step().unwrap();
    assert_eq!(report.prepared_points, 2);
    assert_eq!(
        batches(&world),
        vec![(
            1,
            vec![ContactEvent {
                pair: ColliderPair { a: ca, b: cb },
                bodies: [a, b],
                transition: ContactTransition::PhysicalBegin
            }]
        )]
    );
    world.step().unwrap();
    assert_eq!(batches(&world), vec![(2, vec![])]);
    world
        .edit_collider(cb, ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 }))
        .unwrap();
    assert_eq!(world.step().unwrap().prepared_points, 1);
    assert_eq!(batches(&world), vec![(3, vec![])]);
    world.edit_collider(cb, box_collider(false)).unwrap();
    world.edit_collider(ca, box_collider(true)).unwrap();
    world.step().unwrap();
    let transitions = |world: &PhysicsWorld2d| {
        batches(world)[0]
            .1
            .iter()
            .map(|event| event.transition)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        transitions(&world),
        [
            ContactTransition::PhysicalEnd,
            ContactTransition::SensorEnter
        ]
    );
    let mut filtered = box_collider(true);
    filtered.filter.mask = 0;
    world.edit_collider(ca, filtered).unwrap();
    world.step().unwrap();
    assert_eq!(transitions(&world), [ContactTransition::SensorExit]);
    world.edit_collider(ca, box_collider(true)).unwrap();
    world.step().unwrap();
    assert_eq!(transitions(&world), [ContactTransition::SensorEnter]);
    world
        .teleport(
            b,
            Pose2d {
                position: [2.0, 1.0],
                angle: 0.0,
            },
        )
        .unwrap();
    world.step().unwrap();
    assert_eq!(transitions(&world), [ContactTransition::SensorExit]);
    let mut wide = box_collider(true);
    wide.shape = Shape2d::Box {
        half_extents: [2.0, 1.0],
    };
    world.edit_collider(ca, wide).unwrap();
    world.step().unwrap();
    assert_eq!(transitions(&world), [ContactTransition::SensorEnter]);
    world.destroy_collider(cb).unwrap();
    let replacement = world.attach_collider(b, box_collider(false)).unwrap();
    assert_ne!(replacement, cb);
    world.step().unwrap();
    let change = batches(&world);
    assert_eq!(
        change[0].1.iter().map(|e| e.transition).collect::<Vec<_>>(),
        [
            ContactTransition::SensorExit,
            ContactTransition::SensorEnter
        ]
    );
    assert_eq!(change[0].1[0].pair.b, cb);
    assert!(world.collider(cb).is_err());
    assert_eq!(change[0].1[1].pair.b, replacement);
    world.destroy_body(b).unwrap();
    world.step().unwrap();
    assert_eq!(batches(&world)[0].1[0].bodies[1], b);
    assert!(world.body(b).is_err());
    assert_eq!(transitions(&world), [ContactTransition::SensorExit]);
}

fn sensor_runtime() -> (PhysicsRuntime2d, crate::ecs::Entity, BodyId) {
    let mut r = PhysicsRuntime2d::new(config(), PresentationScale2d::default(), 4).unwrap();
    r.spawn_bound(body([0.0; 2], BodyMode2d::Static), Some(box_collider(true)))
        .unwrap();
    let (entity, body) = r
        .spawn_bound(
            body([0.0; 2], dynamic([180.0, 0.0])),
            Some(box_collider(false)),
        )
        .unwrap();
    r.set_contact_tracking(true);
    (r, entity, body)
}

#[test]
fn catch_up_retains_begin_end_empty_batches_and_defers_lifecycle_exits() {
    let (mut r, entity, body) = sensor_runtime();
    let update = r
        .update(Duration::from_millis(50), false, |_| Ok(()))
        .unwrap();
    assert_eq!(update.event_batches, 3);
    let observed = batches(r.physics());
    assert_eq!(observed.iter().map(|b| b.0).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(observed[0].1[0].transition, ContactTransition::SensorEnter);
    assert_eq!(observed[1].1[0].transition, ContactTransition::SensorExit);
    assert!(observed[2].1.is_empty());
    assert_eq!(
        r.update(Duration::ZERO, false, |_| Ok(()))
            .unwrap()
            .event_batches,
        0
    );
    assert_eq!(batches(r.physics()), observed);
    r.set_paused(true);
    r.teleport(body, Pose2d::default()).unwrap();
    assert_eq!(
        r.update(Duration::from_secs(5), true, |_| Ok(()))
            .unwrap()
            .event_batches,
        1
    );
    let mut commands = CommandBuffer::new();
    commands.despawn(entity).unwrap();
    r.flush(&mut commands).unwrap();
    assert_eq!(
        r.update(Duration::from_secs(5), false, |_| Ok(()))
            .unwrap()
            .event_batches,
        0
    );
    assert_eq!(
        batches(r.physics())[0].1[0].transition,
        ContactTransition::SensorEnter
    );
    assert_eq!(r.entity_for(body), None);
    r.update(Duration::ZERO, true, |_| Ok(())).unwrap();
    assert_eq!(
        batches(r.physics())[0].1[0].transition,
        ContactTransition::SensorExit
    );
    let (replacement, _, _) = sensor_runtime();
    assert!(batches(replacement.physics()).is_empty());
    assert!(matches!(
        replacement.physics().body(body),
        Err(PhysicsError::ForeignWorld)
    ));
}

#[test]
fn physical_rollback_and_capacity_failure_do_not_publish_or_replace_previous_batches() {
    let (mut r, _, body) = sensor_runtime();
    let report = r
        .update(Duration::from_millis(50), false, |input| {
            if input.completed_ticks() == 1 {
                input.set_force(
                    body,
                    Force2d {
                        linear: [1_000_000.0, 0.0],
                        torque: 0.0,
                    },
                )?;
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(
        report.failure,
        Some(TickFailure::Step(PhysicsError::SimulationNumerical(_)))
    ));
    assert_eq!(
        (
            report.event_batches,
            report.schedule.failed,
            report.schedule.unexecuted
        ),
        (1, 1, 1)
    );
    let committed = batches(r.physics());
    assert_eq!(committed[0].1[0].transition, ContactTransition::SensorEnter);
    assert_eq!(
        r.update(Duration::from_millis(17), false, |_| Ok(()))
            .unwrap()
            .event_batches,
        0
    );
    assert_eq!(batches(r.physics()), committed);
    r.inputs().set_force(body, Force2d::default()).unwrap();
    let report = r
        .update(Duration::from_millis(17), false, |_| Ok(()))
        .unwrap();
    assert_eq!(report.event_batches, 1);
    assert_eq!(
        batches(r.physics())[0].1[0].transition,
        ContactTransition::SensorExit
    );

    let mut w = PhysicsWorld2d::with_step_config(config()).unwrap();
    let a = w
        .create_body(super::tests::body([0.0; 2], BodyMode2d::Static))
        .unwrap();
    let b = w
        .create_body(super::tests::body([0.0; 2], dynamic([180.0, 0.0])))
        .unwrap();
    w.attach_collider(a, box_collider(true)).unwrap();
    w.attach_collider(b, box_collider(false)).unwrap();
    w.set_contact_tracking(true);
    w.step().unwrap();
    let pose = w.body(b).unwrap().pose;
    let before = batches(&w);
    w.contact_history.as_mut().unwrap().event_limit = Some(1);
    assert!(matches!(
        w.step_for_update(true, false, None),
        Err(PhysicsError::EventLimit("delivered transitions"))
    ));
    assert_eq!(w.body(b).unwrap().pose, pose);
    assert_eq!(w.completed_ticks(), 1);
    assert_eq!(batches(&w), before);
    w.contact_history.as_mut().unwrap().event_limit = None;
    w.step().unwrap();
    assert_eq!(
        batches(&w)[0].1[0].transition,
        ContactTransition::SensorExit
    );
}

#[test]
fn canonical_order_is_independent_of_dense_relocation() {
    fn sample(
        remove: bool,
    ) -> Vec<(
        super::super::storage::LocalId,
        super::super::storage::LocalId,
    )> {
        let mut w = PhysicsWorld2d::with_step_config(config()).unwrap();
        let dummy = w
            .create_body(body([100.0, 100.0], BodyMode2d::Static))
            .unwrap();
        w.attach_collider(dummy, box_collider(false)).unwrap();
        for i in 0..6 {
            let owner = w
                .create_body(body(
                    [f64::from(i) * 0.5, 0.0],
                    if i == 0 {
                        BodyMode2d::Static
                    } else {
                        dynamic([0.0; 2])
                    },
                ))
                .unwrap();
            w.attach_collider(owner, box_collider(true)).unwrap();
        }
        if remove {
            w.destroy_body(dummy).unwrap();
        }
        w.set_contact_tracking(true);
        w.step().unwrap();
        let rows = batches(&w)[0]
            .1
            .iter()
            .map(|event| {
                let ColliderId { local: a, .. } = event.pair.a;
                let ColliderId { local: b, .. } = event.pair.b;
                (a, b)
            })
            .collect::<Vec<_>>();
        assert!(rows.windows(2).all(|w| w[0] < w[1]));
        rows
    }
    assert_eq!(sample(false), sample(true));
}
