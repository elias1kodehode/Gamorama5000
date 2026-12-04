use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::physics::{Force2d, PhysicsError, PhysicsWorld2d};

use super::*;

fn high_restitution(hz: u32, history: bool) -> Demo {
    Demo::new(
        SceneConfig {
            hz,
            restitution: 0.9,
            history,
        },
        false,
    )
}

fn at(position: [f64; 2]) -> Pose2d {
    Pose2d {
        position,
        angle: 0.0,
    }
}

fn native_delta(update: u64) -> Duration {
    let through = |n: u64| (n * 1_000_000_000).div_ceil(60);
    Duration::from_nanos(through(update + 1) - through(update))
}

fn tick(demo: &Demo) -> u64 {
    demo.scene.runtime.physics().completed_ticks()
}

#[test]
fn original_fixture_without_lifecycle_reproduces_the_reviewed_failure() {
    let mut demo = high_restitution(30, true);
    for update in 0..14_400 {
        // Deliberately bypass only the demo lifecycle boundary.
        demo.advance_ticks(native_delta(update), false, false);
        if demo.failure.is_some() {
            break;
        }
    }
    assert!(matches!(
        demo.failure,
        Some(Failure::Tick {
            attempted: 4358,
            error: TickFailure::Step(PhysicsError::SimulationNumerical(
                "pose outside the admitted domain"
            )),
        })
    ));
    let body = demo.scene.rectangles[0].unwrap().body;
    let state = demo.scene.runtime.physics().body(body).unwrap();
    assert!((state.pose.position[1] - -99_956.117_334_674_87).abs() < 1e-6);
    assert_eq!(tick(&demo), 4357);
    assert_eq!(demo.collision_begins, 341);
    println!(
        "original 30 Hz: tick {}, contacts {}, {:?}, rolled-back {:?}",
        tick(&demo),
        demo.collision_begins,
        demo.failure,
        state.pose
    );
}

#[test]
fn corrected_scene_runs_240_admitted_seconds_with_and_without_history() {
    for hz in [30, 120] {
        let mut pairs = [high_restitution(hz, false), high_restitution(hz, true)];
        let removed_index = usize::from(hz == 120);
        let old = pairs
            .each_ref()
            .map(|d| d.scene.rectangles[removed_index].unwrap());
        let mut admitted = Duration::ZERO;
        let mut first_culled = None;
        for update in 0..14_400 {
            let elapsed = native_delta(update);
            for demo in &mut pairs {
                demo.advance(elapsed, false, false);
                assert!(demo.failure.is_none(), "{:?}", demo.failure);
                assert_eq!(demo.admitted, elapsed);
            }
            admitted += elapsed;
            let [a, b] = &pairs;
            assert_eq!(a.ticks_this_update, b.ticks_this_update);
            assert_eq!(a.collision_begins, b.collision_begins);
            assert_eq!(a.escaped, b.escaped);
            for (left, right) in a.scene.rectangles.into_iter().zip(b.scene.rectangles) {
                assert_eq!(left.is_some(), right.is_some());
                if let (Some(left), Some(right)) = (left, right) {
                    let mut left = a.scene.runtime.physics().body(left.body).unwrap();
                    let mut right = b.scene.runtime.physics().body(right.body).unwrap();
                    assert!(left.collider.take().is_some() && right.collider.take().is_some());
                    assert_eq!(left, right);
                }
            }
            if a.scene.rectangles[removed_index].is_none() {
                first_culled.get_or_insert(tick(a));
            }
        }
        assert_eq!(admitted, Duration::from_secs(240));
        assert!(first_culled.is_some_and(|tick| tick < 800));
        for (demo, removed) in pairs.iter().zip(old) {
            assert_eq!(tick(demo), u64::from(hz) * 240);
            assert_eq!(demo.escaped, 1);
            assert_removed(demo, removed);
            let runtime = &demo.scene.runtime;
            let stats = runtime.pose_history_stats();
            if demo.config.history {
                assert_eq!(stats.live_rows, runtime.binding_storage().live);
            } else {
                assert_eq!(stats.row_capacity, 0);
            }
        }
        println!(
            "corrected {hz} Hz: admitted {admitted:?}, cull at tick {}, committed {}, contacts {}, same physical state with history off and on",
            first_culled.unwrap(),
            tick(&pairs[0]),
            pairs[0].collision_begins
        );
    }
}

#[test]
fn irregular_admission_and_catch_up_cull_before_domain_guard() {
    let mut demo = high_restitution(30, true);
    let escaped = demo.scene.rectangles[0].unwrap();
    let mut admitted = Duration::ZERO;
    let mut multi = 0;
    for ms in [3, 57, 100, 13, 84, 7].into_iter().cycle() {
        let elapsed = Duration::from_millis(ms).min(Duration::from_secs(240) - admitted);
        if elapsed.is_zero() {
            break;
        }
        demo.advance(elapsed, false, false);
        assert!(demo.failure.is_none(), "{:?}", demo.failure);
        admitted += demo.admitted;
        multi += usize::from(demo.ticks_this_update > 1);
    }
    assert_eq!(tick(&demo), 7200);
    assert!(multi > 0);
    assert_eq!(demo.escaped, 1);
    assert_removed(&demo, escaped);
    println!(
        "irregular: {admitted:?}, {multi} multi-tick admissions, {} committed",
        tick(&demo)
    );
}

