use super::*;
use std::collections::HashMap;
use std::f64::consts::TAU;

fn dynamic(pose: Pose2d) -> BodyDesc2d {
    BodyDesc2d {
        pose,
        mode: BodyMode2d::Dynamic {
            velocity: Velocity2d {
                linear: [2.0, 0.0],
                angular: -0.25,
            },
            mass: MassProperties2d {
                mass: 3.0,
                bare_inertia: 7.0,
            },
        },
    }
}

fn circle(radius: f64) -> ColliderDesc2d {
    ColliderDesc2d::new(Shape2d::Circle { radius })
}

#[test]
fn ownership_is_world_scoped_and_token_exhaustion_is_permanent() {
    let mut a = PhysicsWorld2d::new().unwrap();
    let mut b = PhysicsWorld2d::new().unwrap();
    let a_body = a.create_body(dynamic(Pose2d::default())).unwrap();
    let b_body = b.create_body(dynamic(Pose2d::default())).unwrap();
    let a_disk = a.attach_collider(a_body, circle(0.5)).unwrap();
    let b_disk = b.attach_collider(b_body, circle(0.5)).unwrap();
    assert_eq!(a_body.local, b_body.local);
    assert_eq!(a_disk.local, b_disk.local);
    assert_ne!(a_body, b_body);
    assert_ne!(a_disk, b_disk);
    assert!(matches!(
        b.destroy_body(a_body),
        Err(PhysicsError::ForeignWorld)
    ));
    assert!(matches!(
        a.attach_collider(b_body, circle(0.5)),
        Err(PhysicsError::ForeignWorld)
    ));
    assert!(matches!(
        b.destroy_collider(a_disk),
        Err(PhysicsError::ForeignWorld)
    ));
    assert!(matches!(
        a.collider(b_disk),
        Err(PhysicsError::ForeignWorld)
    ));
    assert_eq!(b.collider(b_disk).unwrap().body, b_body);
    drop(b);
    let c = PhysicsWorld2d::new().unwrap();
    assert!(matches!(c.body(b_body), Err(PhysicsError::ForeignWorld)));
    let counter = AtomicU64::new(u64::MAX - 1);
    assert_eq!(issue_token(&counter).unwrap().get(), u64::MAX);
    for _ in 0..2 {
        assert!(matches!(
            issue_token(&counter),
            Err(PhysicsError::WorldIdentityExhausted)
        ));
    }
}

#[test]
fn lifecycle_repairs_both_dense_mappings_and_reuses_slots() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let ids = [1.0, 2.0, 3.0].map(|x| {
        world
            .create_body(dynamic(Pose2d {
                position: [x, 0.0],
                angle: 0.0,
            }))
            .unwrap()
    });
    let colliders = ids.map(|id| world.attach_collider(id, circle(2.0)).unwrap());
    assert!(matches!(
        world.attach_collider(ids[0], circle(1.0)),
        Err(PhysicsError::AlreadyAttached)
    ));
    world.destroy_body(ids[0]).unwrap();
    assert_eq!(world.body_index(ids[2]).unwrap(), 0);
    assert_eq!(world.collider_index(colliders[2]).unwrap(), 0);
    assert_eq!(world.body(ids[2]).unwrap().pose.position, [3.0, 0.0]);
    assert_eq!(world.collider(colliders[2]).unwrap().body, ids[2]);
    assert!(matches!(
        world.body(ids[0]),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        world.collider(colliders[0]),
        Err(PhysicsError::StaleIdentity)
    ));
    let reused_body = world.create_body(dynamic(Pose2d::default())).unwrap();
    let reused_collider = world.attach_collider(reused_body, circle(1.0)).unwrap();
    assert_eq!(reused_body.local.slot(), ids[0].local.slot());
    assert_eq!(reused_collider.local.slot(), colliders[0].local.slot());
    assert_ne!(reused_body, ids[0]);
    assert_ne!(reused_collider, colliders[0]);
    world.destroy_collider(colliders[1]).unwrap();
    assert_eq!(world.body(ids[1]).unwrap().collider, None);
    assert_eq!(world.body(ids[1]).unwrap().inertia, 7.0);
    assert_eq!((world.body_count(), world.collider_count()), (3, 2));
    assert_valid(&world);
}

