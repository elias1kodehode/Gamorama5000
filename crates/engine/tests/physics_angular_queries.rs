use std::f64::consts::{PI, TAU};

#[test]
fn dense_closest_sweep_matches_single_target_searches() {
    let mut world = world(60);
    let targets = (0..110)
        .map(|i| {
            let at = polar(
                1.25 + f64::from(i % 5) * 0.09,
                0.42 + f64::from(i / 2) * 0.017,
            );
            let shape = if i % 3 == 0 {
                rect(0.024, 0.041)
            } else {
                disk(0.032)
            };
            let (_, id) = add(&mut world, at, shape, BodyMode2d::Static, false);
            (id, shape, at)
        })
        .collect::<Vec<_>>();
    for (translation, turn) in [
        ([0.0, 0.0], TAU),
        ([0.25, 0.13], TAU),
        ([0.0, 0.0], -2.0 * TAU),
    ] {
        let sweep = RotationalSweep2d::new(Pose2d::default(), rect(1.8, 0.03), translation, turn);
        let mut single = PhysicsWorld2d::new().unwrap();
        let mut best = None;
        for &(id, shape, at) in &targets {
            let (body, _) = add(&mut single, at, shape, BodyMode2d::Static, false);
            if let AngularSweepOutcome2d::Impact(hit) = single
                .query_rotational_sweep(sweep, GeometryFilter2d::default())
                .unwrap()
                .outcome
            {
                let key = (hit.fraction, id);
                if best.as_ref().is_none_or(|(old, _)| key < *old) {
                    best = Some((key, hit));
                }
            }
            single.destroy_body(body).unwrap();
        }
        let ((fraction, target), expected) = best.unwrap();
        let outcome = world
            .query_rotational_sweep(sweep, GeometryFilter2d::default())
            .unwrap()
            .outcome;
        let AngularSweepOutcome2d::Impact(hit) = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!(hit.collider, target);
        assert_eq!(hit.fraction.to_bits(), fraction.to_bits());
        assert_eq!(hit.pose, expected.pose);
        assert_eq!(hit.normal, expected.normal);
        assert_eq!(hit.witnesses, expected.witnesses);
    }
}

use gamorama5000_engine::physics::query::{
    AngularSweepIssue2d, AngularSweepOutcome2d, GeometryFilter2d, RotationalSweep2d,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, SensorObservation2d, SensorTransition2d, Shape2d, StepConfig2d,
    Velocity2d,
};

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
fn dynamic(linear: [f64; 2], angular: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d { linear, angular },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}
fn kinematic(linear: [f64; 2], angular: f64) -> BodyMode2d {
    BodyMode2d::Kinematic {
        velocity: Velocity2d { linear, angular },
    }
}
fn add(
    w: &mut PhysicsWorld2d,
    at: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
    sensor: bool,
) -> (BodyId, ColliderId) {
    let id = w
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: at,
                angle: 0.0,
            },
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.sensor = sensor;
    desc.material.friction = 0.0;
    desc.material.restitution = 1.0;
    (id, w.attach_collider(id, desc).unwrap())
}

fn polar(radius: f64, angle: f64) -> [f64; 2] {
    [radius * angle.cos(), radius * angle.sin()]
}

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} != {b} (tol {tolerance})");
}

fn observations(w: &PhysicsWorld2d) -> &[SensorObservation2d] {
    w.sensor_observation_batches().last().unwrap().observations
}

