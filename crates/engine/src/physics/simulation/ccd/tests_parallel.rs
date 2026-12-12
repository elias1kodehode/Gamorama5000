use super::*;
use crate::physics::ccd::{CcdAdvancement2d, CcdImpact2d};
use crate::physics::{
    BodyDesc2d, BodyKind, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsWorld2d, Pose2d,
    Shape2d, StepConfig2d, Velocity2d,
};

fn body(
    world: &mut PhysicsWorld2d,
    at: [f64; 2],
    angle: f64,
    mode: BodyMode2d,
    shape: Shape2d,
    ccd: bool,
) -> crate::physics::BodyId {
    let body = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: at,
                angle,
            },
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.material.restitution = 0.8;
    desc.material.friction = 0.0;
    world.attach_collider(body, desc).unwrap();
    if ccd {
        world.set_body_ccd(body, true).unwrap();
    }
    body
}

fn rotor_scene(mode: CcdAdvancement2d, groups: u32, tangent: bool) -> PhysicsWorld2d {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..Default::default()
    })
    .unwrap();
    let mut ccd = world.ccd_config();
    ccd.advancement = mode;
    world.set_ccd_config(ccd).unwrap();
    world.set_detailed_contact_tracking(true);
    for row in 0..groups {
        let x = f64::from(row) * 8.0;
        body(
            &mut world,
            [x, 0.0],
            if tangent || mode == CcdAdvancement2d::Global {
                0.0
            } else {
                f64::from(row % 17) * 0.002
            },
            BodyMode2d::Kinematic {
                velocity: Velocity2d {
                    linear: [0.0; 2],
                    angular: if tangent { 75.0 } else { 260.0 },
                },
            },
            Shape2d::Box {
                half_extents: [1.8, 0.03],
            },
            false,
        );
        for i in 0..if tangent { 2 } else { 6 } {
            let angle = 0.60 + f64::from(i) * 0.29;
            let radius = if tangent {
                1.8_f64.hypot(0.03) + 0.075
            } else {
                1.15 + f64::from(i % 2) * 0.28
            };
            body(
                &mut world,
                [x + radius * angle.cos(), radius * angle.sin()],
                0.0,
                BodyMode2d::Dynamic {
                    velocity: Velocity2d::default(),
                    mass: MassProperties2d {
                        mass: 1.0,
                        bare_inertia: 1.0,
                    },
                },
                Shape2d::Circle { radius: 0.075 },
                true,
            );
        }
    }
    if !tangent {
        let visitor = body(
            &mut world,
            [-4.0, -4.0],
            0.0,
            BodyMode2d::Kinematic {
                velocity: Velocity2d {
                    linear: [70.0, 0.0],
                    angular: 0.0,
                },
            },
            Shape2d::Circle { radius: 0.1 },
            false,
        );
        let gate = body(
            &mut world,
            [-3.4, -4.0],
            0.0,
            BodyMode2d::Static,
            Shape2d::Box {
                half_extents: [0.07, 0.7],
            },
            false,
        );
        let gate = world.body(gate).unwrap().collider.unwrap();
        let mut desc = world.collider(gate).unwrap().desc;
        desc.sensor = true;
        world.edit_collider(gate, desc).unwrap();
        world.set_sensor_continuous(gate, true).unwrap();
        assert_eq!(world.body(visitor).unwrap().kind, BodyKind::Kinematic);
    }
    world
}

fn observe(world: &PhysicsWorld2d) -> Vec<u64> {
    let mut records = vec![world.completed_ticks()];
    for (_, b) in world.bodies() {
        records.extend(
            b.pose
                .position
                .into_iter()
                .chain([b.pose.angle])
                .chain(b.velocity.linear)
                .chain([b.velocity.angular])
                .map(f64::to_bits),
        );
    }
    for CcdImpact2d {
        fraction,
        sequence,
        manifold,
        ..
    } in world.ccd_impact_batches().flat_map(|b| b.impacts)
    {
        records.push(fraction.to_bits());
        records.push(*sequence as u64);
        records.push(u64::from(manifold.pair.a.local.slot()));
        records.push(u64::from(manifold.pair.b.local.slot()));
        records.extend(manifold.normal.map(f64::to_bits));
        for point in manifold.points() {
            records.extend(point.witness_a.map(f64::to_bits));
            records.extend(point.witness_b.map(f64::to_bits));
        }
    }
    for event in world
        .sensor_observation_batches()
        .flat_map(|b| b.observations)
    {
        records.push(event.fraction.to_bits());
        records.push(event.transition as u64);
    }
    records
}

#[test]
fn worker_counts_and_reordered_completion_preserve_witnesses_and_counters() {
    for mode in [CcdAdvancement2d::Global, CcdAdvancement2d::CausalGroups] {
        let image = rotor_scene(mode, 16, false).capture_snapshot().unwrap();
        let mut serial = image.fork().unwrap().world;
        let report = serial.step().unwrap();
        assert!(report.ccd.impacts > 0 && report.sensors.transitions > 0);
        for count in [1, 2, 4, 8, 16, 24] {
            let mut pool = GeometryExecutor2d::new(count).unwrap();
            pool.disturb = true;
            let mut branch = image.fork().unwrap().world;
            let mut parallel = branch.step_with_geometry(&mut pool).unwrap();
            assert_eq!(observe(&branch), observe(&serial));
            assert_eq!(parallel.sensors, report.sensors);
            if count > 1 {
                assert!(parallel.ccd.parallel.tasks > 0);
                assert!(parallel.ccd.parallel.worker_samples <= MAX_WORKER_SAMPLES);
            }
            parallel.ccd.parallel = Default::default();
            assert_eq!(parallel.ccd, report.ccd);
        }
    }
}

#[test]
fn worker_failure_rolls_back_and_leaves_executor_available() {
    let mut candidate = rotor_scene(CcdAdvancement2d::CausalGroups, 16, false);
    let before = observe(&candidate);
    let mut pool = GeometryExecutor2d::new(4).unwrap();
    pool.fail_next = true;
    assert!(matches!(
        candidate.step_with_geometry(&mut pool),
        Err(PhysicsError::GeometryWorkerFailed)
    ));
    assert_eq!(observe(&candidate), before);
    assert_eq!(candidate.ccd_impact_batches().count(), 0);
    assert_eq!(candidate.sensor_observation_batches().count(), 0);
    assert!(candidate.failed_ccd_work().unwrap().parallel.worker_batches > 0);
    let mut fresh = rotor_scene(CcdAdvancement2d::CausalGroups, 16, false);
    candidate.step_with_geometry(&mut pool).unwrap();
    fresh.step().unwrap();
    assert_eq!(observe(&candidate), observe(&fresh));
}

#[test]
fn unresolved_searches_keep_their_legacy_rejection_and_rollback() {
    let image = rotor_scene(CcdAdvancement2d::Global, 48, true)
        .capture_snapshot()
        .unwrap();
    let mut serial = image.fork().unwrap().world;
    let before = observe(&serial);
    let error = serial.step().unwrap_err().to_string();
    let samples = serial.failed_ccd_work().unwrap().angular_samples;
    for count in [2, 8, 24] {
        let mut candidate = image.fork().unwrap().world;
        let mut pool = GeometryExecutor2d::new(count).unwrap();
        assert_eq!(
            candidate
                .step_with_geometry(&mut pool)
                .unwrap_err()
                .to_string(),
            error
        );
        let work = candidate.failed_ccd_work().unwrap();
        assert_eq!(work.angular_samples, samples);
        assert!(work.parallel.tasks > 0);
        assert_eq!(observe(&candidate), before);
    }
}
