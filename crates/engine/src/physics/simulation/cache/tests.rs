use super::*;
use crate::physics::simulation::{Budget, apply_forces};
use crate::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, Force2d, MassProperties2d,
    PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
};

fn add_box(
    world: &mut PhysicsWorld2d,
    position: [f64; 2],
    half_extents: [f64; 2],
    mode: BodyMode2d,
) -> (BodyId, ColliderId) {
    let id = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.0,
            },
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(Shape2d::Box { half_extents });
    desc.material.restitution = 0.65;
    (id, world.attach_collider(id, desc).unwrap())
}

fn dynamic(angular: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 0.3,
        },
        velocity: Velocity2d {
            linear: [0.0; 2],
            angular,
        },
    }
}

fn config() -> StepConfig2d {
    StepConfig2d {
        frequency_hz: 30,
        gravity: [0.0, -15.0],
        ..StepConfig2d::default()
    }
}

fn prepared(world: &mut PhysicsWorld2d) -> Constraints {
    world.detection.run_for_step(&world.state, false).unwrap();
    let mut rows = Constraints::default();
    rows.prepare(
        &world.state,
        world.detection.contacts(),
        world.step_config(),
        world.restitution_combine(),
        Budget::default(),
    )
    .unwrap();
    rows
}

fn classify(world: &PhysicsWorld2d, rows: &mut Constraints, gravity: [f64; 2]) -> StepReport {
    let before: Vec<_> = world
        .state
        .bodies
        .iter()
        .map(|(_, b)| (b.pose, b.velocity))
        .collect();
    let mut report = StepReport::default();
    world.simulation.cache.match_previous(
        rows,
        &world.state.bodies,
        gravity.into(),
        world.step_config().interval_seconds(),
        &mut report,
    );
    assert!(
        world
            .state
            .bodies
            .iter()
            .map(|(_, b)| (b.pose, b.velocity))
            .eq(before)
    );
    report
}

fn set_post_force_velocity(world: &mut PhysicsWorld2d, id: BodyId, velocity: Velocity2d) {
    let index = world.state.bodies.index(id.local).unwrap();
    world.state.bodies.get_mut(index).velocity = velocity;
}

// Exact flat witnesses with a single marginal impact after the force phase.
// The cache entry is seeded so failure cases can vary one retained fact.
fn corner(
    closing: f64,
    side: f64,
    reversed: bool,
    support_mode: BodyMode2d,
) -> (PhysicsWorld2d, Constraints, usize) {
    let mut world = PhysicsWorld2d::with_step_config(config()).unwrap();
    let add_support =
        |w: &mut PhysicsWorld2d| add_box(w, [0.0, -0.5 * side], [4.0, 0.5], support_mode);
    if !reversed {
        add_support(&mut world);
    }
    let (moving, _) = add_box(&mut world, [0.0, 0.5 * side], [0.5, 0.5], dynamic(0.0));
    if reversed {
        add_support(&mut world);
    }
    let support_y = match support_mode {
        BodyMode2d::Kinematic { velocity } => velocity.linear[1],
        _ => 0.0,
    };
    set_post_force_velocity(
        &mut world,
        moving,
        Velocity2d {
            linear: [0.0, support_y - 0.75 * side],
            angular: 2.0 * (closing - 0.75) * side,
        },
    );
    let rows = prepared(&mut world);
    let [first, second] = &rows.rows[..] else {
        panic!("expected two prepared points")
    };
    let (impact, support) = if first.target > 0.0 {
        (0, second)
    } else {
        (1, first)
    };
    assert_eq!(support.target, 0.0);
    assert_eq!(rows.rows[impact].target, 0.65 * closing);
    let g = &rows.groups[0];
    world.simulation.cache.previous.push(Entry {
        key: Key {
            ids: g.ids,
            features: support.features,
        },
        stamps: g.stamps,
        anchors: support.anchors,
        normal: g.normal,
        impulse: Impulse {
            normal: 0.2,
            tangent: 0.0,
        },
        zero_restitution_target: true,
    });
    (world, rows, impact)
}

