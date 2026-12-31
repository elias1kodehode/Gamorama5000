use super::*;

const POLICIES: [RestitutionCombine2d; 4] = [
    RestitutionCombine2d::Maximum,
    RestitutionCombine2d::Minimum,
    RestitutionCombine2d::Average,
    RestitutionCombine2d::Multiply,
];

const BALL: Shape2d = Shape2d::Circle { radius: 0.5 };
const BOX: Shape2d = Shape2d::Box {
    half_extents: [0.5; 2],
};

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-12,
        "actual {actual}, expected {expected}"
    );
}

fn dynamic(mass: f64, inertia: f64, x_speed: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: [x_speed, 0.0],
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass,
            bare_inertia: inertia,
        },
    }
}

fn world() -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
    .unwrap()
}

fn contact(
    rule: RestitutionCombine2d,
    shapes: [Shape2d; 2],
    coefficients: [f64; 2],
    modes: [BodyMode2d; 2],
    reverse: bool,
) -> [Velocity2d; 2] {
    let mut world = world();
    assert_eq!(world.restitution_combine(), RestitutionCombine2d::Maximum);
    world.set_restitution_combine(rule);
    let mut ids = [None; 2];
    for i in if reverse { [1, 0] } else { [0, 1] } {
        let id = world
            .create_body(BodyDesc2d {
                pose: Pose2d {
                    position: [i as f64 - 0.5, 0.0],
                    angle: 0.0,
                },
                mode: modes[i],
            })
            .unwrap();
        let mut collider = ColliderDesc2d::new(shapes[i]);
        collider.material = Material2d {
            friction: 0.0,
            restitution: coefficients[i],
        };
        world.attach_collider(id, collider).unwrap();
        ids[i] = Some(id);
    }
    assert_eq!(world.step().unwrap().detected.physical_manifolds, 1);
    ids.map(|id| world.body(id.unwrap()).unwrap().velocity)
}

#[test]
fn mixing_formulas_boundaries_and_symmetry() {
    for (rule, expected) in POLICIES.into_iter().zip([0.75, 0.25, 0.5, 0.1875]) {
        assert_eq!(rule.combine(0.25, 0.75), expected);
        assert_eq!(rule.combine(0.75, 0.25), expected);
        assert_eq!(rule.combine(0.0, 0.0), 0.0);
        assert_eq!(rule.combine(1.0, 1.0), 1.0);
    }
    for (rule, expected) in POLICIES.into_iter().zip([1.0, 0.0, 0.5, 0.0]) {
        assert_eq!(rule.combine(0.0, 1.0), expected);
        assert_eq!(rule.combine(1.0, 0.0), expected);
    }
    let mut world = world();
    let id = world
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: BodyMode2d::Static,
        })
        .unwrap();
    for restitution in [-0.001, 1.001, f64::NAN, f64::INFINITY] {
        let mut desc = ColliderDesc2d::new(BALL);
        desc.material.restitution = restitution;
        assert!(matches!(
            world.attach_collider(id, desc),
            Err(PhysicsError::InvalidNumber("restitution"))
        ));
    }
}

#[test]
fn marble_peg_rebound_matrix() {
    let outgoing = [
        [-3.44, -3.44, -3.44, -4.0],
        [0.0, -1.60, -3.44, -3.44],
        [-1.72, -2.52, -3.44, -3.72],
        [0.0, -1.376, -2.9584, -3.44],
    ];
    println!("policy,peg_restitution,measured_outgoing_x_m_s,expected_outgoing_x_m_s");
    for (rule, expected_row) in POLICIES.into_iter().zip(outgoing) {
        for (peg, expected) in [0.0, 0.4, 0.86, 1.0].into_iter().zip(expected_row) {
            for reverse in [false, true] {
                let [marble, peg_state] = contact(
                    rule,
                    [BALL; 2],
                    [0.86, peg],
                    [dynamic(1.0, 1.0, 4.0), BodyMode2d::Static],
                    reverse,
                );
                close(marble.linear[0], expected);
                assert_eq!(peg_state, Velocity2d::default());
                if !reverse {
                    println!("{rule:?},{peg},{},{expected}", marble.linear[0]);
                }
            }
        }
    }
}