#[test]
fn closest_rotational_query_matches_pivot_solution_and_existing_ccd() {
    let mut w = world(60);
    let (_, arm) = add(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        kinematic([0.0; 2], TAU * 60.0),
        false,
    );
    let (ball, target) = add(
        &mut w,
        polar(1.25, 0.8),
        disk(0.09),
        dynamic([0.0; 2], 0.0),
        false,
    );
    w.set_body_ccd(ball, true).unwrap();
    let sweep = RotationalSweep2d::new(Pose2d::default(), rect(1.8, 0.03), [0.0; 2], TAU);
    let filter = GeometryFilter2d {
        exclude_collider: Some(arm),
        ..Default::default()
    };
    let reference = w.capture_snapshot().unwrap();
    let result = w.query_rotational_sweep(sweep, filter).unwrap();
    let AngularSweepOutcome2d::Impact(hit) = result.outcome else {
        panic!("{result:?}")
    };
    let angle = 0.8 - (0.12_f64 / 1.25).asin();
    near(hit.fraction, angle / TAU, 1e-8);
    near(hit.pose.angle, angle, 2e-8);
    assert!(result.angular_samples > 0);
    assert_eq!(hit.collider, target);
    assert!(hit.normal.is_some());
    assert!(hit.witnesses.into_iter().all(|w| w.is_some()));
    assert_eq!(
        w.query_rotational_sweep(sweep, filter).unwrap().outcome,
        result.outcome
    );
    assert_eq!(w.completed_ticks(), 0);
    let mut untouched = reference.fork().unwrap();
    w.step().unwrap();
    untouched.world.step().unwrap();
    let physical = w.ccd_impact_batches().last().unwrap().impacts[0];
    near(physical.fraction, hit.fraction, 1e-8);
    let clone_ball = untouched.handles.body(ball).unwrap();
    assert_eq!(
        w.body(ball).unwrap().pose,
        untouched.world.body(clone_ball).unwrap().pose
    );
    assert_eq!(
        w.body(ball).unwrap().velocity,
        untouched.world.body(clone_ball).unwrap().velocity
    );
}

#[test]
fn query_distinguishes_filters_overlap_tangent_and_budget() {
    let mut w = world(60);
    let (_, first) = add(
        &mut w,
        polar(1.25, 0.8),
        disk(0.09),
        BodyMode2d::Static,
        false,
    );
    let (_, second) = add(
        &mut w,
        polar(1.25, 0.8),
        disk(0.09),
        BodyMode2d::Static,
        false,
    );
    let mut sweep = RotationalSweep2d::new(Pose2d::default(), rect(1.8, 0.03), [0.0; 2], TAU);
    let query = |w: &mut PhysicsWorld2d, sweep, filter| {
        w.query_rotational_sweep(sweep, filter).unwrap().outcome
    };
    assert!(
        matches!(query(&mut w, sweep, GeometryFilter2d::default()), AngularSweepOutcome2d::Impact(h) if h.collider == first)
    );
    let filter = GeometryFilter2d {
        exclude_collider: Some(first),
        ..Default::default()
    };
    assert!(
        matches!(query(&mut w, sweep, filter), AngularSweepOutcome2d::Impact(h) if h.collider == second)
    );
    sweep.max_angular_samples = 1;
    assert!(matches!(
        query(&mut w, sweep, filter),
        AngularSweepOutcome2d::Inconclusive {
            issue: AngularSweepIssue2d::SampleLimit,
            ..
        }
    ));
    sweep.pose.angle = 0.8;
    assert!(
        matches!(query(&mut w, sweep, filter), AngularSweepOutcome2d::InitialOverlap(h) if h.fraction == 0.0)
    );

    let mut w = world(60);
    let (target, _) = add(
        &mut w,
        polar(1.8_f64.hypot(0.03) + 0.09, 0.8),
        disk(0.09),
        BodyMode2d::Static,
        false,
    );
    let sweep = RotationalSweep2d::new(Pose2d::default(), rect(1.8, 0.03), [0.0; 2], 2.4);
    assert!(matches!(
        query(&mut w, sweep, GeometryFilter2d::default()),
        AngularSweepOutcome2d::Inconclusive { .. }
    ));
    w.teleport(
        target,
        Pose2d {
            position: polar(1.8_f64.hypot(0.03) + 0.091, 0.8),
            angle: 0.0,
        },
    )
    .unwrap();
    assert_eq!(
        query(&mut w, sweep, GeometryFilter2d::default()),
        AngularSweepOutcome2d::Clear
    );
    let sweep = RotationalSweep2d::new(
        Pose2d {
            position: [-3.0, 0.0],
            angle: 0.0,
        },
        disk(0.1),
        [6.0, 0.0],
        3.0 * TAU,
    );
    w.teleport(target, Pose2d::default()).unwrap();
    let query = w
        .query_rotational_sweep(sweep, GeometryFilter2d::default())
        .unwrap();
    assert!(matches!(query.outcome, AngularSweepOutcome2d::Impact(_)));
    assert_eq!(query.angular_samples, 0);
}