#[test]
fn support_restitution_threshold_and_endpoint_orientation() {
    for side in [-1.0, 1.0] {
        for reversed in [false, true] {
            for mode in [
                BodyMode2d::Static,
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [0.0, 0.25],
                        angular: 0.0,
                    },
                },
            ] {
                for (closing, suppressed) in [
                    (1.25, true),
                    (1.5, true),
                    (1.5_f64.next_up(), false),
                    (3.0, false),
                ] {
                    let (world, mut rows, hit) = corner(closing, side, reversed, mode);
                    let report = classify(&world, &mut rows, [0.0, -15.0 * side]);
                    assert_eq!(
                        rows.rows[hit].target,
                        if suppressed { 0.0 } else { closing * 0.65 }
                    );
                    assert_eq!((report.cache_hits, report.cache_misses), (1, 1));
                }
            }
        }
    }
}

#[test]
fn changing_restitution_rules_clears_support_and_the_new_rule_can_rebuild_it() {
    use crate::physics::RestitutionCombine2d::*;

    let (mut world, _, hit) = corner(1.25, 1.0, false, BodyMode2d::Static);
    world.set_restitution_combine(Maximum);
    let mut rows = prepared(&mut world);
    assert_eq!(classify(&world, &mut rows, config().gravity).cache_hits, 1);
    assert_eq!(rows.rows[hit].target, 0.0);

    let support = &world.simulation.cache.previous[0];
    let support = Entry {
        key: support.key,
        stamps: support.stamps,
        anchors: support.anchors,
        normal: support.normal,
        impulse: support.impulse,
        zero_restitution_target: support.zero_restitution_target,
    };
    world.set_restitution_combine(Multiply);
    let mut rows = prepared(&mut world);
    let expected = 1.25 * (0.65 * 0.65);
    assert_eq!(classify(&world, &mut rows, config().gravity).cache_hits, 0);
    assert_eq!(rows.rows[hit].target, expected);

    world.simulation.cache.previous.push(support);
    let mut rows = prepared(&mut world);
    assert_eq!(rows.rows[hit].target, expected);
    assert_eq!(classify(&world, &mut rows, config().gravity).cache_hits, 1);
    assert_eq!(rows.rows[hit].target, 0.0);
}

#[test]
fn support_restitution_requires_current_and_cached_non_bouncing_support() {
    for rejection in 0..9 {
        let (mut world, mut rows, hit) = corner(1.25, 1.0, false, BodyMode2d::Static);
        let current = &mut rows.rows[1 - hit];
        let previous = &mut world.simulation.cache.previous;
        let gravity = match rejection {
            0 => {
                previous.clear();
                config().gravity
            }
            1 => {
                previous[0].impulse.normal = 0.0;
                config().gravity
            }
            2 => {
                previous[0].zero_restitution_target = false;
                config().gravity
            }
            3 => {
                current.target = 0.1;
                config().gravity
            }
            4 => {
                previous[0].key.features[0] = ContactFeature::Circle;
                config().gravity
            }
            5 => {
                previous[0].anchors[0].x += 0.026;
                config().gravity
            }
            6 => {
                previous[0].normal = Vec2::new(0.0, -1.0);
                config().gravity
            }
            7 => [15.0, 0.0],
            8 => [0.0, 15.0],
            _ => unreachable!(),
        };
        classify(&world, &mut rows, gravity);
        assert_eq!(rows.rows[hit].target, 0.65 * 1.25, "rejection {rejection}");
    }
}

#[test]
fn support_restitution_single_point_and_equal_gravity_keep_targets() {
    let (world, mut rows, hit) = corner(1.25, 1.0, false, BodyMode2d::Static);
    rows.rows.swap(0, hit);
    rows.rows.truncate(1);
    rows.groups[0].len = 1;
    classify(&world, &mut rows, config().gravity);
    assert_eq!(rows.rows[0].target, 1.25 * 0.65);

    let (world, mut rows, hit) = corner(1.25, 1.0, false, dynamic(0.0));
    assert!(rows.groups[0].inverse.iter().all(|v| v.mass > 0.0));
    classify(&world, &mut rows, config().gravity);
    assert_eq!(rows.rows[hit].target, 1.25 * 0.65);
}

