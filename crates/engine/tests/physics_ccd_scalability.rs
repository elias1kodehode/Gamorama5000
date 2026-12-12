use gamorama5000_engine::physics::ccd::CcdAdvancement2d;

#[test]
fn global_traversal_fence_rolls_back_independent_work() {
    let mut world = world();
    const LANES: usize = 257;
    let dt = world.step_config().interval_seconds();
    add(
        &mut world,
        [0.0, 85.0],
        [0.0; 2],
        BodyKind::Static,
        wall(90.0),
        false,
    );
    for lane in 0..LANES {
        let arrival = (lane + 1) as f64 * dt / (LANES + 1) as f64;
        let body = add(
            &mut world,
            [-0.15 - 30.0 * arrival, lane as f64 * 0.67],
            [30.0, 0.0],
            BodyKind::Dynamic,
            BALL,
            false,
        );
        world.set_body_ccd(body, true).unwrap();
    }
    config(&mut world, CcdAdvancement2d::CausalGroups, 1);
    let saved = world.bodies().collect::<Vec<_>>();
    let result = world.step();
    assert!(
        matches!(
            result,
            Err(PhysicsError::SimulationLimit("CCD tree traversal"))
        ),
        "{result:?}, {:?}",
        world.failed_ccd_work()
    );
    let work = world.failed_ccd_work().unwrap();
    assert!(work.advances > 16 && work.advances < 256);
    assert_eq!(work.impacts, work.advances);
    assert_eq!(world.completed_ticks(), 0);
    assert_eq!(world.bodies().collect::<Vec<_>>(), saved);
    assert_eq!(world.ccd_impact_batches().count(), 0);
    let image = world.capture_snapshot().unwrap();
    assert!(image.fork().unwrap().world.failed_ccd_work().is_none());
}

