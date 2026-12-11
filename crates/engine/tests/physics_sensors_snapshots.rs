use SensorTransition2d::{CoverageLost, Enter, Exit};
use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, ColliderId, Force2d, MassProperties2d,
    PhysicsError, PhysicsWorld2d, Pose2d, RestitutionCombine2d, SensorObservation2d,
    SensorOrigin2d, SensorTransition2d, Shape2d, StepConfig2d, Velocity2d,
};

fn world(hz: u32, gravity: [f64; 2]) -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: hz,
        gravity,
        velocity_iterations: 16,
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
    let body = w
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
    desc.material.restitution = 1.0;
    desc.material.friction = 0.0;
    let collider = w.attach_collider(body, desc).unwrap();
    (body, collider)
}

fn sensor(
    w: &mut PhysicsWorld2d,
    at: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
) -> (BodyId, ColliderId) {
    let (id, collider) = add(w, at, shape, mode, true);
    w.set_sensor_continuous(collider, true).unwrap();
    (id, collider)
}

fn observations(w: &PhysicsWorld2d) -> &[SensorObservation2d] {
    w.sensor_observation_batches().last().unwrap().observations
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 2e-10, "{a} differs from {b}");
}

#[test]
fn analytical_translation_matrix_and_tracking_without_physical_ccd() {
    for hz in [30, 60, 120, 240] {
        for sensor_shape in [disk(0.2), rect(0.2, 0.12)] {
            for probe_shape in [disk(0.15), rect(0.15, 0.22)] {
                for direction in [1.0, -1.0] {
                    for sensor_step in [0.0, -0.6] {
                        let mut w = world(hz, [0.0; 2]);
                        let rate = f64::from(hz);
                        let origin = 87_500.0;
                        let (_, zone) = sensor(
                            &mut w,
                            [origin, 2.0],
                            sensor_shape,
                            kinematic([sensor_step * direction * rate, 0.0], 0.0),
                        );
                        let (probe, _) = add(
                            &mut w,
                            [origin - 2.0 * direction, 2.0],
                            probe_shape,
                            dynamic([4.0 * direction * rate, 0.0], 0.0),
                            false,
                        );
                        w.set_contact_tracking(true);
                        let report = w.step().unwrap();
                        let entries = observations(&w);
                        assert_eq!(entries.len(), 2);
                        assert_eq!(entries[0].transition, Enter);
                        assert_eq!(entries[1].transition, Exit);
                        assert_eq!(entries[0].pair.a, zone);
                        assert_eq!(entries[0].sensors, [true, false]);
                        assert_eq!(report.sensors.active_pairs, 0);
                        assert_eq!(report.ccd.impacts, 0);
                        assert!(w.contact_batches().last().unwrap().events.is_empty());
                        near(entries[0].fraction, 1.65 / (4.0 - sensor_step));
                        near(entries[1].fraction, 2.35 / (4.0 - sensor_step));
                        near(
                            w.body(probe).unwrap().pose.position[0],
                            origin + 2.0 * direction,
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn lifecycle_persistence_tangency_edits_and_removed_handles() {
    let mut w = world(60, [0.0; 2]);
    let (_, zone) = sensor(&mut w, [0.0; 2], rect(0.5, 0.5), BodyMode2d::Static);
    let (probe, id) = add(&mut w, [0.0; 2], disk(0.25), dynamic([0.0; 2], 7.0), false);
    assert_eq!(w.step().unwrap().sensors.active_pairs, 1);
    assert!(observations(&w)[0].initial_overlap);
    assert_eq!(observations(&w)[0].fraction, 0.0);
    w.step().unwrap();
    assert!(observations(&w).is_empty());
    w.set_velocity(
        probe,
        Velocity2d {
            linear: [90.0, 0.0],
            angular: 7.0,
        },
    )
    .unwrap();
    w.step().unwrap();
    assert_eq!(observations(&w)[0].transition, Exit);
    near(observations(&w)[0].fraction, 0.5);

    // Sliding on a flat edge is boundary contact for the entire middle of the cast.
    w.teleport(
        probe,
        Pose2d {
            position: [-1.5, 0.75],
            angle: 0.0,
        },
    )
    .unwrap();
    w.set_velocity(
        probe,
        Velocity2d {
            linear: [180.0, 0.0],
            angular: 0.0,
        },
    )
    .unwrap();
    w.step().unwrap();
    assert!(observations(&w).is_empty());
    w.teleport(
        probe,
        Pose2d {
            position: [-1.5, 0.7499],
            angle: 0.0,
        },
    )
    .unwrap();
    w.step().unwrap();
    assert_eq!(
        observations(&w)
            .iter()
            .map(|e| e.transition)
            .collect::<Vec<_>>(),
        [Enter, Exit]
    );

    w.teleport(
        probe,
        Pose2d {
            position: [-1.5, 0.0],
            angle: 0.0,
        },
    )
    .unwrap();
    w.set_velocity(
        probe,
        Velocity2d {
            linear: [90.0, 0.0],
            angular: 0.0,
        },
    )
    .unwrap();
    w.step().unwrap();
    let entry = observations(&w)[0];
    assert_eq!(entry.transition, Enter);
    assert!(!entry.initial_overlap);
    near(entry.fraction, 0.5);
    w.set_sensor_continuous(zone, false).unwrap();
    w.step().unwrap();
    assert_eq!(observations(&w)[0].origin, SensorOrigin2d::Configuration);
    assert_eq!(observations(&w)[0].transition, Exit);
    w.set_sensor_continuous(zone, true).unwrap();
    w.teleport(probe, Pose2d::default()).unwrap();
    w.set_velocity(probe, Velocity2d::default()).unwrap();
    w.step().unwrap();
    let mut desc = w.collider(zone).unwrap().desc;
    desc.filter.mask = 0;
    w.edit_collider(zone, desc).unwrap();
    w.step().unwrap();
    assert_eq!(observations(&w)[0].origin, SensorOrigin2d::Configuration);
    desc.filter.mask = u16::MAX;
    w.edit_collider(zone, desc).unwrap();
    w.step().unwrap();
    w.destroy_body(probe).unwrap();
    w.step().unwrap();
    assert_eq!(observations(&w)[0].pair.b, id);
    assert_eq!(observations(&w)[0].transition, Exit);
    assert!(matches!(w.collider(id), Err(PhysicsError::StaleIdentity)));
}

#[test]
fn accepted_segments_stop_predicted_paths_and_emit_reentries() {
    let mut w = world(60, [0.0; 2]);
    let (_, left) = sensor(&mut w, [-1.0, 0.0], rect(0.05, 0.6), BodyMode2d::Static);
    let (_, right) = sensor(&mut w, [0.8, 0.0], rect(0.05, 0.6), BodyMode2d::Static);
    let (_, enclosing) = sensor(&mut w, [-1.4, 0.0], rect(1.95, 0.6), BodyMode2d::Static);
    add(&mut w, [0.0; 2], rect(0.05, 3.0), BodyMode2d::Static, false);
    let (probe, _) = add(
        &mut w,
        [-2.0, 0.0],
        disk(0.1),
        dynamic([240.0, 0.0], 0.0),
        false,
    );
    w.set_body_ccd(probe, true).unwrap();
    let snapshot = w.capture_snapshot().unwrap();
    let mut plain = snapshot.fork().unwrap();
    for zone in [left, right, enclosing] {
        plain
            .world
            .set_sensor_continuous(plain.handles.collider(zone).unwrap(), false)
            .unwrap();
    }
    let report = w.step().unwrap();
    let untracked = plain.world.step().unwrap();
    assert_eq!(report.ccd.impacts, 1);
    assert_eq!(report.ccd, untracked.ccd);
    let branch_probe = plain.handles.body(probe).unwrap();
    assert_eq!(
        w.body(probe).unwrap().pose,
        plain.world.body(branch_probe).unwrap().pose
    );
    assert_eq!(
        w.body(probe).unwrap().velocity,
        plain.world.body(branch_probe).unwrap().velocity
    );
    let all = observations(&w);
    assert!(
        !all.iter()
            .any(|entry| entry.pair.a == right || entry.pair.b == right)
    );
    let visits: Vec<_> = all.iter().filter(|e| e.pair.a == left).collect();
    assert_eq!(
        visits.iter().map(|e| e.transition).collect::<Vec<_>>(),
        [Enter, Exit, Enter, Exit]
    );
    for (event, expected) in visits.into_iter().zip([0.2125, 0.2875, 0.6375, 0.7125]) {
        near(event.fraction, expected);
    }
    let stay: Vec<_> = all.iter().filter(|e| e.pair.a == enclosing).collect();
    assert_eq!(stay.len(), 1);
    assert!(stay[0].initial_overlap);
    assert_eq!(report.sensors.active_pairs, 1);
}

#[test]
fn both_opted_sensors_share_one_pair_and_unsupported_rotation_is_explicit() {
    let mut w = world(60, [0.0; 2]);
    let (_, first) = sensor(&mut w, [0.0; 2], disk(0.2), BodyMode2d::Static);
    let (_, second) = sensor(
        &mut w,
        [-1.0, 0.0],
        disk(0.1),
        kinematic([120.0, 0.0], 40.0),
    );
    assert_eq!(w.step().unwrap().sensors.transitions, 2);
    let enter = observations(&w)[0];
    assert_eq!(enter.pair.a, first);
    assert_eq!(enter.pair.b, second);
    assert_eq!(enter.sensors, [true, true]);
    near(enter.fraction, 0.35);
    near(observations(&w)[1].fraction, 0.65);

    let mut w = world(60, [0.0; 2]);
    let mut legacy = w.continuous_sensor_config();
    legacy.max_angular_samples_per_tick = 0;
    w.set_continuous_sensor_config(legacy).unwrap();
    let (paddle, _) = sensor(&mut w, [0.0; 2], rect(1.8, 0.03), kinematic([0.0; 2], 0.0));
    add(&mut w, [1.2, 0.0], disk(0.1), dynamic([0.0; 2], 0.0), false);
    w.step().unwrap();
    w.set_velocity(
        paddle,
        Velocity2d {
            linear: [0.0; 2],
            angular: 120.0,
        },
    )
    .unwrap();
    assert_eq!(w.step().unwrap().sensors.unsupported_rotating_pairs, 1);
    assert_eq!(observations(&w)[0].transition, CoverageLost);
    assert_eq!(
        observations(&w)[0].origin,
        SensorOrigin2d::UnsupportedRotation
    );
    assert_eq!(observations(&w).len(), 1);
}

#[test]
fn sensor_budget_rejection_preserves_warm_start_and_observation_windows() {
    let mut w = world(60, [0.0, -9.81]);
    add(
        &mut w,
        [0.0, -0.5],
        rect(2.0, 0.5),
        BodyMode2d::Static,
        false,
    );
    let (box_body, _) = add(
        &mut w,
        [0.0, 0.5],
        rect(0.5, 0.5),
        dynamic([0.0; 2], 0.0),
        false,
    );
    sensor(&mut w, [0.0, 4.0], rect(0.1, 0.7), BodyMode2d::Static);
    w.set_detailed_contact_tracking(true);
    for _ in 0..10 {
        w.step().unwrap();
    }
    let (shot, _) = add(
        &mut w,
        [-2.0, 4.0],
        disk(0.1),
        dynamic([240.0, 0.0], 0.0),
        false,
    );
    let mut limit = w.continuous_sensor_config();
    limit.max_transitions_per_tick = 1;
    w.set_continuous_sensor_config(limit).unwrap();
    let snapshot = w.capture_snapshot().unwrap();
    for _ in 0..2 {
        assert!(matches!(
            w.step(),
            Err(PhysicsError::SimulationLimit("sensor transitions per tick"))
        ));
        assert_eq!(w.completed_ticks(), 10);
        assert_eq!(w.sensor_observation_batches().last().unwrap().tick, 10);
        assert_eq!(w.detailed_contact_batches().last().unwrap().tick, 10);
        assert_eq!(w.body(shot).unwrap().pose.position, [-2.0, 4.0]);
    }
    let mut fork = snapshot.fork().unwrap();
    limit.max_transitions_per_tick = 8;
    w.set_continuous_sensor_config(limit).unwrap();
    fork.world.set_continuous_sensor_config(limit).unwrap();
    let a = w.step().unwrap();
    let b = fork.world.step().unwrap();
    assert!(a.cache_hits > 0);
    assert_eq!(a.cache_hits, b.cache_hits);
    let copy = fork
        .world
        .body(fork.handles.body(box_body).unwrap())
        .unwrap();
    assert_eq!(w.body(box_body).unwrap().pose, copy.pose);
    assert_eq!(w.body(box_body).unwrap().velocity, copy.velocity);
    assert_eq!(
        observations(&w)
            .iter()
            .map(|e| e.fraction)
            .collect::<Vec<_>>(),
        observations(&fork.world)
            .iter()
            .map(|e| e.fraction)
            .collect::<Vec<_>>()
    );
}

#[test]
fn restore_keeps_active_contact_support_and_replays_identical_inputs() {
    let mut w = world(60, [0.0, -9.81]);
    let (floor, floor_shape) = add(
        &mut w,
        [0.0, -0.5],
        rect(2.0, 0.5),
        BodyMode2d::Static,
        false,
    );
    let mut ground = w.collider(floor_shape).unwrap().desc;
    ground.material.friction = 0.7;
    w.edit_collider(floor_shape, ground).unwrap();
    let stack: Vec<_> = (0..3)
        .map(|i| {
            let (body, collider) = add(
                &mut w,
                [0.0, 0.5 + f64::from(i)],
                rect(0.5, 0.5),
                dynamic([0.0; 2], 0.0),
                false,
            );
            let mut desc = w.collider(collider).unwrap().desc;
            desc.material.friction = 0.8;
            w.edit_collider(collider, desc).unwrap();
            body
        })
        .collect();
    w.set_contact_tracking(true);
    w.set_detailed_contact_tracking(true);
    let mut warm = 0;
    for _ in 0..30 {
        warm += w.step().unwrap().cache_hits;
    }
    assert!(warm > 0);
    let snapshot = w.capture_snapshot().unwrap();
    let input = |w: &mut PhysicsWorld2d, stack: &[BodyId], i| {
        if i == 2 {
            w.apply_impulse_at_point(stack[2], [0.8, 0.1], [0.0, 2.75])
                .unwrap();
        }
        if i == 25 {
            w.set_restitution_combine(RestitutionCombine2d::Average);
        }
        if i == 33 {
            w.set_force(
                stack[0],
                Force2d {
                    linear: [0.13, 0.0],
                    torque: 0.002,
                },
            )
            .unwrap();
        }
    };
    let run = |w: &mut PhysicsWorld2d, stack: &[BodyId]| {
        (0..60)
            .map(|i| {
                input(w, stack, i);
                let report = w.step().unwrap();
                let states: Vec<_> = stack
                    .iter()
                    .map(|&id| {
                        let b = w.body(id).unwrap();
                        (b.pose, b.velocity)
                    })
                    .collect();
                let details: Vec<_> = w
                    .detailed_contact_batches()
                    .last()
                    .unwrap()
                    .contacts
                    .iter()
                    .map(|c| (c.phase, c.manifold.normal, c.point_motion().to_vec()))
                    .collect();
                (report.cache_hits, report.cache_rejected, states, details)
            })
            .collect::<Vec<_>>()
    };
    let expected = run(&mut w, &stack);
    let mapping = w.restore_snapshot(&snapshot).unwrap();
    assert_eq!(w.completed_ticks(), 30);
    assert!(matches!(w.body(floor), Err(PhysicsError::ForeignWorld)));
    assert_eq!(
        w.collider(mapping.collider(floor_shape).unwrap())
            .unwrap()
            .body,
        mapping.body(floor).unwrap()
    );
    let remapped: Vec<_> = stack.iter().map(|&id| mapping.body(id).unwrap()).collect();
    assert_eq!(expected, run(&mut w, &remapped));
}

#[test]
fn branch_handles_are_isolated_through_slot_reuse_and_source_destruction() {
    let mut source = world(60, [0.0; 2]);
    let (base, collider) = add(
        &mut source,
        [1.0, 0.0],
        disk(0.25),
        dynamic([0.0; 2], 0.0),
        false,
    );
    let (removed, _) = add(&mut source, [0.0; 2], disk(0.3), BodyMode2d::Static, false);
    source.destroy_body(removed).unwrap();
    let snapshot = source.capture_snapshot().unwrap();
    let (later, _) = add(&mut source, [0.0; 2], disk(0.4), BodyMode2d::Static, false);
    let mut a = snapshot.fork().unwrap();
    let mut b = snapshot.fork().unwrap();
    assert!(matches!(
        a.handles.body(later),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        a.handles.body(removed),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        a.world.body(base),
        Err(PhysicsError::ForeignWorld)
    ));
    let (branch_later, _) = add(&mut b.world, [0.0; 2], disk(0.4), BodyMode2d::Static, false);
    assert!(matches!(
        source.body(branch_later),
        Err(PhysicsError::ForeignWorld)
    ));
    let a_base = a.handles.body(base).unwrap();
    let b_base = b.handles.body(base).unwrap();
    a.world.destroy_body(a_base).unwrap();
    assert!(b.world.body(b_base).is_ok());
    let mapped = b.handles.collider(collider).unwrap();
    let mut desc = b.world.collider(mapped).unwrap().desc;
    desc.shape = disk(0.6);
    b.world.edit_collider(mapped, desc).unwrap();
    let query = GeometryQuery2d::Point {
        position: [1.5, 0.0],
        mode: QueryMode2d::All,
    };
    assert_eq!(
        b.world
            .query_geometry(query, GeometryFilter2d::default())
            .unwrap()
            .hits
            .len(),
        1
    );
    assert!(
        source
            .query_geometry(query, GeometryFilter2d::default())
            .unwrap()
            .hits
            .is_empty()
    );
    drop(source);
    let branch_image = b.world.capture_snapshot().unwrap();
    drop(b);
    let mut deeper = branch_image.fork().unwrap();
    assert_eq!(
        deeper
            .world
            .collider(deeper.handles.collider(mapped).unwrap())
            .unwrap()
            .desc
            .shape,
        disk(0.6)
    );
    deeper.world.step().unwrap();
    assert_eq!(a.world.completed_ticks(), 0);
}

#[test]
fn hypothetical_launch_matches_live_physical_and_sensor_results() {
    let mut live = world(60, [0.0; 2]);
    sensor(
        &mut live,
        [-1.1, 0.35],
        rect(0.06, 0.65),
        BodyMode2d::Static,
    );
    add(&mut live, [0.0, 0.0], disk(0.25), BodyMode2d::Static, false);
    add(
        &mut live,
        [1.3, 0.0],
        rect(0.06, 1.25),
        BodyMode2d::Static,
        false,
    );
    add(
        &mut live,
        [0.0, 4.0],
        rect(1.7, 0.03),
        kinematic([0.15, 0.0], 75.0),
        false,
    );
    let (receiver, _) = add(
        &mut live,
        [0.9, 4.75],
        disk(0.10),
        dynamic([0.0; 2], 0.0),
        false,
    );
    live.set_body_ccd(receiver, true).unwrap();
    add(
        &mut live,
        [-1.0, -4.0],
        rect(0.4, 0.3),
        dynamic([0.25, 0.0], -0.2),
        false,
    );
    live.set_detailed_contact_tracking(true);
    let snapshot = live.capture_snapshot().unwrap();
    let launch = |w: &mut PhysicsWorld2d, velocity| {
        let (id, _) = add(w, [-2.1, 0.3], disk(0.15), dynamic(velocity, 0.0), false);
        w.set_body_ccd(id, true).unwrap();
        id
    };
    let simulate = |w: &mut PhysicsWorld2d, id| {
        (0..80)
            .map(|_| {
                w.step().unwrap();
                let state = w.body(id).unwrap();
                let hits = w
                    .ccd_impact_batches()
                    .last()
                    .unwrap()
                    .impacts
                    .iter()
                    .map(|hit| {
                        (
                            hit.fraction.to_bits(),
                            hit.rotational,
                            hit.poses,
                            hit.manifold.normal,
                            hit.point_motion().to_vec(),
                        )
                    })
                    .collect::<Vec<_>>();
                let events = observations(w)
                    .iter()
                    .map(|event| {
                        (
                            event.transition,
                            event.origin,
                            event.fraction.to_bits(),
                            event.initial_overlap,
                        )
                    })
                    .collect::<Vec<_>>();
                (state.pose, state.velocity, hits, events)
            })
            .collect::<Vec<_>>()
    };
    let mut future = snapshot.fork().unwrap();
    let id = launch(&mut future.world, [220.0, 0.0]);
    let projected = simulate(&mut future.world, id);
    assert!(projected.iter().any(|step| step.2.iter().any(|hit| hit.1)));
    assert!(projected.iter().any(|step| step.2.iter().any(|hit| !hit.1)));
    assert!(
        projected
            .iter()
            .any(|step| step.3.iter().any(|event| event.0 == Enter))
    );
    assert_eq!(live.completed_ticks(), 0);
    assert_eq!(live.body(receiver).unwrap().velocity, Velocity2d::default());
    let actual = launch(&mut live, [220.0, 0.0]);
    assert_eq!(projected, simulate(&mut live, actual));
    let mut divergent = snapshot.fork().unwrap();
    let changed = launch(&mut divergent.world, [220.0, 0.0]);
    divergent.world.apply_impulse(changed, [0.0, -7.0]).unwrap();
    assert_ne!(projected, simulate(&mut divergent.world, changed));
}

#[test]
fn runtime_batches_and_snapshot_boundary_preserve_committed_sensor_history() {
    use gamorama5000_engine::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};
    use std::time::Duration;
    let mut runtime = PhysicsRuntime2d::new(
        StepConfig2d {
            gravity: [0.0; 2],
            ..StepConfig2d::default()
        },
        PresentationScale2d::default(),
        4,
    )
    .unwrap();
    let zone = runtime
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: BodyMode2d::Static,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(disk(0.25));
    desc.sensor = true;
    let collider = runtime.attach_collider(zone, desc).unwrap();
    runtime.set_sensor_continuous(collider, true).unwrap();
    let body = runtime
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position: [-2.0, 0.0],
                angle: 0.0,
            },
            mode: dynamic([0.0; 2], 0.0),
        })
        .unwrap();
    runtime
        .attach_collider(body, ColliderDesc2d::new(disk(0.1)))
        .unwrap();
    let report = runtime
        .update(Duration::from_millis(50), false, |input| {
            if input.completed_ticks() == 0 {
                input.apply_impulse(body, [240.0, 0.0])?;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(report.sensor_observation_batches, 3);
    let image = runtime.physics().capture_snapshot().unwrap();
    let copy = image.fork().unwrap();
    let first = copy.world.sensor_observation_batches().next().unwrap();
    assert_eq!(first.observations.len(), 2);
    assert_eq!(
        first.observations[0].pair.a,
        copy.handles.collider(collider).unwrap()
    );
    assert_eq!(
        first.observations[0].bodies[1],
        copy.handles.body(body).unwrap()
    );
    assert_eq!(
        copy.world
            .body(copy.handles.body(body).unwrap())
            .unwrap()
            .velocity
            .linear,
        [240.0, 0.0]
    );
}

#[test]
fn restore_replaces_configuration_and_remaps_published_physical_impacts() {
    let mut origin = world(120, [0.0; 2]);
    origin.set_restitution_combine(RestitutionCombine2d::Multiply);
    let (_, gate) = sensor(&mut origin, [-0.6, 0.0], disk(0.24), BodyMode2d::Static);
    let (_, wall) = add(
        &mut origin,
        [0.0; 2],
        rect(0.04, 0.8),
        BodyMode2d::Static,
        false,
    );
    let (shot, fixture) = add(
        &mut origin,
        [-1.0, 0.0],
        disk(0.1),
        dynamic([180.0, 0.0], 0.0),
        false,
    );
    origin.set_body_ccd(shot, true).unwrap();
    assert_eq!(origin.step().unwrap().ccd.impacts, 1);
    let snapshot = origin.capture_snapshot().unwrap();
    let mut destination = world(30, [0.0, -1.0]);
    let (old, _) = add(
        &mut destination,
        [0.0; 2],
        disk(0.5),
        BodyMode2d::Static,
        false,
    );
    let map = destination.restore_snapshot(&snapshot).unwrap();
    assert_eq!(destination.step_config(), origin.step_config());
    assert_eq!(
        destination.restitution_combine(),
        RestitutionCombine2d::Multiply
    );
    assert_eq!(destination.completed_ticks(), 1);
    assert!(
        destination
            .sensor_continuous_enabled(map.collider(gate).unwrap())
            .unwrap()
    );
    assert!(
        destination
            .body_ccd_enabled(map.body(shot).unwrap())
            .unwrap()
    );
    let batch = destination.ccd_impact_batches().last().unwrap();
    let hit = batch.impacts[0];
    assert_eq!(hit.manifold.pair.a, map.collider(wall).unwrap());
    assert_eq!(hit.manifold.pair.b, map.collider(fixture).unwrap());
    assert_eq!(hit.bodies[1], map.body(shot).unwrap());
    assert!(matches!(
        destination.body(old),
        Err(PhysicsError::ForeignWorld)
    ));
    let empty = world(60, [0.0; 2]).capture_snapshot().unwrap();
    destination.restore_snapshot(&empty).unwrap();
    assert_eq!(
        (destination.body_count(), destination.completed_ticks()),
        (0, 0)
    );
    assert_eq!(destination.ccd_impact_batches().count(), 0);
    assert_eq!(origin.completed_ticks(), 1);
}