#[test]
fn one_and_three_revolutions_publish_every_visit() {
    use SensorTransition2d::{Enter, Exit};
    for hz in [30, 60, 120, 240] {
        for rotations in [1, 3] {
            for rotating_sensor in [false, true] {
                let mut w = world(hz);
                let turn = f64::from(rotations) * TAU;
                let (_, arm) = add(
                    &mut w,
                    [0.0; 2],
                    rect(1.8, 0.03),
                    kinematic([0.0; 2], turn * f64::from(hz)),
                    rotating_sensor,
                );
                let (_, target) = add(
                    &mut w,
                    polar(1.25, 0.8),
                    disk(0.09),
                    BodyMode2d::Static,
                    !rotating_sensor,
                );
                w.set_sensor_continuous(if rotating_sensor { arm } else { target }, true)
                    .unwrap();
                let step = w.step().unwrap();
                assert_eq!(step.sensors.inconclusive_angular_pairs, 0);
                assert_eq!(step.ccd.impacts, 0);
                let events = observations(&w);
                assert_eq!(events.len(), rotations as usize * 4, "{events:?}");
                let width = (0.12_f64 / 1.25).asin();
                for (i, span) in events.as_chunks::<2>().0.iter().enumerate() {
                    let align = 0.8 + i as f64 * PI;
                    assert_eq!([span[0].transition, span[1].transition], [Enter, Exit]);
                    near(span[0].fraction, (align - width) / turn, 1e-8);
                    near(span[1].fraction, (align + width) / turn, 1e-8);
                }
            }
        }
    }
}

#[test]
fn persistent_and_uncertain_angular_sensor_episodes_are_distinct() {
    use SensorTransition2d::{CoverageLost, Enter};
    let mut w = world(60);
    let (_, arm) = add(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        kinematic([0.0; 2], TAU * 60.0),
        true,
    );
    let (_, central) = add(&mut w, [0.0; 2], disk(0.09), BodyMode2d::Static, false);
    let (_, grazing) = add(
        &mut w,
        polar(1.8_f64.hypot(0.03) + 0.09, 0.8),
        disk(0.09),
        BodyMode2d::Static,
        false,
    );
    w.set_sensor_continuous(arm, true).unwrap();
    let step = w.step().unwrap();
    assert_eq!(step.sensors.active_pairs, 1, "{:?}", observations(&w));
    let events = observations(&w);
    assert!(
        events
            .iter()
            .any(|e| e.pair.b == central && e.transition == Enter && e.initial_overlap)
    );
    assert!(
        !events
            .iter()
            .any(|e| e.pair.b == grazing && e.transition == Enter)
    );
    assert!(
        events
            .iter()
            .any(|e| e.pair.b == grazing && e.transition == CoverageLost)
    );
    let snapshot = w.capture_snapshot().unwrap();
    let mut fork = snapshot.fork().unwrap();
    let mut budget = w.continuous_sensor_config();
    budget.max_angular_samples_per_tick = 1;
    w.set_continuous_sensor_config(budget).unwrap();
    fork.world.set_continuous_sensor_config(budget).unwrap();
    let a = w.step().unwrap();
    let b = fork.world.step().unwrap();
    assert_eq!(a.sensors.inconclusive_angular_pairs, 2);
    assert_eq!(
        a.sensors.inconclusive_angular_pairs,
        b.sensors.inconclusive_angular_pairs
    );
    assert_eq!(a.sensors.angular_samples, 1);
    assert_eq!(a.sensors.active_pairs, 1);
    assert_eq!(observations(&w).len(), 3);
}