#[test]
fn mixed_shape_and_rectangle_collisions_use_relative_closing_speed() {
    let kinematic = BodyMode2d::Kinematic {
        velocity: Velocity2d {
            linear: [1.0, 0.0],
            angular: 0.0,
        },
    };
    for (rule, coefficient) in POLICIES.into_iter().zip([0.75, 0.25, 0.5, 0.1875]) {
        for shapes in [[BALL, BOX], [BOX, BOX]] {
            for reverse in [false, true] {
                for (obstacle, obstacle_speed) in [(BodyMode2d::Static, 0.0), (kinematic, 1.0)] {
                    let [moving, other] = contact(
                        rule,
                        shapes,
                        [0.25, 0.75],
                        [dynamic(2.0, 3.0, obstacle_speed + 4.0), obstacle],
                        reverse,
                    );
                    // The box face uses two iterated contacts, so allow solver residual.
                    assert!((moving.linear[0] - (obstacle_speed - 4.0 * coefficient)).abs() < 1e-5);
                    assert!(moving.angular.abs() < 1e-5);
                    close(other.linear[0], obstacle_speed);
                }
            }
        }
        for closing in [0.5, 1.0, 1.0_f64.next_up()] {
            let [moving, _] = contact(
                rule,
                [BALL, BOX],
                [0.25, 0.75],
                [dynamic(2.0, 3.0, closing), BodyMode2d::Static],
                false,
            );
            close(
                moving.linear[0],
                if closing > 1.0 {
                    -closing * coefficient
                } else {
                    0.0
                },
            );
        }
    }
}

#[test]
fn two_dynamic_bodies_conserve_momentum_and_match_relative_rebound() {
    for (rule, coefficient) in POLICIES.into_iter().zip([0.75, 0.25, 0.5, 0.1875]) {
        for reverse in [false, true] {
            let [a, b] = contact(
                rule,
                [BALL; 2],
                [0.25, 0.75],
                [dynamic(2.0, 1.0, 3.0), dynamic(3.0, 1.0, -1.0)],
                reverse,
            );
            close(b.linear[0] - a.linear[0], 4.0 * coefficient);
            close(2.0 * a.linear[0] + 3.0 * b.linear[0], 3.0);
        }
    }
}

#[test]
fn impulses_use_mass_and_centered_inertia_without_changing_pose_or_force() {
    println!(
        "shape,mass,inertia,measured_com_vx,expected_com_vx,measured_point_omega,expected_point_omega,measured_final_omega,expected_final_omega"
    );
    for (shape, mass, inertia) in [
        (None, 2.0, 4.0),
        (Some(BALL), 4.0, 0.5),
        (Some(BOX), 8.0, 4.0 / 3.0),
    ] {
        let mut world = world();
        let pose = Pose2d {
            position: [3.0, 4.0],
            angle: 0.4,
        };
        let id = world
            .create_body(BodyDesc2d {
                pose,
                mode: dynamic(mass, 4.0, 0.25),
            })
            .unwrap();
        if let Some(shape) = shape {
            world
                .attach_collider(id, ColliderDesc2d::new(shape))
                .unwrap();
        }
        let force = Force2d {
            linear: [0.5, 1.0],
            torque: 2.0,
        };
        world.set_force(id, force).unwrap();
        world.apply_impulse(id, [2.0, 0.5]).unwrap();
        let com = world.body(id).unwrap();
        close(com.velocity.linear[0], 0.25 + 2.0 / mass);
        close(com.velocity.linear[1], 0.5 / mass);
        assert_eq!(com.velocity.angular, 0.0);
        world
            .apply_impulse_at_point(id, [2.0, -0.5], [3.5, 5.0])
            .unwrap();
        let off_center = world.body(id).unwrap();
        close(off_center.velocity.angular, -2.25 / inertia);
        world.apply_angular_impulse(id, 0.75).unwrap();
        let after = world.body(id).unwrap();
        println!(
            "{shape:?},{mass},{},{},{},{},{},{},{}",
            after.inertia,
            com.velocity.linear[0],
            0.25 + 2.0 / mass,
            off_center.velocity.angular,
            -2.25 / inertia,
            after.velocity.angular,
            -1.5 / inertia
        );
        close(after.velocity.linear[0], 0.25 + 4.0 / mass);
        close(after.velocity.linear[1], 0.0);
        close(after.velocity.angular, -1.5 / inertia);
        assert_eq!(after.pose, pose);
        assert_eq!(after.force, force);
        assert_eq!(world.completed_ticks(), 0);
    }
}