#[test]
fn body_kinds_enforce_motion_and_force_policies() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let static_body = world
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: BodyMode2d::Static,
        })
        .unwrap();
    let velocity = Velocity2d {
        linear: [0.0, -5.0],
        angular: 1.0,
    };
    let kinematic = world
        .create_body(BodyDesc2d {
            pose: Pose2d::default(),
            mode: BodyMode2d::Kinematic { velocity },
        })
        .unwrap();
    let force = Force2d {
        linear: [9.0, 0.0],
        torque: 2.0,
    };
    for id in [static_body, kinematic] {
        world.attach_collider(id, circle(1.0)).unwrap();
        assert!(matches!(
            world.set_force(id, force),
            Err(PhysicsError::BodyKindMismatch)
        ));
        assert!(matches!(
            world.set_mass(
                id,
                MassProperties2d {
                    mass: 1.0,
                    bare_inertia: 1.0
                }
            ),
            Err(PhysicsError::BodyKindMismatch)
        ));
        let b = world.body(id).unwrap();
        assert_eq!(b.inverse_mass(), 0.0);
        assert_eq!(b.inverse_inertia(), 0.0);
        assert_eq!(b.force, Force2d::default());
    }
    assert!(matches!(
        world.set_velocity(static_body, velocity),
        Err(PhysicsError::BodyKindMismatch)
    ));
    assert_eq!(
        world.body(static_body).unwrap().velocity,
        Velocity2d::default()
    );
    assert_eq!(world.body(kinematic).unwrap().velocity, velocity);
    world
        .set_velocity(kinematic, Velocity2d::default())
        .unwrap();
    assert_eq!(
        world.body(kinematic).unwrap().velocity,
        Velocity2d::default()
    );
    assert_valid(&world);
}

#[test]
fn mass_shape_policy_edits_and_teleports_have_distinct_revisions() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let id = world.create_body(dynamic(Pose2d::default())).unwrap();
    let collider = world.attach_collider(id, circle(2.0)).unwrap();
    assert_eq!(world.body(id).unwrap().inertia, 6.0);
    let rect = ColliderDesc2d::new(Shape2d::Box {
        half_extents: [1.0, 2.0],
    });
    world.edit_collider(collider, rect).unwrap();
    assert_eq!(world.body(id).unwrap().inertia, 5.0);
    let changed = ColliderDesc2d {
        sensor: true,
        filter: CollisionFilter2d {
            category: 0,
            mask: 4,
        },
        material: Material2d {
            friction: 1.0,
            restitution: 0.5,
        },
        ..rect
    };
    world.edit_collider(collider, changed).unwrap();
    world.edit_collider(collider, changed).unwrap();
    world
        .set_mass(
            id,
            MassProperties2d {
                mass: 6.0,
                bare_inertia: 12.0,
            },
        )
        .unwrap();
    let force = Force2d {
        linear: [3.0, 4.0],
        torque: -2.0,
    };
    world.set_force(id, force).unwrap();
    let pose = Pose2d {
        position: [4.0, 8.0],
        angle: 0.25,
    };
    world.teleport(id, pose).unwrap();
    world.teleport(id, pose).unwrap();
    let b = world.body(id).unwrap();
    assert_eq!(b.kind, BodyKind::Dynamic);
    assert_eq!(b.inertia, 10.0);
    assert_eq!(b.inverse_mass(), 1.0 / 6.0);
    assert_eq!(b.inverse_inertia(), 0.1);
    assert_eq!(b.pose, pose);
    assert_eq!(b.force, force);
    assert_eq!(b.velocity.linear, [2.0, 0.0]);
    assert_eq!(world.collider(collider).unwrap().desc, changed);
    let owner = world.state.bodies.get(world.body_index(id).unwrap());
    let shape = world
        .state
        .colliders
        .get(world.collider_index(collider).unwrap());
    assert_eq!((owner.motion_revision, owner.mass_revision), (2, 1));
    assert_eq!((shape.shape_revision, shape.policy_revision), (1, 1));
    world.destroy_collider(collider).unwrap();
    assert_eq!(world.body(id).unwrap().inertia, 12.0);
    assert_valid(&world);
}

