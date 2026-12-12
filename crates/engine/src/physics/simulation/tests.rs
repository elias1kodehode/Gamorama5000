use super::*;
use crate::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, Force2d, MassProperties2d,
    Material2d, Shape2d,
};

fn body(world: &mut PhysicsWorld2d, position: [f64; 2], mode: BodyMode2d) -> BodyId {
    world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.0,
            },
            mode,
        })
        .unwrap()
}

fn dynamic(mass: f64, velocity: Velocity2d) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity,
        mass: MassProperties2d {
            mass,
            bare_inertia: 2.0,
        },
    }
}

fn near(value: f64, expected: f64) {
    assert!(
        (value - expected).abs() <= 2e-10 * expected.abs().max(1.0),
        "{value} != {expected}"
    );
}

fn attach(
    world: &mut PhysicsWorld2d,
    body: BodyId,
    shape: Shape2d,
    restitution: f64,
    friction: f64,
) -> ColliderId {
    let mut desc = ColliderDesc2d::new(shape);
    desc.material = Material2d {
        restitution,
        friction,
    };
    world.attach_collider(body, desc).unwrap()
}

const DISK: Shape2d = Shape2d::Circle { radius: 0.5 };

fn resting_disk(
    world: &mut PhysicsWorld2d,
    floor_mode: BodyMode2d,
) -> (BodyId, ColliderId, BodyId, ColliderId) {
    let floor = body(world, [0.0, -0.5], floor_mode);
    let disk = body(world, [0.0, 0.499], dynamic(1.0, Velocity2d::default()));
    let floor_collider = attach(
        world,
        floor,
        Shape2d::Box {
            half_extents: [15.0, 0.5],
        },
        0.0,
        0.6,
    );
    let disk_collider = attach(world, disk, DISK, 0.0, 0.6);
    (floor, floor_collider, disk, disk_collider)
}

#[test]
fn live_solver_edits_validate_atomically_and_clear_only_impulse_history() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (_, _, disk, collider) = resting_disk(&mut world, BodyMode2d::Static);
    world.set_contact_tracking(true);
    world.step().unwrap();
    assert_eq!(world.step().unwrap().cache_hits, 1);
    let config = world.step_config();
    let pose = world.body(disk).unwrap().pose;
    assert!(world.set_solver_iterations(0, 2).is_err());
    assert!(world.set_solver_iterations(4, 4).is_err());
    assert_eq!(world.step_config(), config);
    assert_eq!(world.body(disk).unwrap().pose, pose);
    world
        .set_solver_iterations(config.velocity_iterations, config.position_iterations)
        .unwrap();
    assert_eq!(world.step().unwrap().cache_hits, 1);
    world.set_solver_iterations(4, 1).unwrap();
    assert_eq!(world.step_config().frequency_hz, config.frequency_hz);
    assert_eq!(world.step_config().gravity, config.gravity);
    assert_eq!(world.step().unwrap().cache_hits, 0);
    assert!(world.contact_batches().next().unwrap().events.is_empty());
    assert_eq!(world.step().unwrap().cache_hits, 1);
    let bounds = world.collider_bounds(collider).unwrap();
    near(bounds.min[0], -0.5);
    world
        .teleport(
            disk,
            Pose2d {
                position: [4.0, 2.0],
                angle: 0.0,
            },
        )
        .unwrap();
    near(world.collider_bounds(collider).unwrap().min[0], 3.5);
    let foreign = PhysicsWorld2d::new().unwrap();
    assert!(matches!(
        foreign.collider_bounds(collider),
        Err(PhysicsError::ForeignWorld)
    ));
    world.destroy_body(disk).unwrap();
    assert!(matches!(
        world.collider_bounds(collider),
        Err(PhysicsError::StaleIdentity)
    ));
}

