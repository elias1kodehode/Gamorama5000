use super::super::StepConfig2d;
use super::super::constraints::Budget;
use super::super::execution::{PhysicsExecutionConfig2d, PhysicsExecutor2d};
use super::*;
use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsWorld2d, Pose2d, Shape2d,
};

const BOX: Shape2d = Shape2d::Box {
    half_extents: [0.5; 2],
};

fn add(world: &mut PhysicsWorld2d, position: [f64; 2], mode: BodyMode2d, shape: Shape2d) -> BodyId {
    let id = world
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.,
            },
            mode,
        })
        .unwrap();
    let mut collider = ColliderDesc2d::new(shape);
    collider.material.restitution = 1.0;
    world.attach_collider(id, collider).unwrap();
    id
}

fn dynamic(x: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        mass: MassProperties2d {
            mass: 1.,
            bare_inertia: 0.4,
        },
        velocity: Velocity2d {
            linear: [x, 0.],
            angular: 0.,
        },
    }
}

fn pool(workers: usize) -> PhysicsExecutor2d {
    PhysicsExecutor2d::new(
        workers,
        PhysicsExecutionConfig2d {
            velocity_islands: true,
            angular_geometry: true,
        },
    )
    .unwrap()
}

fn bit_state(world: &PhysicsWorld2d) -> Vec<u64> {
    world
        .bodies()
        .flat_map(|(_, b)| {
            [
                b.pose.position[0],
                b.pose.position[1],
                b.pose.angle,
                b.velocity.linear[0],
                b.velocity.linear[1],
                b.velocity.angular,
            ]
            .map(f64::to_bits)
        })
        .collect()
}

fn stacks(columns: u32, height: u32, moving: bool) -> PhysicsWorld2d {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        velocity_iterations: 16,
        ..Default::default()
    })
    .unwrap();
    for first in (0..columns).step_by(72) {
        let width = f64::from((columns - first).min(72)) * 2.4;
        add(
            &mut world,
            [f64::from(first) * 2.4 + width * 0.5 - 1.2, -0.5],
            if moving {
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [0.3, 0.],
                        angular: 0.,
                    },
                }
            } else {
                BodyMode2d::Static
            },
            Shape2d::Box {
                half_extents: [width * 0.5, 0.5],
            },
        );
    }
    for stack in 0..columns {
        for level in 0..height {
            add(
                &mut world,
                [f64::from(stack) * 2.4, 0.498 + f64::from(level) * 0.998],
                dynamic(0.),
                BOX,
            );
        }
    }
    world.set_detailed_contact_tracking(true);
    world.set_contact_tracking(true);
    world
}

#[test]
fn warmed_stacks_preserve_cache_impulses_and_bits_with_perturbed_workers() {
    let mut live = stacks(128, 8, true);
    for _ in 0..4 {
        live.step().unwrap();
    }
    let image = live.capture_snapshot().unwrap();
    for count in [1, 2, 4, 8, 12, 16, 24] {
        let mut serial = image.fork().unwrap().world;
        let mut parallel = image.fork().unwrap().world;
        let mut pool = pool(count);
        pool.active().pool.islands.delay = true;
        pool.set_island_inspection(true);
        for _ in 0..4 {
            let a = serial.step().unwrap();
            let mut b = parallel.step_with_executor(&mut pool).unwrap();
            assert_eq!(b.solver.islands, 128);
            assert_eq!(b.solver.largest_island_bodies, 8);
            if count > 1 {
                assert_eq!(b.solver.batches, count);
            }
            b.solver = Default::default();
            assert_eq!(a, b);
            assert_eq!(bit_state(&parallel), bit_state(&serial));
            serial
                .simulation
                .cache
                .compare_replay(&parallel.simulation.cache);
            let impulses = |world: &PhysicsWorld2d| {
                world
                    .detailed_contact_batches()
                    .flat_map(|batch| batch.contacts)
                    .flat_map(|c| c.point_motion())
                    .filter_map(|p| p.solved_impulse)
                    .flat_map(|j| [j.normal, j.tangent, j.target_normal_speed].map(f64::to_bits))
                    .collect::<Vec<_>>()
            };
            assert_eq!(impulses(&serial), impulses(&parallel));
        }
    }
}