#[test]
fn invalid_numbers_rejected_without_changing_objects() {
    let mut world = PhysicsWorld2d::new().unwrap();
    for invalid in [f64::NAN, f64::INFINITY, -100_001.0] {
        assert!(
            world
                .create_body(dynamic(Pose2d {
                    position: [invalid, 0.0],
                    angle: 0.0
                }))
                .is_err()
        );
    }
    assert_eq!(world.body_count(), 0);
    let id = world
        .create_body(dynamic(Pose2d {
            position: [100_000.0, -100_000.0],
            angle: TAU,
        }))
        .unwrap();
    let initial = world.body(id).unwrap();
    for radius in [f64::NAN, f64::INFINITY, -1.0, 0.004, 100.01] {
        assert!(world.attach_collider(id, circle(radius)).is_err());
    }
    assert!(
        world
            .attach_collider(
                id,
                ColliderDesc2d::new(Shape2d::Box {
                    half_extents: [1.0, 0.0]
                })
            )
            .is_err()
    );
    assert_eq!(world.collider_count(), 0);
    assert_eq!(world.body(id).unwrap(), initial);
    let collider = world.attach_collider(id, circle(0.005)).unwrap();
    let before = world.body(id).unwrap();
    let coll_before = world.collider(collider).unwrap();
    for mass in [
        MassProperties2d {
            mass: f64::NAN,
            bare_inertia: 1.0,
        },
        MassProperties2d {
            mass: 0.0,
            bare_inertia: 1.0,
        },
        MassProperties2d {
            mass: 10_001.0,
            bare_inertia: 1.0,
        },
        MassProperties2d {
            mass: 1.0,
            bare_inertia: 0.0,
        },
        MassProperties2d {
            mass: 1.0,
            bare_inertia: f64::INFINITY,
        },
    ] {
        assert!(world.set_mass(id, mass).is_err());
        assert!(
            world
                .create_body(BodyDesc2d {
                    pose: Pose2d::default(),
                    mode: BodyMode2d::Dynamic {
                        velocity: Velocity2d::default(),
                        mass
                    }
                })
                .is_err()
        );
    }
    assert!(
        world
            .set_velocity(
                id,
                Velocity2d {
                    linear: [10_001.0, 0.0],
                    angular: 0.0
                }
            )
            .is_err()
    );
    assert!(
        world
            .set_force(
                id,
                Force2d {
                    linear: [0.0; 2],
                    torque: f64::NAN
                }
            )
            .is_err()
    );
    assert!(
        world
            .teleport(
                id,
                Pose2d {
                    position: [0.0; 2],
                    angle: TAU.next_up()
                }
            )
            .is_err()
    );
    assert!(
        world
            .edit_collider(
                collider,
                ColliderDesc2d {
                    material: Material2d {
                        friction: -0.1,
                        restitution: 0.0
                    },
                    ..coll_before.desc
                }
            )
            .is_err()
    );
    assert!(
        world
            .edit_collider(
                collider,
                ColliderDesc2d {
                    material: Material2d {
                        friction: 0.1,
                        restitution: 1.1
                    },
                    ..coll_before.desc
                }
            )
            .is_err()
    );
    assert!(matches!(
        world.reserve_bodies(usize::MAX),
        Err(PhysicsError::CapacityExhausted)
    ));
    assert!(matches!(
        world.reserve_colliders(usize::MAX),
        Err(PhysicsError::CapacityExhausted)
    ));
    assert_eq!(world.body(id).unwrap(), before);
    assert_eq!(world.collider(collider).unwrap(), coll_before);
    assert_valid(&world);
}

#[test]
fn exhausted_revision_rejects_whole_multi_property_edit() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let id = world.create_body(dynamic(Pose2d::default())).unwrap();
    let c = world.attach_collider(id, circle(1.0)).unwrap();
    let row = world.body_index(id).unwrap();
    world.state.bodies.get_mut(row).motion_revision = u32::MAX;
    world.state.bodies.get_mut(row).mass_revision = u32::MAX;
    let c_row = world.collider_index(c).unwrap();
    world.state.colliders.get_mut(c_row).policy_revision = u32::MAX;
    let before = world.body(id).unwrap();
    assert!(matches!(
        world.teleport(
            id,
            Pose2d {
                position: [1.0, 0.0],
                angle: 0.0
            }
        ),
        Err(PhysicsError::RevisionExhausted)
    ));
    assert!(matches!(
        world.set_mass(
            id,
            MassProperties2d {
                mass: 2.0,
                bare_inertia: 1.0
            }
        ),
        Err(PhysicsError::RevisionExhausted)
    ));
    let mut change = circle(2.0);
    change.sensor = true;
    assert!(matches!(
        world.edit_collider(c, change),
        Err(PhysicsError::RevisionExhausted)
    ));
    assert_eq!(world.body(id).unwrap(), before);
    assert_eq!(world.collider(c).unwrap().desc, circle(1.0));
    assert_eq!(world.state.colliders.get(c_row).shape_revision, 0);
    world.state.colliders.get_mut(c_row).shape_revision = u32::MAX;
    assert!(matches!(
        world.edit_collider(c, circle(2.0)),
        Err(PhysicsError::RevisionExhausted)
    ));
    world.edit_collider(c, circle(1.0)).unwrap();
    world.destroy_body(id).unwrap();
    assert_valid(&world);
}