#[test]
fn diagnostic_detection_does_not_age_cache_and_teleport_and_velocity_edits_reject_it() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (floor, _, disk, _) = resting_disk(
        &mut world,
        BodyMode2d::Kinematic {
            velocity: Velocity2d::default(),
        },
    );
    assert_eq!(world.step().unwrap().cache_misses, 1);
    for _ in 0..3 {
        assert_eq!(world.detect_collisions().unwrap().contacts.len(), 1);
    }
    assert_eq!(world.completed_ticks(), 1);
    assert_eq!(world.step().unwrap().cache_hits, 1);
    let pose = world.body(disk).unwrap().pose;
    world.teleport(disk, pose).unwrap();
    assert_eq!(world.step().unwrap().cache_rejected, 1);
    let current = world.body(disk).unwrap().velocity;
    world.set_velocity(disk, current).unwrap();
    assert_eq!(world.step().unwrap().cache_hits, 1);
    world.set_velocity(disk, velocity(0.05, 0.0)).unwrap();
    assert_eq!(world.step().unwrap().cache_rejected, 1);
    world.set_velocity(floor, velocity(0.1, 0.0)).unwrap();
    assert_eq!(world.step().unwrap().cache_rejected, 1);
    assert_eq!(world.body(floor).unwrap().velocity, velocity(0.1, 0.0));
}

#[test]
fn a_new_restitution_target_rejects_an_otherwise_compatible_cache_entry() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (_, _, disk, collider) = resting_disk(&mut world, BodyMode2d::Static);
    let mut desc = world.collider(collider).unwrap().desc;
    desc.material.restitution = 0.8;
    world.edit_collider(collider, desc).unwrap();
    world.step().unwrap();
    assert_eq!(world.step().unwrap().cache_hits, 1);
    world
        .set_force(
            disk,
            Force2d {
                linear: [0.0, -120.0],
                torque: 0.0,
            },
        )
        .unwrap();
    let bounce = world.step().unwrap();
    assert_eq!((bounce.cache_hits, bounce.cache_rejected), (0, 1));
    near(
        world.body(disk).unwrap().velocity.linear[1],
        0.8 * (2.0 + 9.81 / 60.0),
    );
}

