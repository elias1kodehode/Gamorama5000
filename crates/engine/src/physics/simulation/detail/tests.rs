use super::*;
use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, Pose2d, Shape2d, StepConfig2d,
    Velocity2d,
};

fn world() -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
    .unwrap()
}

fn pose(position: [f64; 2]) -> Pose2d {
    Pose2d {
        position,
        angle: 0.0,
    }
}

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

fn add(
    w: &mut PhysicsWorld2d,
    mode: BodyMode2d,
    at: [f64; 2],
    desc: ColliderDesc2d,
) -> (BodyId, ColliderId) {
    let body = w
        .create_body(BodyDesc2d {
            pose: pose(at),
            mode,
        })
        .unwrap();
    (body, w.attach_collider(body, desc).unwrap())
}

fn circle() -> ColliderDesc2d {
    ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 })
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-12,
        "{actual} versus {expected}"
    );
}

#[test]
fn impact_observes_pre_solve_velocity_and_solved_point_impulse() {
    let mut w = world();
    w.set_detailed_contact_tracking(true);
    w.set_restitution_combine(RestitutionCombine2d::Minimum);
    let mut disc = circle();
    disc.material.friction = 0.4;
    disc.material.restitution = 0.5;
    let (ball, _) = add(&mut w, dynamic([4.0, 1.0]), [-0.499, 0.0], disc);
    disc.material.friction = 0.9;
    disc.material.restitution = 1.0;
    let (wall, _) = add(&mut w, BodyMode2d::Static, [0.5, 0.0], disc);
    w.step().unwrap();
    let batch = w.detailed_contact_batches().next().unwrap();
    assert_eq!(batch.tick, 1);
    let [detail] = batch.contacts else {
        panic!("expected one contact")
    };
    assert_eq!(detail.bodies, [ball, wall]);
    assert_eq!(detail.phase, ContactPhase2d::Started);
    assert_eq!(detail.manifold.normal, [1.0, 0.0]);
    let geometry = detail.manifold.points()[0];
    near(geometry.separation, -0.001);
    let material = detail.material.unwrap();
    near(material.friction, 0.6);
    near(material.restitution, 0.5);
    let motion = detail.point_motion()[0];
    assert_eq!(motion.relative_velocity, [-4.0, -1.0]);
    near(motion.normal_speed, -4.0);
    near(motion.tangent_speed, -1.0);
    let solved = motion.solved_impulse.unwrap();
    near(solved.target_normal_speed, 2.0);
    near(solved.normal, 6.0);
    let arm = (geometry.witness_a[0] + geometry.witness_b[0]) * 0.5 + 0.499;
    near(solved.tangent, 1.0 / (1.0 + arm * arm / 0.125));
    let state = w.body(ball).unwrap();
    near(state.velocity.linear[0], -2.0);
    assert!(w.contact_batches().next().is_none());
}

#[test]
fn detail_reports_two_points_and_sensor_motion_without_solver_quantity() {
    let mut w = world();
    let mut desc = ColliderDesc2d::new(Shape2d::Box {
        half_extents: [0.5; 2],
    });
    let (_, a) = add(&mut w, BodyMode2d::Static, [0.0, -0.5], desc);
    let (body, b) = add(&mut w, dynamic([0.0, -2.0]), [0.0, 0.5], desc);
    w.set_detailed_contact_tracking(true);
    w.step().unwrap();
    let batch = w.detailed_contact_batches().next().unwrap();
    assert_eq!(batch.contacts[0].manifold.points().len(), 2);
    assert_eq!(batch.contacts[0].point_motion().len(), 2);
    for row in batch.contacts[0].point_motion() {
        near(row.normal_speed, -2.0);
        assert!(row.solved_impulse.unwrap().normal > 0.0);
    }
    w.teleport(body, pose([0.0, 0.5])).unwrap();
    desc.sensor = true;
    w.edit_collider(a, desc).unwrap();
    w.step().unwrap();
    let batch = w.detailed_contact_batches().next().unwrap();
    let contact = batch.contacts[0];
    assert_eq!(contact.manifold.pair, ColliderPair { a, b });
    assert_eq!(contact.manifold.kind, ContactKind::Sensor);
    assert_eq!(contact.phase, ContactPhase2d::Started);
    assert_eq!(contact.material, None);
    assert!(
        contact
            .point_motion()
            .iter()
            .all(|point| point.solved_impulse.is_none())
    );
    assert_eq!(batch.ended[0].reason, ContactEndReason2d::KindChanged);
    assert_eq!(batch.ended[0].kind, ContactKind::Physical);
}