#[test]
fn support_restitution_uses_revision_stamps_after_actual_edits() {
    let (mut world, _, _) = corner(1.25, 1.0, false, BodyMode2d::Static);
    let body = world
        .state
        .bodies
        .iter()
        .find(|(_, b)| b.mass.is_some())
        .unwrap()
        .0;
    let id = BodyId {
        token: world.state.token,
        local: body,
    };
    let pose = world.body(id).unwrap().pose;
    world.teleport(id, pose).unwrap();
    let mut rows = prepared(&mut world);
    assert_eq!(
        classify(&world, &mut rows, config().gravity).cache_rejected,
        1
    );
    assert!(rows.rows.iter().any(|r| r.target == 1.25 * 0.65));

    let (mut world, _, _) = corner(1.25, 1.0, false, BodyMode2d::Static);
    let collider = ColliderId {
        token: world.state.token,
        local: world.state.colliders.iter().next().unwrap().0,
    };
    let mut desc = world.collider(collider).unwrap().desc;
    desc.material.friction = 0.2;
    world.edit_collider(collider, desc).unwrap();
    let mut rows = prepared(&mut world);
    assert_eq!(
        classify(&world, &mut rows, config().gravity).cache_rejected,
        1
    );
    assert!(rows.rows.iter().any(|r| r.target == 1.25 * 0.65));
}

#[test]
fn support_restitution_preserves_external_force_and_spin() {
    // Each motion produces a fast corner before gravity. Subtracting external
    // force or angular velocity as well would misclassify it.
    for (linear, angular, force) in [(-0.35, 1.2, -12.0), (-0.50, 1.4, 0.0)] {
        let (mut world, _, _) = corner(1.25, 1.0, false, BodyMode2d::Static);
        let local = world
            .state
            .bodies
            .iter()
            .find(|(_, b)| b.mass.is_some())
            .unwrap()
            .0;
        let id = BodyId {
            token: world.state.token,
            local,
        };
        set_post_force_velocity(
            &mut world,
            id,
            Velocity2d {
                linear: [0.0, linear],
                angular,
            },
        );
        world
            .set_force(
                id,
                Force2d {
                    linear: [0.0, force],
                    torque: 0.0,
                },
            )
            .unwrap();
        let dt = world.step_config().interval_seconds();
        for b in world.state.bodies.values_mut() {
            apply_forces(b, config().gravity, dt).unwrap();
        }
        let mut rows = prepared(&mut world);
        let targets: Vec<_> = rows.rows.iter().map(|r| r.target).collect();
        assert_eq!(targets.iter().filter(|&&value| value > 0.0).count(), 1);
        assert_eq!(classify(&world, &mut rows, config().gravity).cache_hits, 1);
        assert!(rows.rows.iter().map(|r| r.target).eq(targets));
    }
}

#[test]
fn support_restitution_failed_and_separated_steps_discard_support() {
    let (mut world, _, _) = corner(1.25, 1.0, false, BodyMode2d::Static);
    let id = BodyId {
        token: world.state.token,
        local: world
            .state
            .bodies
            .iter()
            .find(|(_, b)| b.mass.is_some())
            .unwrap()
            .0,
    };
    let before = world.body(id).unwrap();
    world
        .set_force(
            id,
            Force2d {
                linear: [1_000_000.0, 0.0],
                torque: 0.0,
            },
        )
        .unwrap();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical(
            "velocity outside the admitted domain"
        ))
    ));
    assert_eq!(world.body(id).unwrap().pose, before.pose);
    assert_eq!(world.body(id).unwrap().velocity, before.velocity);
    assert_eq!(world.completed_ticks(), 0);
    assert!(world.simulation.cache.previous.is_empty());
    world.set_force(id, Force2d::default()).unwrap();
    set_post_force_velocity(&mut world, id, Velocity2d::default());
    world.step().unwrap();
    assert!(!world.simulation.cache.previous.is_empty());
    world
        .teleport(
            id,
            Pose2d {
                position: [0.0, 3.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(world.step().unwrap().prepared_points, 0);
    assert!(world.simulation.cache.previous.is_empty());
    world.teleport(id, before.pose).unwrap();
    set_post_force_velocity(&mut world, id, before.velocity);
    assert!(world.step().unwrap().cache_misses > 0);
    assert!(
        world
            .simulation
            .constraints
            .rows
            .iter()
            .any(|r| r.target > 0.0)
    );
}

#[test]
fn support_restitution_cannot_publish_a_draft_after_the_velocity_guard_fails() {
    let (mut world, _, _) = corner(1.25, 1.0, false, BodyMode2d::Static);
    // A separate elastic impact passes the force-phase velocity check but
    // exceeds the velocity domain after the solve and final cache refresh.
    let ball = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: [0.0, 40.0],
                angle: 0.0,
            },
            mode: BodyMode2d::Dynamic {
                mass: MassProperties2d {
                    mass: 1.0,
                    bare_inertia: 2.0,
                },
                velocity: Velocity2d {
                    linear: [9999.0, 9999.0],
                    angular: 0.0,
                },
            },
        })
        .unwrap();
    let mut disk = ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 });
    disk.material.restitution = 1.0;
    disk.material.friction = 0.0;
    world.attach_collider(ball, disk).unwrap();
    let angle = 5.0 * std::f64::consts::PI / 8.0;
    let (sin, cos) = angle.sin_cos();
    let wall = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: [0.999 * cos, 40.0 + 0.999 * sin],
                angle,
            },
            mode: BodyMode2d::Static,
        })
        .unwrap();
    let mut wall_box = ColliderDesc2d::new(Shape2d::Box {
        half_extents: [0.5, 4.0],
    });
    wall_box.material.friction = 0.0;
    world.attach_collider(wall, wall_box).unwrap();
    world.set_contact_tracking(true);
    let before: Vec<_> = world.bodies().collect();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical(
            "velocity outside the admitted domain"
        ))
    ));
    assert!(world.bodies().eq(before));
    assert_eq!(world.completed_ticks(), 0);
    assert!(world.contact_batches().next().is_none());
    assert!(world.simulation.cache.previous.is_empty());
    assert!(world.simulation.cache.next.is_empty());
}