#[test]
fn mass_shape_policy_separation_and_slot_reuse_discard_stale_impulses() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (_, floor, disk, c) = resting_disk(&mut world, BodyMode2d::Static);
    assert_eq!(world.step().unwrap().cache_misses, 1);
    world
        .set_mass(
            disk,
            MassProperties2d {
                mass: 2.0,
                bare_inertia: 1.0,
            },
        )
        .unwrap();
    let mass = world.step().unwrap();
    assert_eq!((mass.cache_rejected, mass.cache_invalidated), (1, 1));
    let mut desc = world.collider(c).unwrap().desc;
    desc.shape = Shape2d::Circle { radius: 0.501 };
    world.edit_collider(c, desc).unwrap();
    assert_eq!(world.step().unwrap().cache_rejected, 1);
    desc.material.friction = 0.3;
    world.edit_collider(c, desc).unwrap();
    assert_eq!(world.step().unwrap().cache_rejected, 1);
    desc.sensor = true;
    world.edit_collider(c, desc).unwrap();
    let sensor = world.step().unwrap();
    assert_eq!(
        (
            sensor.detected.sensor_manifolds,
            sensor.prepared_points,
            sensor.cache_invalidated
        ),
        (1, 0, 1)
    );
    assert!(world.body(disk).unwrap().velocity.linear[1] < 0.0);
    desc.sensor = false;
    world.edit_collider(c, desc).unwrap();
    assert_eq!(world.step().unwrap().cache_misses, 1);

    let mut ground = world.collider(floor).unwrap().desc;
    let original = ground;
    ground.filter.mask = 0;
    world.edit_collider(floor, ground).unwrap();
    let filtered = world.step().unwrap();
    assert_eq!(
        (filtered.prepared_points, filtered.cache_invalidated),
        (0, 1)
    );
    world.edit_collider(floor, original).unwrap();
    assert_eq!(world.step().unwrap().cache_misses, 1);

    world
        .teleport(
            disk,
            Pose2d {
                position: [0.0, 3.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(world.step().unwrap().cache_invalidated, 1);
    world
        .teleport(
            disk,
            Pose2d {
                position: [0.0, 0.499],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(world.step().unwrap().cache_misses, 1);
    world.destroy_collider(c).unwrap();
    let replacement = world.attach_collider(disk, desc).unwrap();
    assert_ne!(replacement, c);
    let detached = world.step().unwrap();
    assert_eq!((detached.cache_misses, detached.cache_invalidated), (1, 1));
    world.destroy_body(disk).unwrap();
    let next = body(
        &mut world,
        [0.0, 0.499],
        dynamic(1.0, Velocity2d::default()),
    );
    let new_c = world.attach_collider(next, desc).unwrap();
    assert_ne!(new_c, replacement);
    assert_eq!(world.step().unwrap().cache_misses, 1);
    assert!(world.collider(replacement).is_err());
}

#[test]
fn limits_after_force_and_failures_in_position_clear_cache_and_restore_world() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (_, _, rest, _) = resting_disk(&mut world, BodyMode2d::Static);
    world.step().unwrap();
    assert!(world.simulation.cache.bytes().0 > 0);
    let stable = world.bodies().collect::<Vec<_>>();
    for (b, reason) in [
        (
            Budget {
                rows: 0,
                ..Budget::default()
            },
            "prepared contact rows",
        ),
        (
            Budget {
                operations: 0,
                ..Budget::default()
            },
            "counted solver work",
        ),
        (
            Budget {
                geometry: 0,
                ..Budget::default()
            },
            "position and cache geometry work",
        ),
    ] {
        let tick = world.completed_ticks();
        assert!(
            matches!(world.step_internal(false,b,false,false,None),Err(PhysicsError::SimulationLimit(s)) if s==reason)
        );
        assert_eq!(world.completed_ticks(), tick);
        assert_eq!(world.bodies().collect::<Vec<_>>(), stable);
        assert_eq!(world.simulation.cache.bytes().0, 0);
    }
    let next = world.step().unwrap();
    assert_eq!(next.cache_misses, 1);
    assert!(next.detected.initial_build);

    world.set_gravity([0.0; 2]).unwrap();
    let obstacle = body(&mut world, [99_999.55, 0.0], BodyMode2d::Static);
    attach(&mut world, obstacle, DISK, 0.0, 0.0);
    let edge = body(
        &mut world,
        [100_000.0, 0.0],
        dynamic(1.0, Velocity2d::default()),
    );
    let c = attach(&mut world, edge, DISK, 0.0, 0.0);
    world.set_velocity(rest, velocity(0.05, 0.0)).unwrap();
    let snapshot = world.bodies().collect::<Vec<_>>();
    let tick = world.completed_ticks();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical(
            "pose outside the admitted domain"
        ))
    ));
    assert_eq!(world.completed_ticks(), tick);
    assert_eq!(world.bodies().collect::<Vec<_>>(), snapshot);
    assert_eq!(world.collider(c).unwrap().body, edge);
    assert_eq!(world.simulation.cache.bytes().0, 0);
    world.destroy_body(obstacle).unwrap();
    assert_eq!(world.step().unwrap().tick, tick + 1);
}

#[test]
fn invalid_effective_mass_after_forces_restores_prior_velocities() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (_, _, disk, _) = resting_disk(&mut world, BodyMode2d::Static);
    let row = world.body_index(disk).unwrap();
    // Inject invalid internal inertia with a finite reciprocal so the
    // force kick completes before the tangent effective mass is rejected.
    world.bodies.get_mut(row).inertia = -1e-300;
    let snapshot = world.bodies().collect::<Vec<_>>();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical("effective inverse mass"))
    ));
    assert_eq!(world.bodies().collect::<Vec<_>>(), snapshot);
    assert_eq!(world.completed_ticks(), 0);
    world.bodies.get_mut(row).inertia = 0.125;
    assert_eq!(world.step().unwrap().tick, 1);
}