#[test]
fn zero_and_rejected_impulses_are_atomic() {
    let mut world = world();
    let id = world
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: dynamic(1.0, 1.0, 0.0),
        })
        .unwrap();
    let row = world.body_index(id).unwrap();
    let before = world.body(id).unwrap();
    world.apply_impulse(id, [-0.0, 0.0]).unwrap();
    world
        .apply_impulse_at_point(id, [0.0; 2], [100.0; 2])
        .unwrap();
    world.apply_angular_impulse(id, -0.0).unwrap();
    assert_eq!(world.state.bodies.get(row).motion_revision, 0);
    for error in [
        world.apply_impulse(id, [f64::NAN, 0.0]).unwrap_err(),
        world.apply_impulse(id, [10_000.01, 0.0]).unwrap_err(),
        world
            .apply_impulse_at_point(id, [1.0, 0.0], [f64::INFINITY, 0.0])
            .unwrap_err(),
        world
            .apply_impulse_at_point(id, [1.0, 0.0], [0.0, 100_001.0])
            .unwrap_err(),
        world
            .apply_impulse_at_point(id, [2.0, 0.0], [0.0, 6_000.0])
            .unwrap_err(),
        world
            .apply_angular_impulse(id, f64::NEG_INFINITY)
            .unwrap_err(),
        world.apply_angular_impulse(id, f64::MAX).unwrap_err(),
    ] {
        assert!(matches!(error, PhysicsError::InvalidNumber(_)));
    }
    assert_eq!(world.body(id).unwrap(), before);
    assert_eq!(world.state.bodies.get(row).motion_revision, 0);
    world.apply_impulse(id, [10_000.0, 0.0]).unwrap();
    world.apply_angular_impulse(id, -10_000.0).unwrap();
    assert_eq!(world.state.bodies.get(row).motion_revision, 2);
    let at_limit = world.body(id).unwrap();
    assert!(matches!(
        world.apply_impulse(id, [0.25, 0.0]),
        Err(PhysicsError::InvalidNumber("linear velocity"))
    ));
    assert_eq!(world.body(id).unwrap(), at_limit);
    world.state.bodies.get_mut(row).motion_revision = u32::MAX;
    assert!(matches!(
        world.apply_angular_impulse(id, 1.0),
        Err(PhysicsError::RevisionExhausted)
    ));
    assert_eq!(world.body(id).unwrap(), at_limit);
}

#[test]
fn impulses_reject_immovable_foreign_and_stale_bodies() {
    let mut world = world();
    let mut add = |mode| {
        world
            .create_body(BodyDesc2d {
                pose: Pose2d::default(),
                mode,
            })
            .unwrap()
    };
    let immovable = [
        add(BodyMode2d::Static),
        add(BodyMode2d::Kinematic {
            velocity: Velocity2d {
                linear: [3.0, 0.0],
                angular: 1.0,
            },
        }),
    ];
    let stale = add(dynamic(1.0, 1.0, 0.0));
    world.destroy_body(stale).unwrap();
    let replacement = world
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: dynamic(1.0, 1.0, 0.0),
        })
        .unwrap();
    let mut other = PhysicsWorld2d::new().unwrap();
    let foreign = other
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: dynamic(1.0, 1.0, 0.0),
        })
        .unwrap();
    for id in immovable.into_iter().chain([stale, foreign]) {
        let before = world.body(id).ok();
        for err in [
            world.apply_impulse(id, [1.0; 2]).unwrap_err(),
            world
                .apply_impulse_at_point(id, [1.0; 2], [2.0, 0.0])
                .unwrap_err(),
            world.apply_angular_impulse(id, 1.0).unwrap_err(),
        ] {
            if id == foreign {
                assert!(matches!(err, PhysicsError::ForeignWorld));
            } else if id == stale {
                assert!(matches!(err, PhysicsError::StaleIdentity));
            } else {
                assert!(matches!(err, PhysicsError::BodyKindMismatch));
            }
        }
        assert_eq!(world.body(id).ok(), before);
    }
    assert_eq!(
        world.body(replacement).unwrap().velocity,
        Velocity2d::default()
    );
}