fn assert_removed(demo: &Demo, shape: scene::Shape) {
    let runtime = &demo.scene.runtime;
    assert!(!runtime.ecs().is_alive(shape.entity));
    assert!(runtime.physics().body(shape.body).is_err());
    assert_eq!(runtime.body_for(shape.entity), None);
    assert!(
        demo.scene
            .shapes()
            .all(|drawn| drawn.entity != shape.entity)
    );
    for mode in [PoseSampling2d::Interpolated, PoseSampling2d::Latest] {
        assert_eq!(runtime.presentation_sampler(mode).pose(shape.entity), None);
    }
}

fn assert_seeded(demo: &Demo, entity: Entity) {
    let r = &demo.scene.runtime;
    let current = r.presentation_sampler(PoseSampling2d::Latest).pose(entity);
    assert!(current.is_some());
    assert_eq!(
        r.presentation_sampler(PoseSampling2d::Interpolated)
            .pose(entity),
        current
    );
}

#[test]
fn extra_body_culls_after_a_manual_tick_and_can_be_spawned_again() {
    let mut demo = high_restitution(30, true);
    demo.scene.toggle_extra(demo.config).unwrap();
    let old = demo.scene.rectangles[2].unwrap();
    assert_seeded(&demo, old.entity);
    demo.scene
        .runtime
        .teleport(old.body, at([50.0, -24.0]))
        .unwrap();
    demo.advance(Duration::ZERO, false, false);
    assert!(
        demo.scene.extra_present(),
        "outside the camera, still at the Y cutoff"
    );
    demo.scene
        .runtime
        .inputs()
        .set_velocity(
            old.body,
            Velocity2d {
                linear: [0.0, -30.0],
                angular: 0.0,
            },
        )
        .unwrap();
    demo.scene.runtime.set_paused(true);
    demo.advance(Duration::from_secs(5), true, false);
    assert_eq!(tick(&demo), 1);
    assert_eq!(demo.admitted, Duration::ZERO);
    assert_eq!(demo.escaped, 1);
    assert!(!demo.scene.extra_present());
    assert_removed(&demo, old);
    demo.scene.toggle_extra(demo.config).unwrap();
    let spawn = demo.scene.rectangles[2].unwrap();
    assert_ne!(spawn.entity, old.entity);
    assert_ne!(spawn.body, old.body);
    assert_seeded(&demo, spawn.entity);
    demo.scene.toggle_extra(demo.config).unwrap();
    assert_removed(&demo, spawn);
}

#[test]
fn numerical_failure_latches_and_reset_restarts_without_accumulated_time() {
    let mut demo = high_restitution(30, true);
    demo.advance(Duration::from_millis(40), false, false);
    let body = demo.scene.rectangles[0].unwrap().body;
    let ids = [
        demo.scene.probe.1,
        body,
        demo.scene.rectangles[1].unwrap().body,
    ];
    let original_shapes = demo
        .scene
        .shapes()
        .map(|shape| shape.entity)
        .collect::<Vec<_>>();
    demo.scene
        .runtime
        .inputs()
        .set_force(
            body,
            Force2d {
                linear: [1_000_000.0, 0.0],
                torque: 0.0,
            },
        )
        .unwrap();
    let before = ids.map(|body| demo.scene.runtime.physics().body(body).unwrap());
    demo.advance(Duration::from_millis(34), false, false);
    assert_eq!(tick(&demo), 1);
    assert!(matches!(
        demo.failure,
        Some(Failure::Tick {
            attempted: 2,
            error: TickFailure::Step(PhysicsError::SimulationNumerical(
                "velocity outside the admitted domain"
            )),
        })
    ));
    assert_eq!(demo.simulation_status(), "Latched / awaiting reset");
    assert_eq!(
        ids.map(|body| demo.scene.runtime.physics().body(body).unwrap()),
        before
    );
    let history = demo.scene.runtime.pose_history_stats();
    let resets = demo.reset_count;
    for _ in 0..10 {
        demo.advance(Duration::from_secs(10), true, true);
        assert_eq!(demo.admitted, Duration::ZERO);
        assert_eq!(demo.ticks_this_update, 0);
        assert_eq!(tick(&demo), 1);
        assert_eq!(demo.reset_count, resets);
        assert_eq!(demo.scene.runtime.pose_history_stats(), history);
        assert_eq!(
            ids.map(|body| demo.scene.runtime.physics().body(body).unwrap()),
            before
        );
        for entity in &original_shapes {
            assert_seeded(&demo, *entity);
        }
    }
    demo.config.hz = 29;
    demo.restore();
    assert!(demo.restore_error.is_some());
    assert_eq!(demo.simulation_status(), "Latched / awaiting reset");
    assert_eq!(demo.scene_resets, 0);
    assert_eq!(
        ids.map(|body| demo.scene.runtime.physics().body(body).unwrap()),
        before
    );
    demo.config.hz = 30;
    demo.restore();
    assert_eq!(demo.simulation_status(), "Running");
    assert_eq!(demo.scene_resets, 1);
    assert_eq!(demo.scene.runtime.pose_history_stats().remainder, 0);
    assert_eq!(tick(&demo), 0);
    assert!(
        original_shapes
            .into_iter()
            .all(|e| demo.scene.runtime.body_for(e).is_none())
    );
    for shape in demo.scene.shapes() {
        assert_seeded(&demo, shape.entity);
    }
    demo.advance(Duration::from_millis(16), false, false);
    assert_eq!(tick(&demo), 0);
    demo.advance(Duration::from_millis(18), false, false);
    assert_eq!(tick(&demo), 1);
    assert_eq!(demo.admitted, Duration::from_millis(18));
    println!(
        "injected force: atomic rollback, ten latched callbacks without admissions, R-equivalent fresh scene resumed after 34 ms"
    );
}