#[test]
fn reflected_velocity_outside_domain_rolls_back_after_real_impulses() {
    let mut world = collision_world();
    let ball = body(&mut world, [0.0; 2], dynamic(1.0, velocity(9999.0, 9999.0)));
    attach(&mut world, ball, DISK, 1.0, 0.0);
    let angle = 5.0 * std::f64::consts::PI / 8.0;
    let (s, c) = angle.sin_cos();
    let wall = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: [0.999 * c, 0.999 * s],
                angle,
            },
            mode: BodyMode2d::Static,
        })
        .unwrap();
    attach(
        &mut world,
        wall,
        Shape2d::Box {
            half_extents: [0.5, 4.0],
        },
        0.0,
        0.0,
    );
    let snapshot = world.bodies().collect::<Vec<_>>();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical(
            "velocity outside the admitted domain"
        ))
    ));
    assert_eq!(world.bodies().collect::<Vec<_>>(), snapshot);
    assert_eq!(world.completed_ticks(), 0);
    world.set_velocity(ball, Velocity2d::default()).unwrap();
    assert_eq!(world.step().unwrap().tick, 1);
}

fn collision_world() -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        position_iterations: 0,
        ..StepConfig2d::default()
    })
    .unwrap()
}

fn velocity(x: f64, y: f64) -> Velocity2d {
    Velocity2d {
        linear: [x, y],
        angular: 0.0,
    }
}

#[test]
fn head_on_with_both_masses_and_all_restitution_values() {
    for mass in [1.0, 3.0] {
        for e in [0.0, 0.5, 1.0] {
            let mut world = collision_world();
            let a = body(&mut world, [-0.5, 0.0], dynamic(1.0, velocity(2.0, 0.0)));
            let b = body(&mut world, [0.5, 0.0], dynamic(mass, velocity(-1.0, 0.0)));
            attach(&mut world, a, DISK, e, 0.0);
            attach(&mut world, b, DISK, 0.0, 0.0);
            let r = world.step().unwrap();
            assert_eq!((r.prepared_points, r.velocity_work), (1, 8));
            let v = world.body(a).unwrap().velocity;
            let u = world.body(b).unwrap().velocity;
            near(v.linear[0] + mass * u.linear[0], 2.0 - mass);
            near(u.linear[0] - v.linear[0], 3.0 * e);
            near(v.angular, 0.0);
            near(u.angular, 0.0);
            let energy = 0.5 * (v.linear[0] * v.linear[0] + mass * u.linear[0] * u.linear[0]);
            near(
                (2.0 + 0.5 * mass) - energy,
                0.5 * mass / (1.0 + mass) * 9.0 * (1.0 - e * e),
            );
        }
    }
}

#[test]
fn strict_restitution_threshold_and_prescribed_kinematic_response() {
    for incoming in [-1.0, 0.0, 0.99, 1.0, 1.01] {
        let mut world = collision_world();
        let a = body(
            &mut world,
            [-0.5, 0.0],
            dynamic(1.0, velocity(incoming, 0.0)),
        );
        let b = body(&mut world, [0.5, 0.0], BodyMode2d::Static);
        attach(&mut world, a, DISK, 1.0, 0.0);
        attach(&mut world, b, DISK, 0.0, 0.0);
        world.step().unwrap();
        near(
            world.body(a).unwrap().velocity.linear[0],
            if incoming <= 0.0 {
                incoming
            } else if incoming <= 1.0 {
                0.0
            } else {
                -incoming
            },
        );
    }
    let mut world = collision_world();
    let a = body(&mut world, [-0.5, 0.0], dynamic(1.0, Velocity2d::default()));
    let b = body(
        &mut world,
        [0.5, 0.0],
        BodyMode2d::Kinematic {
            velocity: velocity(-2.0, 0.0),
        },
    );
    attach(&mut world, a, DISK, 0.0, 0.0);
    attach(&mut world, b, DISK, 0.0, 0.0);
    world.step().unwrap();
    near(world.body(a).unwrap().velocity.linear[0], -2.0);
    assert_eq!(world.body(b).unwrap().velocity, velocity(-2.0, 0.0));
}