#[test]
fn angular_observation_budget_failure_rejects_without_partial_history() {
    let mut w = world(60);
    let (rotor, arm) = add(
        &mut w,
        [0.0; 2],
        rect(1.8, 0.03),
        kinematic([0.0; 2], TAU * 60.0),
        true,
    );
    add(
        &mut w,
        polar(1.25, 0.8),
        disk(0.09),
        BodyMode2d::Static,
        false,
    );
    w.set_sensor_continuous(arm, true).unwrap();
    let start = w.body(rotor).unwrap();
    let mut budget = w.continuous_sensor_config();
    budget.max_transitions_per_tick = 3;
    w.set_continuous_sensor_config(budget).unwrap();
    assert!(matches!(
        w.step(),
        Err(PhysicsError::SimulationLimit("sensor transitions per tick"))
    ));
    assert_eq!(w.body(rotor).unwrap(), start);
    assert_eq!(w.completed_ticks(), 0);
    assert_eq!(w.sensor_observation_batches().count(), 0);
    budget.max_transitions_per_tick = 4;
    w.set_continuous_sensor_config(budget).unwrap();
    assert_eq!(w.step().unwrap().sensors.transitions, 4);
}

#[test]
fn sensor_uses_spin_generated_by_accepted_physical_impact() {
    let mut w = world(60);
    let (ball, _) = add(
        &mut w,
        [-2.0, 0.3],
        disk(0.25),
        dynamic([240.0, 0.0], 0.0),
        false,
    );
    let (_, rotor) = add(
        &mut w,
        [0.0; 2],
        rect(0.4, 0.6),
        BodyMode2d::Dynamic {
            velocity: Velocity2d::default(),
            mass: MassProperties2d {
                mass: 2.0,
                bare_inertia: 1.0,
            },
        },
        false,
    );
    let (_, zone) = add(&mut w, [0.8, 0.60], disk(0.07), BodyMode2d::Static, true);
    for id in [w.body(ball).unwrap().collider.unwrap(), rotor] {
        let mut desc = w.collider(id).unwrap().desc;
        desc.material.restitution = 0.5;
        w.edit_collider(id, desc).unwrap();
    }
    w.set_body_ccd(ball, true).unwrap();
    w.set_sensor_continuous(zone, true).unwrap();
    let mut untracked = w.fork().unwrap();
    untracked
        .world
        .set_sensor_continuous(untracked.handles.collider(zone).unwrap(), false)
        .unwrap();
    let step = w.step().unwrap();
    assert_eq!(step.sensors.inconclusive_angular_pairs, 0);
    let physical = w.ccd_impact_batches().last().unwrap().impacts[0];
    assert!(!physical.rotational);
    assert!(observations(&w).iter().any(|event| event.pair.a == rotor
        && event.transition == SensorTransition2d::Enter
        && event.fraction > physical.fraction));
    assert_eq!(step.ccd, untracked.world.step().unwrap().ccd);
    for (id, body) in w.bodies() {
        let compare = untracked
            .world
            .body(untracked.handles.body(id).unwrap())
            .unwrap();
        assert_eq!((body.pose, body.velocity), (compare.pose, compare.velocity));
    }
}