#[test]
fn lifecycle_distinguishes_resting_edits_removal_and_normal_separation() {
    let mut w = world();
    let (_, wall) = add(&mut w, BodyMode2d::Static, [0.0; 2], circle());
    let (ball, ball_shape) = add(&mut w, dynamic([1.0, 0.0]), [1.0, 0.0], circle());
    w.set_detailed_contact_tracking(true);
    w.set_contact_tracking(true);
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts[0].phase,
        ContactPhase2d::Started
    );
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().ended[0].reason,
        ContactEndReason2d::Separated
    );
    w.teleport(ball, pose([1.0, 0.0])).unwrap();
    w.set_velocity(ball, Velocity2d::default()).unwrap();
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts[0].phase,
        ContactPhase2d::Started
    );
    let mut desc = circle();
    desc.material.friction = 0.2;
    w.edit_collider(wall, desc).unwrap();
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts[0].phase,
        ContactPhase2d::Persisting
    );
    assert!(w.contact_batches().next().unwrap().events.is_empty());
    desc.shape = Shape2d::Circle { radius: 0.501 };
    w.edit_collider(wall, desc).unwrap();
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts[0].phase,
        ContactPhase2d::GeometryChanged
    );
    w.teleport(ball, pose([2.0, 0.0])).unwrap();
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().ended[0].reason,
        ContactEndReason2d::GeometryChanged
    );
    w.teleport(ball, pose([1.0, 0.0])).unwrap();
    w.step().unwrap();
    desc.filter.category = 0;
    w.edit_collider(wall, desc).unwrap();
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().ended[0].reason,
        ContactEndReason2d::Filtered
    );
    w.edit_collider(wall, circle()).unwrap();
    w.step().unwrap();
    w.destroy_body(ball).unwrap();
    w.step().unwrap();
    let ending = w.detailed_contact_batches().next().unwrap().ended[0];
    assert_eq!(ending.reason, ContactEndReason2d::Removed);
    assert_eq!(ending.pair.b, ball_shape);
    assert!(w.collider(ending.pair.b).is_err());
}

#[test]
fn detailed_limit_and_failed_step_preserve_published_batches() {
    let mut w = world();
    add(&mut w, BodyMode2d::Static, [0.0; 2], circle());
    add(&mut w, dynamic([0.0; 2]), [1.0, 0.0], circle());
    w.set_detailed_contact_tracking(true);
    w.step().unwrap();
    let old = w.detailed_contact_batches().next().unwrap().contacts[0];
    w.contact_details.as_mut().unwrap().limit = Some(0);
    assert!(matches!(w.step(), Err(PhysicsError::EventLimit(_))));
    assert_eq!(w.completed_ticks(), 1);
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts,
        &[old]
    );
    w.contact_details.as_mut().unwrap().limit = None;
    let bad = w
        .create_body(BodyDesc2d {
            pose: pose([100_000.0, 0.0]),
            mode: dynamic([1.0, 0.0]),
        })
        .unwrap();
    assert!(matches!(
        w.step(),
        Err(PhysicsError::SimulationNumerical(_))
    ));
    assert_eq!(w.completed_ticks(), 1);
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts,
        &[old]
    );
    w.destroy_body(bad).unwrap();
    w.step().unwrap();
    assert_eq!(
        w.detailed_contact_batches().next().unwrap().contacts[0].phase,
        ContactPhase2d::Persisting
    );
    w.set_detailed_contact_tracking(false);
    assert!(w.detailed_contact_storage().is_none());
}