#[test]
fn off_center_elastic_impact_conserves_momentum_and_energy_without_position_correction() {
    let mut world = collision_world();
    let a = body(&mut world, [-0.5, 0.0], dynamic(2.0, velocity(3.0, 1.5)));
    let b = body(
        &mut world,
        [0.5, -0.25],
        dynamic(1.0, Velocity2d::default()),
    );
    attach(&mut world, a, DISK, 1.0, 0.0);
    attach(
        &mut world,
        b,
        Shape2d::Box {
            half_extents: [0.5; 2],
        },
        0.0,
        0.0,
    );
    assert_eq!(world.step().unwrap().prepared_points, 1);
    let [a, b] = [world.body(a).unwrap(), world.body(b).unwrap()];
    let impulse = 6.0 / (0.5 + 1.0 + 6.0 * 0.25 * 0.25);
    near(a.velocity.linear[0], 3.0 - 0.5 * impulse);
    near(b.velocity.linear[0], impulse);
    near(a.velocity.angular, 0.0);
    near(b.velocity.angular, -6.0 * 0.25 * impulse);
    near(a.velocity.linear[0] * 2.0 + b.velocity.linear[0], 6.0);
    near(a.velocity.linear[1] * 2.0 + b.velocity.linear[1], 3.0);
    let momentum = |body: crate::physics::BodyState2d| {
        let [x, y] = body.pose.position;
        let [vx, vy] = body.velocity.linear;
        body.mass.unwrap().mass * (x * vy - y * vx) + body.inertia * body.velocity.angular
    };
    near(momentum(a) + momentum(b), -1.5);
    let energy = |body: crate::physics::BodyState2d| {
        let [x, y] = body.velocity.linear;
        0.5 * (body.mass.unwrap().mass * (x * x + y * y)
            + body.inertia * body.velocity.angular * body.velocity.angular)
    };
    near(energy(a) + energy(b), 11.25);
}

#[test]
fn glancing_friction_clamps_accumulated_impulse() {
    let mut world = collision_world();
    let floor = body(&mut world, [0.0, -0.5], BodyMode2d::Static);
    let disk = body(&mut world, [0.0, 0.5], dynamic(1.0, velocity(5.0, -2.0)));
    attach(
        &mut world,
        floor,
        Shape2d::Box {
            half_extents: [5.0, 0.5],
        },
        0.0,
        0.5,
    );
    attach(&mut world, disk, DISK, 0.0, 0.5);
    world.step().unwrap();
    let result = world.body(disk).unwrap();
    near(result.velocity.linear[0], 4.0);
    near(result.velocity.linear[1], 0.0);
    near(result.velocity.angular, -4.0);
    let solved = world.simulation.constraints.rows[0].impulse;
    near(solved.normal, 2.0);
    near(solved.tangent.abs(), 0.5 * solved.normal);
}