fn assert_valid(world: &PhysicsWorld2d) {
    world.state.bodies.assert_valid();
    world.state.colliders.assert_valid();
    let mut linked = 0;
    for (body_id, body) in world.bodies() {
        if let Some(collider_id) = body.collider {
            assert_eq!(world.collider(collider_id).unwrap().body, body_id);
            linked += 1;
        }
    }
    assert_eq!(world.collider_count(), linked);
    for (local, collider) in world.state.colliders.iter() {
        let body = world
            .state
            .bodies
            .get(world.state.bodies.index(collider.body).unwrap());
        assert_eq!(body.collider, Some(local));
    }
}

#[test]
fn deterministic_churn_matches_independent_relationship_map() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let mut expected = HashMap::new();
    let mut seen = Vec::new();
    let mut rng = 0x1020_u64;
    let mut sample = |limit: usize| {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((rng >> 32) as usize) % limit
    };
    world.reserve_bodies(32).unwrap();
    world.reserve_colliders(32).unwrap();
    for tick in 0..4_000 {
        let op = sample(6);
        if seen.is_empty() || op < 2 {
            let x = f64::from(tick);
            let id = world
                .create_body(dynamic(Pose2d {
                    position: [x, 0.0],
                    angle: 0.0,
                }))
                .unwrap();
            assert!(expected.insert(id, (x, None)).is_none());
            seen.push(id);
        } else {
            let id = seen[sample(seen.len())];
            if let Some((_, attached)) = expected.get_mut(&id) {
                match (op, *attached) {
                    (2, None) => *attached = Some(world.attach_collider(id, circle(2.0)).unwrap()),
                    (3, Some(c)) => {
                        world.destroy_collider(c).unwrap();
                        *attached = None;
                        assert!(world.collider(c).is_err());
                    }
                    (4 | 5, old) => {
                        world.destroy_body(id).unwrap();
                        if let Some(c) = old {
                            assert!(world.collider(c).is_err());
                        }
                        expected.remove(&id);
                    }
                    _ => {}
                }
            } else {
                assert!(matches!(
                    world.destroy_body(id),
                    Err(PhysicsError::StaleIdentity)
                ));
            }
        }
        assert_valid(&world);
        assert_eq!(world.body_count(), expected.len());
        for (id, body) in world.bodies() {
            let (x, link) = expected[&id];
            assert_eq!(body.pose.position, [x, 0.0]);
            assert_eq!(body.collider, link);
            assert_eq!(body.inertia, if link.is_some() { 6.0 } else { 7.0 });
        }
    }
}