#[test]
fn hypothetical_transaction_changes_branch_sweep_without_touching_source() {
    use gamorama5000_engine::physics::{BodyPatch2d, ClearancePolicy2d, PhysicsEdit2d};
    let mut w = world(60);
    let (target, collider) = add(
        &mut w,
        polar(1.25, 0.8),
        disk(0.09),
        BodyMode2d::Static,
        false,
    );
    let sweep = RotationalSweep2d::new(Pose2d::default(), rect(1.8, 0.03), [0.12, 0.0], TAU);
    let mut branch = w.fork().unwrap();
    let mapped = branch.handles.body(target).unwrap();
    let mut proposal = BodyPatch2d::default();
    proposal.pose = Some(pose_at([2.2, 0.0]));
    let check = ClearancePolicy2d::Require {
        allow_touching: true,
        include_sensors: false,
        respect_filters: true,
    };
    branch
        .world
        .apply_edits(&[PhysicsEdit2d::Body(mapped, proposal)], check)
        .unwrap();
    assert_eq!(
        branch
            .world
            .query_rotational_sweep(sweep, GeometryFilter2d::default())
            .unwrap()
            .outcome,
        AngularSweepOutcome2d::Clear
    );
    branch.world.step().unwrap();
    drop(branch);
    let original = w
        .query_rotational_sweep(sweep, GeometryFilter2d::default())
        .unwrap();
    assert!(matches!(original.outcome, AngularSweepOutcome2d::Impact(h) if h.collider == collider));
    assert_eq!(w.completed_ticks(), 0);
}

fn pose_at(position: [f64; 2]) -> Pose2d {
    Pose2d {
        position,
        angle: 0.0,
    }
}

#[test]
fn physical_rebound_prevents_angular_entry_and_exit_on_the_discarded_path() {
    let mut w = world(60);
    let (_, after_wall) = add(
        &mut w,
        [0.9, 0.0],
        rect(0.7, 0.05),
        kinematic([0.0; 2], 60.0),
        true,
    );
    let (_, enclosing) = add(
        &mut w,
        [-1.6, 0.0],
        rect(1.45, 1.35),
        kinematic([0.0; 2], 10.0),
        true,
    );
    let (_, wall) = add(&mut w, [0.0; 2], rect(0.05, 1.0), BodyMode2d::Static, false);
    // Keep the wall out of the observation streams without filtering the shot.
    for zone in [after_wall, enclosing] {
        let mut desc = w.collider(zone).unwrap().desc;
        desc.filter.category = 2;
        desc.filter.mask = 1;
        w.edit_collider(zone, desc).unwrap();
    }
    let mut desc = w.collider(wall).unwrap().desc;
    desc.filter.category = 4;
    desc.filter.mask = 1;
    w.edit_collider(wall, desc).unwrap();
    let (ball, fixture) = add(
        &mut w,
        [-2.0, 0.03],
        disk(0.1),
        dynamic([240.0, 0.0], 0.0),
        false,
    );
    let mut desc = w.collider(fixture).unwrap().desc;
    desc.filter.category = 1;
    w.edit_collider(fixture, desc).unwrap();
    w.set_sensor_continuous(after_wall, true).unwrap();
    w.set_sensor_continuous(enclosing, true).unwrap();
    let mut crossed = w.fork().unwrap();
    w.set_body_ccd(ball, true).unwrap();
    let no_bounce = crossed.world.step().unwrap();
    assert_eq!(no_bounce.sensors.inconclusive_angular_pairs, 0);
    let zones = [after_wall, enclosing].map(|zone| crossed.handles.collider(zone).unwrap());
    let observed = observations(&crossed.world);
    assert!(
        observed
            .iter()
            .any(|e| e.pair.a == zones[0] && e.transition == SensorTransition2d::Enter)
    );
    assert!(
        observed
            .iter()
            .any(|e| e.pair.a == zones[1] && e.transition == SensorTransition2d::Exit)
    );
    let bounce = w.step().unwrap();
    assert_eq!(bounce.ccd.impacts, 1);
    assert_eq!(bounce.sensors.inconclusive_angular_pairs, 0);
    let observed = observations(&w);
    assert_eq!(observed.len(), 1, "{observed:?}");
    assert_eq!(observed[0].pair.a, enclosing);
    assert!(observed[0].initial_overlap);
}