#[test]
fn fixed_time_semi_implicit_forces_and_body_kinds() {
    let config = StepConfig2d {
        frequency_hz: 120,
        ..StepConfig2d::default()
    };
    let dt = config.interval_seconds();
    let mut world = PhysicsWorld2d::with_step_config(config).unwrap();
    let a = body(&mut world, [0.0; 2], dynamic(2.0, Velocity2d::default()));
    let kin = body(
        &mut world,
        [1.0, 2.0],
        BodyMode2d::Kinematic {
            velocity: Velocity2d {
                linear: [2.0, -3.0],
                angular: 20.0,
            },
        },
    );
    let fixed = body(&mut world, [7.0, -4.0], BodyMode2d::Static);
    let fixed_snapshot = world.body(fixed).unwrap();
    let force = Force2d {
        linear: [6.0, 0.0],
        torque: 8.0,
    };
    world.set_force(a, force).unwrap();
    for tick in 1..=60 {
        let result = world.step().unwrap();
        assert_eq!(result.tick, tick);
        assert_eq!(result.interval_seconds, dt);
        assert_eq!((result.bodies, result.colliders), (3, 0));
    }
    assert_eq!(world.completed_ticks(), 60);
    let a = world.body(a).unwrap();
    let b = world.body(kin).unwrap();
    let position_scale = dt * dt * (60.0 * 61.0 / 2.0);
    near(a.pose.position[0], 3.0 * position_scale);
    near(a.pose.position[1], -9.81 * position_scale);
    near(a.pose.angle, 4.0 * position_scale);
    near(a.velocity.linear[0], 1.5);
    near(a.velocity.linear[1], -4.905);
    near(a.velocity.angular, 2.0);
    assert_eq!(a.force, force);
    near(b.pose.position[0], 2.0);
    near(b.pose.position[1], 0.5);
    near(b.pose.angle, 10.0 % TAU);
    assert_eq!(world.body(fixed).unwrap(), fixed_snapshot);
}

#[test]
fn rejects_bad_settings_gravity_and_counter_exhaustion() {
    for config in [
        StepConfig2d {
            frequency_hz: 29,
            ..StepConfig2d::default()
        },
        StepConfig2d {
            frequency_hz: 241,
            ..StepConfig2d::default()
        },
        StepConfig2d {
            velocity_iterations: 0,
            ..StepConfig2d::default()
        },
        StepConfig2d {
            position_iterations: 4,
            ..StepConfig2d::default()
        },
        StepConfig2d {
            gravity: [f64::NAN, 0.0],
            ..StepConfig2d::default()
        },
    ] {
        assert!(PhysicsWorld2d::with_step_config(config).is_err());
    }
    let mut world = PhysicsWorld2d::new().unwrap();
    let old = world.step_config();
    assert!(world.set_gravity([f64::INFINITY, 0.0]).is_err());
    assert_eq!(world.step_config(), old);
    world.simulation.tick = u64::MAX;
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationTickExhausted)
    ));
    assert_eq!(world.completed_ticks(), u64::MAX);
}

#[test]
fn rolls_back_late_force_and_pose_errors_then_recovers() {
    let mut world = PhysicsWorld2d::new().unwrap();
    body(&mut world, [0.0; 2], dynamic(1.0, Velocity2d::default()));
    let bad = body(
        &mut world,
        [99_999.0, 7.0],
        dynamic(1.0, Velocity2d::default()),
    );
    let excessive = Force2d {
        linear: [1e8, 0.0],
        torque: 0.0,
    };
    world.set_force(bad, excessive).unwrap();
    let snapshot = world.bodies().collect::<Vec<_>>();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical(
            "velocity outside the admitted domain"
        ))
    ));
    assert_eq!(world.bodies().collect::<Vec<_>>(), snapshot);
    assert_eq!(world.completed_ticks(), 0);

    world.set_force(bad, Force2d::default()).unwrap();
    world
        .set_velocity(
            bad,
            Velocity2d {
                linear: [90.0, 0.0],
                angular: 0.0,
            },
        )
        .unwrap();
    let snapshot = world.bodies().collect::<Vec<_>>();
    assert!(matches!(
        world.step(),
        Err(PhysicsError::SimulationNumerical(
            "pose outside the admitted domain"
        ))
    ));
    assert_eq!(world.bodies().collect::<Vec<_>>(), snapshot);
    assert_eq!(world.completed_ticks(), 0);
    world.set_velocity(bad, Velocity2d::default()).unwrap();
    assert_eq!(world.step().unwrap().tick, 1);
}