#[test]
fn user_data_defaults_builder_getters_setters_and_handle_validation() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let mut other = PhysicsWorld2d::new().unwrap();

    // Default user_data is 0 for existing struct-literal and constructor callers.
    let plain_body = world.create_body(dynamic(Pose2d::default())).unwrap();
    let plain_collider = world.attach_collider(plain_body, circle(0.5)).unwrap();
    assert_eq!(world.body_user_data(plain_body).unwrap(), 0);
    assert_eq!(world.body(plain_body).unwrap().user_data, 0);
    assert_eq!(world.collider_user_data(plain_collider).unwrap(), 0);
    assert_eq!(world.collider(plain_collider).unwrap().user_data, 0);
    assert_eq!(world.collider(plain_collider).unwrap().desc.user_data, 0);

    // Builder-style `.with_user_data(u64)` populates initial tags cleanly.
    let tagged_body = world
        .create_body(
            BodyDesc2d::new(
                Pose2d {
                    position: [2.0, 0.0],
                    angle: 0.0,
                },
                BodyMode2d::Static,
            )
            .with_user_data(0xDEAD_BEEF),
        )
        .unwrap();
    let tagged_collider = world
        .attach_collider(tagged_body, circle(1.0).with_user_data(0xCAFE_BABE))
        .unwrap();
    assert_eq!(world.body_user_data(tagged_body).unwrap(), 0xDEAD_BEEF);
    assert_eq!(world.body(tagged_body).unwrap().user_data, 0xDEAD_BEEF);
    assert_eq!(
        world.collider_user_data(tagged_collider).unwrap(),
        0xCAFE_BABE
    );
    assert_eq!(
        world.collider(tagged_collider).unwrap().user_data,
        0xCAFE_BABE
    );
    assert_eq!(
        world.collider(tagged_collider).unwrap().desc.user_data,
        0xCAFE_BABE
    );
    assert!(
        world
            .bodies()
            .any(|(id, state)| id == tagged_body && state.user_data == 0xDEAD_BEEF)
    );

    // Checked setters update user_data in place.
    world.set_body_user_data(plain_body, 101).unwrap();
    world.set_collider_user_data(plain_collider, 202).unwrap();
    assert_eq!(world.body_user_data(plain_body).unwrap(), 101);
    assert_eq!(world.body(plain_body).unwrap().user_data, 101);
    assert_eq!(world.collider_user_data(plain_collider).unwrap(), 202);
    assert_eq!(world.collider(plain_collider).unwrap().user_data, 202);

    // Foreign handles are rejected.
    let foreign_body = other.create_body(dynamic(Pose2d::default())).unwrap();
    let foreign_collider = other.attach_collider(foreign_body, circle(0.5)).unwrap();
    assert!(matches!(
        world.body_user_data(foreign_body),
        Err(PhysicsError::ForeignWorld)
    ));
    assert!(matches!(
        world.set_body_user_data(foreign_body, 1),
        Err(PhysicsError::ForeignWorld)
    ));
    assert!(matches!(
        world.collider_user_data(foreign_collider),
        Err(PhysicsError::ForeignWorld)
    ));
    assert!(matches!(
        world.set_collider_user_data(foreign_collider, 1),
        Err(PhysicsError::ForeignWorld)
    ));

    // Stale handles are rejected.
    world.destroy_collider(plain_collider).unwrap();
    world.destroy_body(plain_body).unwrap();
    assert!(matches!(
        world.body_user_data(plain_body),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        world.set_body_user_data(plain_body, 2),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        world.collider_user_data(plain_collider),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(matches!(
        world.set_collider_user_data(plain_collider, 2),
        Err(PhysicsError::StaleIdentity)
    ));
}

#[test]
fn user_data_preserved_across_snapshots_forks_restores_and_transactions_without_disturbing_revisions_or_replay()
 {
    let build = |with_tags: bool| {
        let mut world = PhysicsWorld2d::new().unwrap();
        let floor_desc = BodyDesc2d {
            pose: Pose2d {
                position: [0.0, -0.5],
                angle: 0.0,
            },
            mode: BodyMode2d::Static,
        };
        let floor = world
            .create_body(if with_tags {
                floor_desc.with_user_data(10)
            } else {
                floor_desc.into()
            })
            .unwrap();
        let floor_col = world
            .attach_collider(
                floor,
                ColliderDesc2d::new(Shape2d::Box {
                    half_extents: [5.0, 0.5],
                })
                .with_user_data(if with_tags { 100 } else { 0 }),
            )
            .unwrap();
        let ball_desc = BodyDesc2d {
            pose: Pose2d {
                position: [0.0, 0.499],
                angle: 0.0,
            },
            mode: BodyMode2d::Dynamic {
                velocity: Velocity2d::default(),
                mass: MassProperties2d {
                    mass: 2.0,
                    bare_inertia: 1.0,
                },
            },
        };
        let ball = world
            .create_body(if with_tags {
                ball_desc.with_user_data(20)
            } else {
                ball_desc.into()
            })
            .unwrap();
        let ball_col = world
            .attach_collider(
                ball,
                ColliderDesc2d::new(Shape2d::Box {
                    half_extents: [0.5, 0.5],
                })
                .with_user_data(if with_tags { 200 } else { 0 }),
            )
            .unwrap();
        (world, floor, floor_col, ball, ball_col)
    };

    let (mut tagged, floor, floor_col, ball, ball_col) = build(true);
    let (mut baseline, _, _, base_ball, _) = build(false);

    // Step twice to populate warm-start cache.
    for _ in 0..2 {
        assert_eq!(tagged.step().unwrap(), baseline.step().unwrap());
    }

    // Mutating user_data directly and via transactions must not bump revisions or disturb warm-start cache.
    let body_row = tagged.body_index(ball).unwrap();
    let col_row = tagged.collider_index(ball_col).unwrap();
    let revs_before = (
        tagged.state.bodies.get(body_row).motion_revision,
        tagged.state.bodies.get(body_row).teleport_revision,
        tagged.state.bodies.get(body_row).mass_revision,
        tagged.state.colliders.get(col_row).shape_revision,
        tagged.state.colliders.get(col_row).policy_revision,
    );

    tagged.set_body_user_data(ball, 21).unwrap();
    tagged.set_collider_user_data(ball_col, 201).unwrap();
    let tx_report = tagged
        .apply_edits(
            &[
                PhysicsEdit2d::Body(
                    ball,
                    BodyPatch2d {
                        user_data: Some(22),
                        ..Default::default()
                    },
                ),
                PhysicsEdit2d::Collider(
                    ball_col,
                    ColliderPatch2d {
                        user_data: Some(202),
                        ..Default::default()
                    },
                ),
            ],
            ClearancePolicy2d::Ignore,
        )
        .unwrap();
    assert_eq!(tx_report.changed_bodies, 1);
    assert_eq!(tx_report.changed_colliders, 1);
    assert_eq!(tagged.body_user_data(ball).unwrap(), 22);
    assert_eq!(tagged.collider_user_data(ball_col).unwrap(), 202);

    // Unrelated transaction edits preserve existing user_data.
    tagged
        .apply_edits(
            &[PhysicsEdit2d::Body(
                ball,
                BodyPatch2d {
                    force: Some(Force2d::default()),
                    ..Default::default()
                },
            )],
            ClearancePolicy2d::Ignore,
        )
        .unwrap();
    assert_eq!(tagged.body_user_data(ball).unwrap(), 22);
    assert_eq!(tagged.collider_user_data(ball_col).unwrap(), 202);

    let revs_after = (
        tagged.state.bodies.get(body_row).motion_revision,
        tagged.state.bodies.get(body_row).teleport_revision,
        tagged.state.bodies.get(body_row).mass_revision,
        tagged.state.colliders.get(col_row).shape_revision,
        tagged.state.colliders.get(col_row).policy_revision,
    );
    assert_eq!(revs_after, revs_before);

    // Stepping after user_data edits remains bit-identical to the untagged baseline (including cache hits).
    for _ in 0..4 {
        let rep_t = tagged.step().unwrap();
        let rep_b = baseline.step().unwrap();
        assert_eq!(rep_t, rep_b);
        assert!(rep_t.cache_hits > 0);
        let st = tagged.body(ball).unwrap();
        let sb = baseline.body(base_ball).unwrap();
        assert_eq!(
            st.pose.position.map(f64::to_bits),
            sb.pose.position.map(f64::to_bits)
        );
        assert_eq!(
            st.velocity.linear.map(f64::to_bits),
            sb.velocity.linear.map(f64::to_bits)
        );
    }

    // Snapshot, fork, and restore all preserve body and collider user_data.
    let snapshot = tagged.capture_snapshot().unwrap();
    let forked = snapshot.fork().unwrap();
    let f_floor = forked.handles.body(floor).unwrap();
    let f_floor_col = forked.handles.collider(floor_col).unwrap();
    let f_ball = forked.handles.body(ball).unwrap();
    let f_ball_col = forked.handles.collider(ball_col).unwrap();
    assert_eq!(forked.world.body_user_data(f_floor).unwrap(), 10);
    assert_eq!(forked.world.collider_user_data(f_floor_col).unwrap(), 100);
    assert_eq!(forked.world.body_user_data(f_ball).unwrap(), 22);
    assert_eq!(forked.world.collider_user_data(f_ball_col).unwrap(), 202);

    tagged.set_body_user_data(ball, 999).unwrap();
    tagged.set_collider_user_data(ball_col, 888).unwrap();
    let restored = tagged.restore_snapshot(&snapshot).unwrap();
    assert_eq!(
        tagged.body_user_data(restored.body(ball).unwrap()).unwrap(),
        22
    );
    assert_eq!(
        tagged
            .collider_user_data(restored.collider(ball_col).unwrap())
            .unwrap(),
        202
    );
}

#[test]
fn root_reexports_expose_ccd_contact_and_sensor_transitions() {
    use crate::physics::{CcdConfig2d, ContactTransition, PhysicsWorld2d, SensorTransition2d};

    let mut world = PhysicsWorld2d::new().unwrap();
    world.set_ccd_config(CcdConfig2d::default()).unwrap();
    assert_ne!(
        ContactTransition::PhysicalBegin,
        ContactTransition::PhysicalEnd
    );
    assert_ne!(SensorTransition2d::Enter, SensorTransition2d::Exit);
}
mod materials_and_impulses;