#[test]
fn despawn_and_latched_catch_up_preserve_contact_delivery() {
    let mut demo = high_restitution(30, true);
    demo.scene.toggle_extra(demo.config).unwrap();
    let extra = demo.scene.rectangles[2].unwrap();
    demo.scene
        .runtime
        .teleport(extra.body, at([7.0, -12.85]))
        .unwrap();
    demo.advance(Duration::from_millis(34), false, false);
    assert_eq!(demo.collision_begins, 1);
    assert_eq!(tick(&demo), 1);
    demo.scene
        .runtime
        .teleport(extra.body, at([7.0, -25.0]))
        .unwrap();
    demo.advance(Duration::ZERO, false, false);
    assert_removed(&demo, extra);
    assert_eq!(demo.collision_begins, 1);
    demo.advance(Duration::from_millis(34), false, false);
    let batch = demo.scene.runtime.contact_batches().next().unwrap();
    assert_eq!(batch.tick, 2);
    assert!(
        batch
            .events
            .iter()
            .any(|e| e.transition == ContactTransition::PhysicalEnd
                && e.bodies.contains(&extra.body))
    );
    assert_eq!(demo.collision_begins, 1);

    let mut demo = high_restitution(30, true);
    let probe = demo.scene.probe.1;
    let rectangle = demo.scene.rectangles[0].unwrap().body;
    demo.scene
        .runtime
        .teleport(probe, at([-99_998.5, -5.5]))
        .unwrap();
    demo.scene
        .runtime
        .inputs()
        .set_velocity(
            probe,
            Velocity2d {
                linear: [-30.0, 0.0],
                angular: 0.0,
            },
        )
        .unwrap();
    demo.scene
        .runtime
        .teleport(rectangle, at([10.0, -12.86]))
        .unwrap();
    demo.advance(Duration::from_millis(100), false, false);
    assert_eq!(demo.ticks_this_update, 1);
    assert_eq!(tick(&demo), 1);
    assert!(matches!(
        demo.failure,
        Some(Failure::Tick { attempted: 2, .. })
    ));
    assert_eq!(
        demo.scene
            .runtime
            .physics()
            .body(probe)
            .unwrap()
            .pose
            .position[0],
        -99_999.5
    );
    let batch = demo.scene.runtime.contact_batches().next().unwrap();
    assert_eq!(batch.tick, 1);
    assert!(
        batch
            .events
            .iter()
            .any(|e| e.transition == ContactTransition::PhysicalBegin
                && e.bodies.contains(&rectangle))
    );
    assert_eq!(demo.collision_begins, 1);
    demo.advance(Duration::from_millis(100), false, false);
    assert_eq!(demo.collision_begins, 1);
    assert_eq!(tick(&demo), 1);
}

#[test]
fn production_domain_boundary_rejects_and_rolls_back_independently_of_demo() {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        frequency_hz: 30,
        ..StepConfig2d::default()
    })
    .unwrap();
    let body = world
        .create_body(BodyDesc2d {
            pose: at([0.0, -99_999.5]),
            mode: BodyMode2d::Dynamic {
                velocity: Velocity2d {
                    linear: [0.0, -30.0],
                    angular: 0.0,
                },
                mass: MassProperties2d {
                    mass: 1.0,
                    bare_inertia: 1.0,
                },
            },
        })
        .unwrap();
    let before = world.body(body).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            world.step(),
            Err(PhysicsError::SimulationNumerical(
                "pose outside the admitted domain"
            ))
        ));
        assert_eq!(world.completed_ticks(), 0);
        assert_eq!(world.body(body).unwrap(), before);
    }
    world.teleport(body, at([0.0, -2.0])).unwrap();
    assert_eq!(world.step().unwrap().tick, 1);
}
