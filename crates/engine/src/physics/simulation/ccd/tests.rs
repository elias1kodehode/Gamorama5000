use super::*;
use crate::physics::geometry::Vec2;
use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, Material2d, Pose2d, Shape2d,
    Velocity2d,
};

fn world(hz: u32) -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: hz,
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
    .unwrap()
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}

fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}

fn pose(position: [f64; 2]) -> Pose2d {
    Pose2d {
        position,
        angle: 0.0,
    }
}

fn velocity(linear: [f64; 2]) -> Velocity2d {
    Velocity2d {
        linear,
        angular: 0.0,
    }
}

fn dynamic(mass: f64, linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: velocity(linear),
        mass: MassProperties2d {
            mass,
            bare_inertia: 1.0,
        },
    }
}

fn body(
    w: &mut PhysicsWorld2d,
    position: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
    restitution: f64,
) -> BodyId {
    let id = w
        .create_body(BodyDesc2d {
            pose: pose(position),
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.material = Material2d {
        friction: 0.0,
        restitution,
    };
    w.attach_collider(id, desc).unwrap();
    id
}

fn wall(w: &mut PhysicsWorld2d, x: f64) -> BodyId {
    body(w, [x, 0.0], rect(0.05, 3.0), BodyMode2d::Static, 1.0)
}

fn near(a: f64, b: f64, tolerance: f64) {
    assert!(
        (a - b).abs() <= tolerance,
        "actual={a}, expected={b}, tolerance={tolerance}"
    );
}

fn impacts(w: &PhysicsWorld2d) -> &[CcdImpact2d] {
    w.ccd_impact_batches().last().unwrap().impacts
}

#[test]
fn wall_response_uses_remaining_tick_and_all_restitution_rules() {
    use RestitutionCombine2d::*;
    for (rule, effective) in [
        (Maximum, 0.8),
        (Minimum, 0.4),
        (Average, 0.6),
        (Multiply, 0.32),
    ] {
        let mut w = world(60);
        w.set_restitution_combine(rule);
        body(&mut w, [0.0; 2], rect(0.05, 3.0), BodyMode2d::Static, 0.4);
        let ball = body(
            &mut w,
            [-2.0, 0.0],
            disk(0.25),
            dynamic(1.0, [240.0, 0.0]),
            0.8,
        );
        w.set_body_ccd(ball, true).unwrap();
        w.set_contact_tracking(true);
        w.set_detailed_contact_tracking(true);
        let report = w.step().unwrap();
        assert_eq!(report.ccd.impacts, 1);
        assert_eq!(report.ccd.advances, 1);
        let impact = &impacts(&w)[0];
        near(impact.fraction, 0.425, 1e-13);
        near(impact.manifold.points()[0].witness_a[0], -0.05, 1e-7);
        near(impact.material.restitution, effective, 1e-14);
        let motion = impact.point_motion()[0];
        near(motion.normal_speed, -240.0, 1e-12);
        near(
            motion.solved_impulse.unwrap().normal,
            (1.0 + effective) * 240.0,
            1e-12,
        );
        near(
            w.body(ball).unwrap().velocity.linear[0],
            -240.0 * effective,
            1e-12,
        );
        near(
            w.body(ball).unwrap().pose.position[0],
            -0.3 - 2.3 * effective,
            1e-12,
        );
        assert!(w.contact_batches().next().unwrap().events.is_empty());
        assert!(
            w.detailed_contact_batches()
                .next()
                .unwrap()
                .contacts
                .is_empty()
        );
        println!(
            "{rule:?},fraction={},vx={},x={}",
            impact.fraction,
            w.body(ball).unwrap().velocity.linear[0],
            w.body(ball).unwrap().pose.position[0]
        );
    }
}

#[test]
fn moving_circles_exchange_analytical_momentum_for_equal_and_unequal_mass() {
    for m in [1.0, 3.0] {
        let mut w = world(60);
        let a = body(
            &mut w,
            [-2.0, 0.0],
            disk(0.25),
            dynamic(1.0, [240.0, 0.0]),
            1.0,
        );
        let b = body(
            &mut w,
            [2.0, 0.0],
            disk(0.25),
            dynamic(m, [-120.0, 0.0]),
            1.0,
        );
        w.set_body_ccd(a, true).unwrap();
        assert!(!w.body_ccd_enabled(b).unwrap());
        w.step().unwrap();
        near(impacts(&w)[0].fraction, 3.5 / 6.0, 1e-13);
        let after = [a, b].map(|body| w.body(body).unwrap().velocity.linear[0]);
        let impulse = 720.0 / (1.0 + 1.0 / m);
        near(after[0], 240.0 - impulse, 1e-11);
        near(after[1], -120.0 + impulse / m, 1e-11);
        near(after[0] + m * after[1], 240.0 - m * 120.0, 1e-10);
        near(
            after[0].powi(2) + m * after[1].powi(2),
            240.0_f64.powi(2) + m * 120.0_f64.powi(2),
            1e-8,
        );
    }
}

#[test]
fn swept_bounds_cover_an_unflagged_kinematic_target_crossing_the_path() {
    let mut w = world(60);
    let ball = body(
        &mut w,
        [-2.0, 0.0],
        disk(0.2),
        dynamic(1.0, [180.0, 0.0]),
        1.0,
    );
    let target = body(
        &mut w,
        [1.0, 0.0],
        rect(0.1, 2.0),
        BodyMode2d::Kinematic {
            velocity: velocity([-60.0, 0.0]),
        },
        1.0,
    );
    w.set_body_ccd(ball, true).unwrap();
    w.step().unwrap();
    near(impacts(&w)[0].fraction, 0.675, 1e-13);
    near(w.body(ball).unwrap().velocity.linear[0], -300.0, 1e-12);
    near(w.body(ball).unwrap().pose.position[0], -1.6, 1e-12);
    near(w.body(target).unwrap().pose.position[0], 0.0, 1e-12);
    near(w.body(target).unwrap().velocity.linear[0], -60.0, 1e-12);

    let mut w = world(60);
    let ball = body(&mut w, [0.0; 2], disk(0.2), dynamic(1.0, [0.0; 2]), 1.0);
    body(
        &mut w,
        [0.0, -2.0],
        rect(0.5, 0.1),
        BodyMode2d::Kinematic {
            velocity: velocity([0.0, 240.0]),
        },
        1.0,
    );
    w.set_body_ccd(ball, true).unwrap();
    w.step().unwrap();
    near(impacts(&w)[0].fraction, 0.425, 1e-13);
    near(w.body(ball).unwrap().velocity.linear[1], 480.0, 1e-12);
}

#[test]
fn multiple_impacts_rebuild_trajectories_and_progress_on_one_clock() {
    let mut w = world(60);
    let walls = [wall(&mut w, -1.0), wall(&mut w, 1.0)];
    let ball = body(
        &mut w,
        [0.0; 2],
        disk(0.15),
        dynamic(1.0, [360.0, 0.0]),
        1.0,
    );
    w.set_body_ccd(ball, true).unwrap();
    let report = w.step().unwrap();
    assert_eq!(
        (report.ccd.advances, report.ccd.impacts, w.completed_ticks()),
        (4, 4, 1)
    );
    for (i, impact) in impacts(&w).iter().enumerate() {
        near(impact.fraction, (0.8 + 1.6 * i as f64) / 6.0, 1e-13);
        assert_eq!(impact.sequence, i + 1);
        assert_eq!(impact.bodies[0], walls[(i + 1) % 2]);
    }
    near(w.body(ball).unwrap().pose.position[0], -0.4, 1e-12);
    near(w.body(ball).unwrap().velocity.linear[0], 360.0, 1e-12);
}

#[test]
fn off_center_impact_solves_with_rotational_inertia_and_enables_angular_search() {
    let mut w = world(60);
    let ball = body(
        &mut w,
        [-2.0, 0.3],
        disk(0.25),
        dynamic(1.0, [240.0, 0.0]),
        0.5,
    );
    let target = body(
        &mut w,
        [0.0; 2],
        rect(0.4, 0.6),
        dynamic(2.0, [0.0; 2]),
        0.5,
    );
    w.set_body_ccd(ball, true).unwrap();
    let report = w.step().unwrap();
    let hit = impacts(&w)[0];
    near(hit.fraction, 1.35 / 4.0, 1e-13);
    let inertia = 2.0 * (0.4_f64.powi(2) + 0.6_f64.powi(2)) / 3.0;
    let j = 360.0 / (1.0 + 0.5 + 0.09 / inertia);
    near(
        hit.point_motion()[0].solved_impulse.unwrap().normal,
        j,
        1e-10,
    );
    near(
        w.body(target).unwrap().velocity.angular,
        -0.3 * j / inertia,
        1e-9,
    );
    assert!(report.ccd.rotating_candidates >= 1);
}

#[test]
fn rectangle_translation_and_grazing_disks_have_analytic_toi() {
    let mut w = world(60);
    w.set_solver_iterations(16, 3).unwrap();
    let a = body(
        &mut w,
        [-2.0, 0.0],
        rect(0.25, 0.3),
        dynamic(1.0, [240.0, 0.0]),
        0.6,
    );
    let b = body(
        &mut w,
        [0.5, 0.0],
        rect(0.1, 0.5),
        BodyMode2d::Kinematic {
            velocity: velocity([-30.0, 0.0]),
        },
        0.6,
    );
    w.set_body_ccd(a, true).unwrap();
    w.step().unwrap();
    let hit = impacts(&w)[0];
    near(hit.fraction, 2.15 / 4.5, 1e-13);
    assert_eq!((hit.bodies, hit.point_motion().len()), ([a, b], 2));
    near(w.body(a).unwrap().velocity.linear[0], -192.0, 1e-7);
    let mut w = world(60);
    let a = body(
        &mut w,
        [-2.0, 0.0199],
        disk(0.01),
        dynamic(1.0, [240.0, 0.0]),
        1.0,
    );
    body(&mut w, [0.0; 2], disk(0.01), BodyMode2d::Static, 1.0);
    w.set_body_ccd(a, true).unwrap();
    w.step().unwrap();
    let x = -(0.02_f64.powi(2) - 0.0199_f64.powi(2)).sqrt();
    let hit = impacts(&w)[0];
    near(hit.fraction, (2.0 + x) / 4.0, 1e-13);
    near(hit.manifold.normal[0], -x / 0.02, 1e-5);
    near(hit.manifold.normal[1], -0.0199 / 0.02, 1e-5);
}

#[test]
fn touching_approach_rest_and_separation_are_not_transient_impacts() {
    for input in [-20.0, 0.0, 20.0] {
        let mut w = world(60);
        wall(&mut w, 0.0);
        let a = body(
            &mut w,
            [-0.3, 0.0],
            disk(0.25),
            dynamic(1.0, [input, 0.0]),
            1.0,
        );
        w.set_body_ccd(a, true).unwrap();
        w.step().unwrap();
        assert!(impacts(&w).is_empty());
        near(w.body(a).unwrap().velocity.linear[0], -input.abs(), 1e-13);
    }
}

#[test]
fn impact_limit_rejects_atomically_and_retry_replays() {
    let make = || {
        let mut w = world(60);
        wall(&mut w, -1.0);
        wall(&mut w, 1.0);
        let ball = body(
            &mut w,
            [0.0; 2],
            disk(0.15),
            dynamic(1.0, [360.0, 0.0]),
            1.0,
        );
        w.set_body_ccd(ball, true).unwrap();
        (w, ball)
    };
    let (mut w, ball) = make();
    let mut config = w.ccd_config();
    config.max_advances = 1;
    w.set_ccd_config(config).unwrap();
    let before = w.body(ball).unwrap();
    assert!(matches!(
        w.step(),
        Err(PhysicsError::SimulationLimit("CCD impact advances"))
    ));
    assert_eq!(w.body(ball).unwrap(), before);
    assert_eq!(w.completed_ticks(), 0);
    assert_eq!(w.ccd_impact_batches().count(), 0);
    w.set_ccd_config(CcdConfig2d::default()).unwrap();
    let (mut replay, replay_ball) = make();
    w.step().unwrap();
    replay.step().unwrap();
    assert_eq!(
        w.body(ball).unwrap().pose,
        replay.body(replay_ball).unwrap().pose
    );
    assert_eq!(
        w.body(ball).unwrap().velocity,
        replay.body(replay_ball).unwrap().velocity
    );
    assert!(
        impacts(&w)
            .iter()
            .zip(impacts(&replay))
            .all(|(a, b)| a.fraction.to_bits() == b.fraction.to_bits())
    );
}

#[test]
fn momentum_cascades_to_unflagged_circles_and_exact_ties_are_canonical() {
    let mut w = world(60);
    let a = body(
        &mut w,
        [-2.0, 0.0],
        disk(0.25),
        dynamic(1.0, [360.0, 0.0]),
        1.0,
    );
    let b = body(&mut w, [0.0; 2], disk(0.25), dynamic(1.0, [0.0; 2]), 1.0);
    let c = body(&mut w, [2.0, 0.0], disk(0.25), dynamic(1.0, [0.0; 2]), 1.0);
    w.set_body_ccd(a, true).unwrap();
    w.step().unwrap();
    assert_eq!(
        impacts(&w).iter().map(|hit| hit.bodies).collect::<Vec<_>>(),
        [[a, b], [b, c]]
    );
    near(impacts(&w)[1].fraction, 0.5, 1e-13);
    near(w.body(c).unwrap().pose.position[0], 5.0, 1e-12);
    near(w.body(c).unwrap().velocity.linear[0], 360.0, 1e-12);
    assert!(!w.body_ccd_enabled(b).unwrap());

    let mut w = world(60);
    let a = body(&mut w, [0.0; 2], disk(0.25), dynamic(1.0, [120.0; 2]), 1.0);
    let b = body(&mut w, [1.0, 0.0], rect(0.05, 8.0), BodyMode2d::Static, 1.0);
    let c = body(&mut w, [0.0, 1.0], rect(8.0, 0.05), BodyMode2d::Static, 1.0);
    w.set_body_ccd(a, true).unwrap();
    let report = w.step().unwrap();
    assert_eq!((report.ccd.advances, report.ccd.impacts), (1, 2));
    assert_eq!(
        impacts(&w).iter().map(|hit| hit.bodies).collect::<Vec<_>>(),
        [[a, b], [a, c]]
    );
    for hit in impacts(&w) {
        near(hit.fraction, 0.35, 1e-13);
    }
    assert_eq!(w.body(a).unwrap().velocity.linear, [-120.0; 2]);
}

#[test]
fn tangent_friction_uses_the_shared_midpoint_constraint() {
    let mut w = world(60);
    let ball = body(
        &mut w,
        [-2.0, 0.0],
        disk(0.25),
        dynamic(1.0, [240.0, 2.0]),
        0.5,
    );
    let wall = body(&mut w, [0.0; 2], rect(0.05, 3.0), BodyMode2d::Static, 0.5);
    for (id, mu) in [(ball, 0.4), (wall, 0.9)] {
        let collider = w.body(id).unwrap().collider.unwrap();
        let mut desc = w.collider(collider).unwrap().desc;
        desc.material.friction = mu;
        w.edit_collider(collider, desc).unwrap();
    }
    w.set_body_ccd(ball, true).unwrap();
    w.step().unwrap();
    let impact = impacts(&w)[0];
    let motion = impact.point_motion()[0];
    let solved = motion.solved_impulse.unwrap();
    near(impact.material.friction, 0.6, 1e-13);
    near(motion.tangent_speed, -2.0, 1e-13);
    near(solved.tangent, 2.0 / 3.0, 1e-12);
    near(w.body(ball).unwrap().velocity.angular, -16.0 / 3.0, 1e-11);
}

#[test]
fn a_resting_stack_joins_the_impact_solve_without_duplicate_begins() {
    let mut w = world(60);
    w.set_solver_iterations(16, 3).unwrap();
    w.set_contact_tracking(true);
    body(&mut w, [0.0, -0.5], rect(5.0, 0.5), BodyMode2d::Static, 0.0);
    let mut stack = Vec::new();
    for i in 0..3 {
        stack.push(body(
            &mut w,
            [0.0, 0.5 + f64::from(i)],
            rect(0.5, 0.5),
            dynamic(1.0, [0.0; 2]),
            0.0,
        ));
    }
    w.step().unwrap();
    let striker = body(
        &mut w,
        [0.0, 5.0],
        disk(0.25),
        dynamic(1.0, [0.0, -240.0]),
        0.0,
    );
    w.set_body_ccd(striker, true).unwrap();
    let report = w.step().unwrap();
    assert_eq!(report.ccd.impacts, 1);
    assert!(report.ccd.island_checks >= 3);
    assert!(w.contact_batches().next().unwrap().events.is_empty());
    // Iteration residual is bounded in this three-box stack.
    assert!(w.body(stack[0]).unwrap().pose.position[1] > 0.45);
    assert!(w.body(striker).unwrap().pose.position[1] > 3.1);
}

#[test]
fn rotating_rectangles_sensors_and_filters_have_explicit_behavior() {
    let mut w = world(60);
    let a = body(
        &mut w,
        [-2.0, 0.0],
        disk(0.2),
        dynamic(1.0, [240.0, 0.0]),
        1.0,
    );
    let b = body(
        &mut w,
        [0.0; 2],
        rect(0.05, 1.5),
        BodyMode2d::Kinematic {
            velocity: Velocity2d {
                angular: 30.0,
                ..Velocity2d::default()
            },
        },
        1.0,
    );
    w.set_body_ccd(a, true).unwrap();
    w.set_contact_tracking(true);
    let report = w.step().unwrap();
    assert!(report.ccd.rotating_candidates > 0);
    assert_eq!(report.ccd.impacts, 1);
    assert!(impacts(&w)[0].rotational);
    w.teleport(a, pose([-2.0, 0.0])).unwrap();
    let collider = w.body(b).unwrap().collider.unwrap();
    let mut desc = w.collider(collider).unwrap().desc;
    desc.sensor = true;
    w.edit_collider(collider, desc).unwrap();
    let report = w.step().unwrap();
    assert_eq!((report.ccd.candidates, report.ccd.impacts), (0, 0));
    assert!(w.contact_batches().next().unwrap().events.is_empty());
    w.teleport(a, pose([-2.0, 0.0])).unwrap();
    desc.sensor = false;
    desc.filter.mask = 0;
    w.edit_collider(collider, desc).unwrap();
    assert_eq!(w.step().unwrap().ccd.candidates, 0);
}

#[path = "tests_angular.rs"]
mod angular;

#[test]
fn ccd_configuration_lifetime_limits_and_queries_are_deterministic() {
    use crate::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
    let make = || {
        let mut w = world(60);
        wall(&mut w, -1.0);
        let id = body(
            &mut w,
            [0.0; 2],
            disk(0.15),
            dynamic(1.0, [360.0, 0.0]),
            1.0,
        );
        wall(&mut w, 1.0);
        w.set_body_ccd(id, true).unwrap();
        (w, id)
    };
    let (mut a, id) = make();
    let (mut b, other) = make();
    let mut config = a.ccd_config();
    config.minimum_travel = f64::NAN;
    assert!(matches!(
        a.set_ccd_config(config),
        Err(PhysicsError::InvalidNumber(_))
    ));
    config.minimum_travel = 0.0;
    config.max_advances = 0;
    assert!(matches!(
        a.set_ccd_config(config),
        Err(PhysicsError::InvalidNumber(_))
    ));
    for _ in 0..40 {
        let _ = a
            .query_geometry(
                GeometryQuery2d::Point {
                    position: [0.0; 2],
                    mode: QueryMode2d::All,
                },
                GeometryFilter2d::default(),
            )
            .unwrap();
        let sa = a.step().unwrap();
        let sb = b.step().unwrap();
        assert_eq!(sa.ccd.impacts, sb.ccd.impacts);
        assert_eq!(a.body(id).unwrap().pose, b.body(other).unwrap().pose);
        assert_eq!(
            a.body(id).unwrap().velocity,
            b.body(other).unwrap().velocity
        );
        assert!(
            impacts(&a)
                .iter()
                .zip(impacts(&b))
                .all(|(a, b)| a.fraction.to_bits() == b.fraction.to_bits())
        );
    }
    a.destroy_body(id).unwrap();
    assert!(matches!(
        a.body_ccd_enabled(id),
        Err(PhysicsError::StaleIdentity)
    ));
    let body = body(&mut a, [0.0; 2], disk(0.15), dynamic(1.0, [0.0; 2]), 1.0);
    assert!(!a.body_ccd_enabled(body).unwrap());
    assert_eq!(a.step().unwrap().ccd.sweeps, 0);
}

#[test]
fn runtime_inputs_execute_once_and_publish_separate_impact_batches() {
    use crate::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};
    use std::time::Duration;
    let mut runtime = PhysicsRuntime2d::new(
        StepConfig2d {
            gravity: [0.0; 2],
            ..StepConfig2d::default()
        },
        PresentationScale2d::default(),
        3,
    )
    .unwrap();
    let wall = runtime
        .create_body(BodyDesc2d {
            pose: pose([0.0; 2]),
            mode: BodyMode2d::Static,
        })
        .unwrap();
    let ball = runtime
        .create_body(BodyDesc2d {
            pose: pose([-2.0, 0.0]),
            mode: dynamic(1.0, [0.0; 2]),
        })
        .unwrap();
    for (id, shape) in [(wall, rect(0.05, 4.0)), (ball, disk(0.25))] {
        let mut desc = ColliderDesc2d::new(shape);
        desc.material.restitution = 1.0;
        runtime.attach_collider(id, desc).unwrap();
    }
    runtime.set_body_ccd(ball, true).unwrap();
    runtime.set_detailed_contact_tracking(true);
    let mut callbacks = 0;
    let report = runtime
        .update(Duration::from_millis(50), false, |inputs| {
            callbacks += 1;
            if inputs.completed_ticks() == 0 {
                inputs.apply_impulse(ball, [240.0, 0.0])?;
            }
            Ok(())
        })
        .unwrap();
    assert!(report.failure.is_none());
    assert_eq!(callbacks, 3);
    assert_eq!(report.ccd_impact_batches, 3);
    assert_eq!(
        runtime
            .ccd_impact_batches()
            .map(|batch| (batch.tick, batch.impacts.len()))
            .collect::<Vec<_>>(),
        [(1, 1), (2, 0), (3, 0)]
    );
    assert!(
        runtime
            .detailed_contact_batches()
            .all(|batch| batch.contacts.is_empty())
    );
    near(
        runtime.physics().body(ball).unwrap().pose.position[0],
        -10.6,
        1e-12,
    );
}

#[test]
fn two_grazing_pegs_consume_the_correct_remaining_time_without_energy_gain() {
    let mut w = world(60);
    let a = body(
        &mut w,
        [-1.5, 0.19],
        disk(0.09),
        dynamic(1.0, [360.0, 0.0]),
        1.0,
    );
    let b = body(&mut w, [0.0; 2], disk(0.11), BodyMode2d::Static, 1.0);
    let reach: f64 = 0.20;
    let first_x = -(reach.powi(2) - 0.19_f64.powi(2)).sqrt();
    let [nx, ny] = [-first_x / reach, -0.19 / reach];
    let reflected = Vec2::new(1.0 - 2.0 * nx * nx, -2.0 * nx * ny);
    let first = Vec2::new(first_x, 0.19);
    let second_center = first + reflected * 2.0 + reflected.perp() * 0.193;
    let c = body(
        &mut w,
        second_center.into(),
        disk(0.11),
        BodyMode2d::Static,
        1.0,
    );
    w.set_body_ccd(a, true).unwrap();
    w.step().unwrap();
    assert_eq!(
        impacts(&w).iter().map(|h| h.bodies).collect::<Vec<_>>(),
        [[a, b], [a, c]]
    );
    let distance = 1.5 + first_x + 2.0 - (reach.powi(2) - 0.193_f64.powi(2)).sqrt();
    near(impacts(&w)[1].fraction, distance / 6.0, 1e-12);
    near(
        Vec2::from(w.body(a).unwrap().velocity.linear).length(),
        360.0,
        1e-9,
    );
}

#[test]
fn excessive_kinematic_rebound_rolls_back_poses_and_velocities() {
    let mut w = world(30);
    let a = body(
        &mut w,
        [-1.0, 0.0],
        disk(0.005),
        dynamic(0.01, [10_000.0, 0.0]),
        1.0,
    );
    let b = body(
        &mut w,
        [1.0, 0.0],
        rect(0.005, 0.5),
        BodyMode2d::Kinematic {
            velocity: velocity([-10_000.0, 0.0]),
        },
        1.0,
    );
    w.set_body_ccd(a, true).unwrap();
    let before = [w.body(a).unwrap(), w.body(b).unwrap()];
    assert!(matches!(
        w.step(),
        Err(PhysicsError::SimulationNumerical(_))
    ));
    assert_eq!(w.completed_ticks(), 0);
    assert_eq!([w.body(a).unwrap(), w.body(b).unwrap()], before);
    assert_eq!(w.ccd_impact_batches().count(), 0);
}

#[test]
fn candidate_limit_and_publication_limit_use_explicit_rejection() {
    let mut w = world(60);
    wall(&mut w, 0.0);
    let a = body(
        &mut w,
        [-2.0, 0.0],
        disk(0.15),
        dynamic(1.0, [240.0, 0.0]),
        1.0,
    );
    w.set_body_ccd(a, true).unwrap();
    w.detect_collisions().unwrap();
    let mut sweep = Sweeps::default();
    sweep.index_movers(&w.state).unwrap();
    sweep
        .prepare(&w.state, &[a.local], &[], 1.0 / 60.0)
        .unwrap();
    let mut stats = CcdStats {
        candidates: MAX_TESTS,
        ..CcdStats::default()
    };
    assert!(matches!(
        sweep.candidates(&w.state, &w.detection, &mut stats),
        Err(PhysicsError::SimulationLimit("CCD candidate pairs"))
    ));
    w.step().unwrap();
    let record = impacts(&w)[0];
    let mut history = Ccd::default();
    history.delivered.resize(MAX_IMPACTS, record);
    history.staged.push(record);
    assert!(matches!(
        history.prepare_publication(true),
        Err(PhysicsError::SimulationLimit("CCD delivered impacts"))
    ));
    assert_eq!(history.delivered.len(), MAX_IMPACTS);
}