#[test]
fn a_touching_network_joins_the_budget_group_at_the_accepted_impact() {
    let mut world = world();
    let shot = add(
        &mut world,
        [-0.58, 0.0],
        [28.0, 0.0],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    add(
        &mut world,
        [0.0, 0.0],
        [0.0; 2],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    add(
        &mut world,
        [0.20, 0.0],
        [0.0; 2],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    world.set_body_ccd(shot, true).unwrap();
    let reference = world.capture_snapshot().unwrap().fork().unwrap().world;
    let mut reference = reference;
    config(&mut world, CcdAdvancement2d::CausalGroups, 16);
    let solved = world.step().unwrap();
    assert_eq!(solved.ccd.largest_causal_group, 3);
    assert!(solved.ccd.island_checks >= 1);
    reference.step().unwrap();
    for ((_, a), (_, b)) in world.bodies().zip(reference.bodies()) {
        assert_eq!((a.pose, a.velocity), (b.pose, b.velocity));
    }
}

#[test]
fn an_angular_prefix_exclusion_matches_the_complete_search_and_preserves_witnesses() {
    let mut w = world();
    for offset in [0.0, 8.0] {
        let rotor = add(
            &mut w,
            [offset, 0.0],
            [0.0; 2],
            BodyKind::Kinematic,
            Shape2d::Box {
                half_extents: [1.8, 0.03],
            },
            false,
        );
        w.set_velocity(
            rotor,
            Velocity2d {
                linear: [0.0; 2],
                angular: 260.0,
            },
        )
        .unwrap();
        for i in 0..8 {
            let (sin, cos) = (0.6 + f64::from(i) * 0.29).sin_cos();
            let radius = 1.15 + f64::from(i % 2) * 0.28;
            let ball = add(
                &mut w,
                [offset + cos * radius, sin * radius],
                [0.0; 2],
                BodyKind::Dynamic,
                Shape2d::Circle { radius: 0.075 },
                false,
            );
            let collider = w.body(ball).unwrap().collider.unwrap();
            let mut desc = w.collider(collider).unwrap().desc;
            desc.material.restitution = 0.8;
            w.edit_collider(collider, desc).unwrap();
            w.set_body_ccd(ball, true).unwrap();
        }
        let collider = w.body(rotor).unwrap().collider.unwrap();
        let mut desc = w.collider(collider).unwrap().desc;
        desc.material.restitution = 0.8;
        w.edit_collider(collider, desc).unwrap();
    }
    let mut reference = w.fork().unwrap().world;
    let control = reference.step().unwrap();
    config(&mut w, CcdAdvancement2d::CausalGroups, 16);
    let optimized = w.step().unwrap();
    assert!(optimized.ccd.angular_prefix_exclusions > 0);
    assert!(optimized.ccd.angular_samples < control.ccd.angular_samples);
    for ((_, a), (_, b)) in w.bodies().zip(reference.bodies()) {
        assert_eq!((a.pose, a.velocity), (b.pose, b.velocity));
    }
    let impacts = |world: &PhysicsWorld2d| {
        world
            .ccd_impact_batches()
            .flat_map(|b| b.impacts)
            .map(|e| {
                (
                    e.sequence,
                    e.fraction.to_bits(),
                    e.poses,
                    e.point_motion().to_vec(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(impacts(&w), impacts(&reference));
}

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, SensorTransition2d, Shape2d, StepConfig2d, Velocity2d,
};

fn world() -> PhysicsWorld2d {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
    .unwrap();
    world.set_detailed_contact_tracking(true);
    world
}

fn config(world: &mut PhysicsWorld2d, mode: CcdAdvancement2d, maximum: u8) {
    let mut config = world.ccd_config();
    config.advancement = mode;
    config.max_advances = maximum;
    world.set_ccd_config(config).unwrap();
}

fn add(
    world: &mut PhysicsWorld2d,
    position: [f64; 2],
    velocity: [f64; 2],
    kind: BodyKind,
    shape: Shape2d,
    sensor: bool,
) -> BodyId {
    let velocity = Velocity2d {
        linear: velocity,
        angular: 0.0,
    };
    let mode = match kind {
        BodyKind::Static => BodyMode2d::Static,
        BodyKind::Kinematic => BodyMode2d::Kinematic { velocity },
        BodyKind::Dynamic => BodyMode2d::Dynamic {
            velocity,
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        },
    };
    let body = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.0,
            },
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.material.restitution = 1.0;
    desc.material.friction = 0.0;
    desc.sensor = sensor;
    let collider = world.attach_collider(body, desc).unwrap();
    if sensor {
        world.set_sensor_continuous(collider, true).unwrap();
    }
    body
}

const BALL: Shape2d = Shape2d::Circle { radius: 0.1 };

fn wall(half_height: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [0.05, half_height],
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-10, "{a} != {b}");
}

fn independent_lanes(shared: bool, moving: bool) {
    let mut source = world();
    const LANES: usize = 24;
    const SPEED: f64 = 36.0;
    let dt = source.step_config().interval_seconds();
    let drive = if moving { 1.0 } else { 0.0 };
    if shared {
        add(
            &mut source,
            [0.0, 0.0],
            [drive, 0.0],
            if moving {
                BodyKind::Kinematic
            } else {
                BodyKind::Static
            },
            wall(78.0),
            false,
        );
    }
    // An unrelated sensor crossing must survive all of the extra physical cuts.
    add(
        &mut source,
        [5.0, -10.0],
        [0.0; 2],
        BodyKind::Static,
        wall(0.8),
        true,
    );
    add(
        &mut source,
        [4.68, -10.0],
        [60.0, 0.0],
        BodyKind::Kinematic,
        BALL,
        false,
    );
    let mut shots = Vec::new();
    for i in 0..LANES {
        let y = i as f64 * 3.0;
        if !shared {
            add(
                &mut source,
                [0.0, y],
                [0.0; 2],
                BodyKind::Static,
                wall(0.6),
                false,
            );
        }
        let time = (i + 1) as f64 / (LANES + 1) as f64 * dt;
        let ball = add(
            &mut source,
            [-0.15 - (SPEED - drive) * time, y],
            [SPEED, 0.0],
            BodyKind::Dynamic,
            BALL,
            false,
        );
        source.set_body_ccd(ball, true).unwrap();
        shots.push(ball);
    }

    let image = source.capture_snapshot().unwrap();
    config(&mut source, CcdAdvancement2d::Global, 4);
    let saved = source.bodies().collect::<Vec<_>>();
    assert!(matches!(
        source.step(),
        Err(PhysicsError::SimulationLimit("CCD impact advances"))
    ));
    assert_eq!(source.bodies().collect::<Vec<_>>(), saved);
    assert_eq!(source.completed_ticks(), 0);
    assert_eq!(source.ccd_impact_batches().count(), 0);
    assert_eq!(source.sensor_observation_batches().count(), 0);

    let mut reference = image.fork().unwrap();
    config(&mut reference.world, CcdAdvancement2d::Global, 32);
    let expected = reference.world.step().unwrap();
    let mut candidate = image.fork().unwrap();
    config(&mut candidate.world, CcdAdvancement2d::CausalGroups, 4);
    let report = candidate.world.step().unwrap();
    assert_eq!(report.ccd.advances, LANES);
    assert_eq!(report.ccd.advances_after_global_budget, LANES - 4);
    assert_eq!(report.ccd.causal_groups, LANES);
    assert_eq!(report.ccd.largest_causal_group, 1);
    assert_eq!(report.ccd.peak_group_advances, 1);
    assert_eq!(report.ccd.angular_samples, expected.ccd.angular_samples);
    assert_eq!(report.sensors, expected.sensors);
    for (i, id) in shots.into_iter().enumerate() {
        let body = candidate
            .world
            .body(candidate.handles.body(id).unwrap())
            .unwrap();
        let reference = reference
            .world
            .body(reference.handles.body(id).unwrap())
            .unwrap();
        assert_eq!(body.pose, reference.pose);
        assert_eq!(body.velocity, reference.velocity);
        let time = (i + 1) as f64 / (LANES + 1) as f64 * dt;
        near(body.velocity.linear[0], 2.0 * drive - SPEED);
        near(
            body.pose.position[0],
            -0.15 + drive * time + (2.0 * drive - SPEED) * (dt - time),
        );
    }

    let impacts = |w: &PhysicsWorld2d| {
        w.ccd_impact_batches()
            .flat_map(|b| b.impacts)
            .map(|impact| {
                (
                    impact.sequence,
                    impact.fraction.to_bits(),
                    impact.poses,
                    impact.point_motion().to_vec(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(impacts(&candidate.world), impacts(&reference.world));
    for (i, (sequence, fraction, _, _)) in impacts(&candidate.world).into_iter().enumerate() {
        assert_eq!(sequence, i + 1);
        near(
            f64::from_bits(fraction),
            (i + 1) as f64 / (LANES + 1) as f64,
        );
    }
    let observations = |w: &PhysicsWorld2d| {
        w.sensor_observation_batches()
            .flat_map(|b| b.observations)
            .map(|e| (e.fraction.to_bits(), e.transition))
            .collect::<Vec<_>>()
    };
    let observed = observations(&candidate.world);
    assert_eq!(observed, observations(&reference.world));
    assert!(
        observed
            .iter()
            .any(|(_, kind)| *kind == SensorTransition2d::Enter)
    );
}

#[test]
fn staggered_independent_lanes_match_a_higher_global_budget() {
    independent_lanes(false, false);
}

#[test]
fn shared_static_and_prescribed_walls_do_not_join_dynamic_groups() {
    independent_lanes(true, false);
    independent_lanes(true, true);
}

#[test]
fn a_dynamic_bridge_carries_budget_history_into_its_new_contact_group() {
    let mut world = world();
    let a = add(
        &mut world,
        [-0.7, 0.0],
        [60.0, 0.0],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    let b = add(
        &mut world,
        [-0.35, 0.0],
        [0.0; 2],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    let c = add(
        &mut world,
        [0.0, 0.0],
        [0.0; 2],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    world.set_body_ccd(a, true).unwrap();
    config(&mut world, CcdAdvancement2d::CausalGroups, 1);
    let saved = world.bodies().collect::<Vec<_>>();
    for _ in 0..2 {
        assert!(matches!(
            world.step(),
            Err(PhysicsError::SimulationLimit("CCD causal path advances"))
        ));
        assert_eq!(world.completed_ticks(), 0);
        assert_eq!(world.bodies().collect::<Vec<_>>(), saved);
        assert_eq!(world.ccd_impact_batches().count(), 0);
        assert_eq!(world.detailed_contact_batches().count(), 0);
    }

    config(&mut world, CcdAdvancement2d::CausalGroups, 2);
    let image = world.capture_snapshot().unwrap();
    let report = world.step().unwrap();
    assert_eq!(report.ccd.advances, 2);
    assert_eq!(report.ccd.largest_causal_group, 2);
    assert_eq!(report.ccd.causal_unions, 2);
    near(world.body(a).unwrap().velocity.linear[0], 0.0);
    near(world.body(b).unwrap().velocity.linear[0], 0.0);
    near(world.body(c).unwrap().velocity.linear[0], 60.0);
    let mut fork = image.fork().unwrap();
    assert_eq!(fork.world.ccd_config(), world.ccd_config());
    assert_eq!(fork.world.step().unwrap().ccd, report.ccd);
    assert_eq!(
        fork.world.body(fork.handles.body(c).unwrap()).unwrap().pose,
        world.body(c).unwrap().pose
    );
}

#[test]
fn a_rebound_discovers_an_obstacle_outside_the_initial_sweep() {
    let mut world = world();
    for x in [-0.30, 0.30] {
        add(
            &mut world,
            [x, 0.0],
            [0.0; 2],
            BodyKind::Static,
            wall(1.0),
            false,
        );
    }
    let body = add(
        &mut world,
        [0.0; 2],
        [36.0, 0.0],
        BodyKind::Dynamic,
        BALL,
        false,
    );
    world.set_body_ccd(body, true).unwrap();
    config(&mut world, CcdAdvancement2d::CausalGroups, 2);
    let report = world.step().unwrap();
    assert_eq!(report.ccd.causal_groups, 2);
    assert_eq!(report.ccd.peak_group_advances, 2);
    let impacts = world.ccd_impact_batches().next().unwrap().impacts;
    near(impacts[0].fraction, 0.25);
    near(impacts[1].fraction, 0.75);
    near(world.body(body).unwrap().pose.position[0], 0.0);
    near(world.body(body).unwrap().velocity.linear[0], 36.0);
}