#[test]
fn support_restitution_charges_a_pair_in_the_solver_budget() {
    let (mut world, _, _) = corner(1.25, 1.0, false, BodyMode2d::Static);
    // Two rows × (8 sweeps + 3 cache visits), six position visits and
    // one classification visit require 29 counted operations.
    let budget = Budget {
        operations: 28,
        ..Budget::default()
    };
    assert!(matches!(
        world.step_internal(false, budget, false, false, None),
        Err(PhysicsError::SimulationLimit("counted solver work"))
    ));
    assert_eq!(world.completed_ticks(), 0);
    let budget = Budget {
        operations: 29,
        ..Budget::default()
    };
    assert_eq!(
        world
            .step_internal(false, budget, false, false, None)
            .unwrap()
            .0
            .tick,
        1
    );
}

#[test]
fn support_restitution_replays_tick_154_and_respects_warm_start_setting() {
    let startup = |warm_start| {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            gravity: [0.0, -9.81],
            warm_start,
            ..config()
        })
        .unwrap();
        add_box(&mut world, [10.0, -13.6], [9.6, 0.30], BodyMode2d::Static);
        add_box(&mut world, [10.0, -9.5], [0.55, 0.45], dynamic(2.25));
        let (_, second) = add_box(&mut world, [14.0, -9.0], [0.65, 0.40], dynamic(-1.9));
        (world, second)
    };
    let (mut world, second) = startup(true);
    for _ in 0..153 {
        world.step().unwrap();
    }
    let gravity = world.step_config().gravity;
    let dt = world.step_config().interval_seconds();
    let old: Vec<_> = world.state.bodies.iter().map(|(_, b)| b.velocity).collect();
    for b in world.state.bodies.values_mut() {
        apply_forces(b, gravity, dt).unwrap();
    }
    let mut rows = prepared(&mut world);
    let group = rows
        .groups
        .iter()
        .find(|g| g.ids.contains(&second.local))
        .unwrap();
    assert_eq!(group.len, 2);
    let impact = group.first + 1;
    assert!((rows.rows[impact].target - 0.8153804430777046).abs() < 1e-13);
    classify(&world, &mut rows, gravity);
    assert_eq!(rows.rows[impact].target, 0.0);
    for (b, velocity) in world.state.bodies.values_mut().zip(old) {
        b.velocity = velocity;
    }
    assert_eq!(world.step().unwrap().tick, 154);
    assert_eq!(world.simulation.constraints.rows[impact].target, 0.0);

    let (mut cold, _, hit) = corner(1.25, 1.0, false, BodyMode2d::Static);
    cold.simulation.config.warm_start = false;
    let report = cold.step().unwrap();
    assert_eq!((report.cache_hits, report.cache_misses), (0, 0));
    assert!(cold.simulation.constraints.rows[hit].target > 0.0);
}