#[test]
fn a_dynamic_bridge_joins_contacts_on_a_common_floor() {
    let mut world = stacks(2, 1, false);
    let mut pool = pool(1);
    pool.set_island_inspection(true);
    assert_eq!(
        world.step_with_executor(&mut pool).unwrap().solver.islands,
        2
    );
    let bridge = add(
        &mut world,
        [1.2, 0.497],
        dynamic(0.),
        Shape2d::Box {
            half_extents: [0.71, 0.5],
        },
    );
    let result = world.step_with_executor(&mut pool).unwrap();
    assert_eq!(result.solver.islands, 1);
    assert_eq!(result.solver.largest_island_bodies, 3);
    assert!(
        pool.inspected_islands()
            .iter()
            .any(|row| row.body == bridge)
    );
}

#[test]
fn simultaneous_impact_islands_preserve_the_analytic_equal_mass_exchange() {
    let mut serial = PhysicsWorld2d::with_step_config(StepConfig2d {
        velocity_iterations: 16,
        gravity: [0.; 2],
        ..Default::default()
    })
    .unwrap();
    let mut movers = Vec::new();
    for lane in 0..256 {
        let y = f64::from(lane) * 1.25;
        let shape = Shape2d::Circle { radius: 0.25 };
        let a = add(&mut serial, [-1., y], dynamic(120.), shape);
        let b = add(&mut serial, [1., y], dynamic(-120.), shape);
        serial.set_body_ccd(a, true).unwrap();
        serial.set_body_ccd(b, true).unwrap();
        movers.push([a, b]);
    }
    let mut branch = serial.fork().unwrap();
    let a = serial.step().unwrap();
    let mut b = branch.world.step_with_executor(&mut pool(4)).unwrap();
    assert!(b.ccd.solver.batches >= 2);
    assert_eq!(b.ccd.solver.islands, 256);
    assert_eq!(b.ccd.impacts, 256);
    b.ccd.solver = Default::default();
    assert_eq!(a.ccd, b.ccd);
    assert_eq!(bit_state(&serial), bit_state(&branch.world));
    for [a, b] in movers {
        assert_eq!(serial.body(a).unwrap().velocity.linear, [-120., 0.]);
        assert_eq!(serial.body(b).unwrap().velocity.linear, [120., 0.]);
    }
    let impacts = |world: &PhysicsWorld2d| {
        world
            .ccd_impact_batches()
            .flat_map(|batch| batch.impacts)
            .map(|impact| {
                (
                    impact.fraction.to_bits(),
                    impact.sequence,
                    impact.manifold.pair.a.local,
                    impact.manifold.pair.b.local,
                    impact.point_motion()[0]
                        .solved_impulse
                        .unwrap()
                        .normal
                        .to_bits(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(impacts(&serial), impacts(&branch.world));
}

#[test]
fn failed_and_incomplete_batches_preserve_staged_tick_boundaries() {
    let mut world = stacks(24, 6, false);
    let mut pool = pool(4);
    let before = bit_state(&world);
    pool.active().pool.islands.fail = true;
    assert!(matches!(
        world.step_with_executor(&mut pool),
        Err(PhysicsError::SolverWorkerFailed)
    ));
    assert_eq!(before, bit_state(&world));
    assert_eq!(world.completed_ticks(), 0);
    assert_eq!(world.detailed_contact_batches().count(), 0);
    world.step_with_executor(&mut pool).unwrap();
    let committed = bit_state(&world);
    pool.active().pool.close_worker(1);
    assert!(matches!(
        world.step_with_executor(&mut pool),
        Err(PhysicsError::SolverWorkerFailed)
    ));
    assert_eq!(committed, bit_state(&world));
    assert_eq!(world.completed_ticks(), 1);
    assert_eq!(world.detailed_contact_batches().count(), 1);
}

#[test]
fn numerical_errors_use_the_first_serial_failure_before_scattering() {
    let mut world = stacks(24, 6, false);
    world.detection.run_for_step(&world.state, false).unwrap();
    let mut constraints = Constraints::default();
    constraints
        .prepare(
            &world.state,
            world.detection.contacts(),
            world.step_config(),
            world.restitution_combine(),
            Budget::default(),
        )
        .unwrap();
    constraints.groups[0].friction = f64::INFINITY;
    let later = constraints.groups[6].first;
    constraints.rows[later].target = f64::INFINITY;
    let mut serial = world.fork().unwrap().world;
    let before = bit_state(&world);
    let mut pool = pool(4);
    let err = pool
        .active()
        .pool
        .solve(
            &mut world.state,
            &mut constraints,
            16,
            false,
            true,
            (
                &mut ParallelSolverStats2d::default(),
                &mut ParallelSolverTimings2d::default(),
            ),
        )
        .unwrap_err();
    assert_eq!(bit_state(&world), before);
    assert_eq!(
        constraints
            .sweep(&mut serial.state.bodies)
            .unwrap_err()
            .to_string(),
        err.to_string()
    );
    assert!(matches!(
        err,
        PhysicsError::SimulationNumerical("tangent impulse")
    ));
}

#[test]
fn shared_immovable_bodies_are_deduplicated_per_worker_and_bit_identical() {
    for moving in [false, true] {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            velocity_iterations: 16,
            ..Default::default()
        })
        .unwrap();
        // Single shared immovable floor underneath all 64 independent stacks.
        add(
            &mut world,
            [63.0 * 1.2, -0.5],
            if moving {
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [0.3, 0.],
                        angular: 0.,
                    },
                }
            } else {
                BodyMode2d::Static
            },
            Shape2d::Box {
                half_extents: [90.0, 0.5],
            },
        );
        for stack in 0..64 {
            for level in 0..6 {
                add(
                    &mut world,
                    [f64::from(stack) * 2.4, 0.498 + f64::from(level) * 0.998],
                    dynamic(0.),
                    BOX,
                );
            }
        }

        let mut serial = world.fork().unwrap().world;
        let mut parallel = world.fork().unwrap().world;

        // Directly inspect gather() batch counts to prove the single shared floor
        // is pushed at most once per worker batch rather than once per alternating contact.
        world.detection.run_for_step(&world.state, false).unwrap();
        let mut constraints = Constraints::default();
        constraints
            .prepare(
                &world.state,
                world.detection.contacts(),
                world.step_config(),
                world.restitution_combine(),
                Budget::default(),
            )
            .unwrap();
        let mut workspace = IslandWorkspace::default();
        let mut stats = ParallelSolverStats2d::default();
        let mut timings = ParallelSolverTimings2d::default();
        let batches = workspace
            .plan(
                &world.state,
                &constraints,
                16,
                4,
                false,
                (&mut stats, &mut timings),
            )
            .unwrap();
        assert_eq!(batches, 4);
        let mut worker_batches: Vec<IslandBatch> =
            (0..batches).map(|_| IslandBatch::default()).collect();
        workspace
            .gather(&world.state, &constraints, worker_batches.iter_mut(), 16)
            .unwrap();
        for batch in &worker_batches {
            assert!(!batch.scatter_bodies.is_empty());
            assert_eq!(
                batch.velocities.len(),
                batch.scatter_bodies.len() + 1,
                "shared immovable floor should appear exactly once in each worker batch"
            );
        }

        // Verify full multi-tick parallel simulation remains bit-identical to serial.
        let mut executor = pool(4);
        for _ in 0..4 {
            let a = serial.step().unwrap();
            let mut b = parallel.step_with_executor(&mut executor).unwrap();
            assert_eq!(b.solver.batches, 4);
            b.solver = Default::default();
            assert_eq!(a, b);
            assert_eq!(bit_state(&parallel), bit_state(&serial));
        }
    }
}
