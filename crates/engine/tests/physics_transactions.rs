use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};

#[test]
fn indexed_clearance_matches_cold_scan_with_pending_geometry_and_reused_slots() {
    fn scenario(warmed: bool) -> Vec<(Option<usize>, [f64; 2])> {
        let mut world = make([0.0; 2]);
        let mut random = 0x8ab4_1584u64;
        let mut sample = || {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((random >> 32) % 1000) as f64 / 1000.0
        };

        let (edited, _) = add(&mut world, [-5.0, 0.0], disk(0.18), true);
        let (swapped, _) = add(&mut world, [-4.0, 0.0], disk(0.18), true);
        let (pending, pending_collider) = add(&mut world, [-6.0, 0.0], disk(0.21), false);
        let mut ids = vec![pending_collider];
        let (removed, _) = add(&mut world, [-7.0, 0.0], disk(0.4), false);
        for i in 0..2_048 {
            let x = (i % 47) as f64 * 0.62 + sample() * 0.2;
            let y = (i / 47) as f64 * 0.64 + sample() * 0.3;
            let shape = if i % 3 == 0 {
                disk(0.2)
            } else {
                rect(0.12, 0.28)
            };
            let (body, collider) = add(&mut world, [x, y], shape, false);
            world
                .teleport(
                    body,
                    Pose2d {
                        position: [x, y],
                        angle: sample() * 5.0,
                    },
                )
                .unwrap();
            ids.push(collider);
        }
        world.destroy_body(removed).unwrap();
        let (_, replacement) = add(&mut world, [-8.0, 0.0], disk(0.4), false);
        ids.push(replacement);

        let mut outcomes = Vec::new();
        for i in 0..36 {
            if warmed {
                world
                    .query_geometry(
                        GeometryQuery2d::Point {
                            position: [0.0, 0.0],
                            mode: QueryMode2d::Closest,
                        },
                        GeometryFilter2d::default(),
                    )
                    .unwrap();
            }
            let target = match i % 4 {
                0 => [-5.0, 0.0],
                1 => [-4.0, 0.0],
                _ => [sample() * 24.0, sample() * 21.0],
            };
            // In alternating queries the blocker moves out of, or into, the
            // requested location before synchronization can update its leaf.
            world
                .teleport(
                    pending,
                    Pose2d {
                        position: if i % 2 == 0 { [-6.0, 0.0] } else { target },
                        angle: 0.0,
                    },
                )
                .unwrap();
            let original = world.body(edited).unwrap().pose;
            let original_other = world.body(swapped).unwrap().pose;
            let edits = [
                body_edit(edited, |patch| {
                    patch.pose = Some(Pose2d {
                        position: target,
                        angle: 0.3,
                    })
                }),
                body_edit(swapped, |patch| {
                    patch.pose = Some(Pose2d {
                        position: if original.position == target {
                            [-4.0, -0.9]
                        } else {
                            original.position
                        },
                        angle: 0.2,
                    })
                }),
            ];
            let result = world.apply_edits(&edits, CLEARANCE);
            let blocker = match result {
                Ok(_) => None,
                Err(PhysicsEditError2d::Blocked { blocker, .. }) => {
                    assert_eq!(world.body(edited).unwrap().pose, original);
                    assert_eq!(world.body(swapped).unwrap().pose, original_other);
                    Some(ids.iter().position(|&id| id == blocker).unwrap())
                }
                Err(e) => panic!("{e:?}"),
            };
            outcomes.push((blocker, world.body(edited).unwrap().pose.position));
        }
        outcomes
    }

    let cold = scenario(false);
    assert!(cold.iter().any(|(blocker, _)| blocker.is_some()));
    assert!(cold.iter().any(|(blocker, _)| blocker.is_none()));
    assert_eq!(cold, scenario(true));
}

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, BodyPatch2d, ClearancePolicy2d, ColliderDesc2d, ColliderId,
    ColliderPatch2d, Force2d, MassProperties2d, PhysicsEdit2d, PhysicsEditError2d, PhysicsError,
    PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
};

const CLEARANCE: ClearancePolicy2d = ClearancePolicy2d::Require {
    allow_touching: true,
    include_sensors: false,
    respect_filters: true,
};

fn make(gravity: [f64; 2]) -> PhysicsWorld2d {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity,
        ..Default::default()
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

fn add(
    w: &mut PhysicsWorld2d,
    position: [f64; 2],
    shape: Shape2d,
    dynamic: bool,
) -> (BodyId, ColliderId) {
    let body = w
        .create_body(BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.0,
            },
            mode: if dynamic {
                BodyMode2d::Dynamic {
                    velocity: Velocity2d::default(),
                    mass: MassProperties2d {
                        mass: 1.0,
                        bare_inertia: 1.0,
                    },
                }
            } else {
                BodyMode2d::Static
            },
        })
        .unwrap();
    let collider = w.attach_collider(body, ColliderDesc2d::new(shape)).unwrap();
    (body, collider)
}

fn body_edit(id: BodyId, build: impl FnOnce(&mut BodyPatch2d)) -> PhysicsEdit2d {
    let mut patch = BodyPatch2d::default();
    build(&mut patch);
    PhysicsEdit2d::Body(id, patch)
}

fn collider_edit(id: ColliderId, build: impl FnOnce(&mut ColliderPatch2d)) -> PhysicsEdit2d {
    let mut patch = ColliderPatch2d::default();
    build(&mut patch);
    PhysicsEdit2d::Collider(id, patch)
}

#[test]
fn transform_mass_radius_and_material_in_place_then_resolve() {
    let mut w = make([0.0; 2]);
    let (ball, collider) = add(&mut w, [-1.8, 0.0], disk(0.1), true);
    add(&mut w, [0.0; 2], rect(0.1, 1.0), false);
    w.set_velocity(
        ball,
        Velocity2d {
            linear: [150.0, 0.0],
            angular: 7.0,
        },
    )
    .unwrap();
    let mut desc = w.collider(collider).unwrap().desc;
    desc.shape = disk(0.3);
    desc.material.friction = 0.0;
    desc.material.restitution = 0.75;
    let report = w
        .apply_edits(
            &[
                body_edit(ball, |p| {
                    p.mass = Some(MassProperties2d {
                        mass: 4.0,
                        bare_inertia: 222.0,
                    });
                    p.ccd = Some(true);
                }),
                collider_edit(collider, |p| p.desc = Some(desc)),
            ],
            CLEARANCE,
        )
        .unwrap();
    assert_eq!((report.changed_bodies, report.changed_colliders), (1, 1));
    assert_eq!(w.collider(collider).unwrap().body, ball);
    assert_eq!(w.body(ball).unwrap().inertia, 0.18);
    assert_eq!(
        w.body(ball).unwrap().velocity,
        Velocity2d {
            linear: [150.0, 0.0],
            angular: 7.0
        }
    );
    assert!(w.body_ccd_enabled(ball).unwrap());
    w.step().unwrap();
    let hit = w.ccd_impact_batches().last().unwrap().impacts[0];
    assert!((hit.fraction - 1.4 / 2.5).abs() < 1e-13);
    assert_eq!(hit.material.restitution, 0.75);
    assert_eq!(w.body(ball).unwrap().velocity.linear, [-112.5, 0.0]);
}

#[test]
fn late_invalid_and_blocked_edits_preserve_state_observations_and_identity() {
    let mut w = make([0.0, -9.81]);
    let (_, floor) = add(&mut w, [0.0, -0.5], rect(3.0, 0.5), false);
    let (ball, collider) = add(&mut w, [0.0, 0.2], disk(0.2), true);
    let (other, _) = add(&mut w, [2.0, 1.0], disk(0.15), true);
    w.set_contact_tracking(true);
    w.set_detailed_contact_tracking(true);
    for _ in 0..12 {
        w.step().unwrap();
    }
    let snapshot = w.capture_snapshot().unwrap();
    let before = w.body(ball).unwrap();
    let second = w.body(other).unwrap();
    let mut desc = w.collider(collider).unwrap().desc;
    desc.shape = disk(0.85);
    let edits = [
        body_edit(ball, |p| {
            p.force = Some(Force2d {
                linear: [10.0, 3.0],
                torque: 1.0,
            });
            p.mass = Some(MassProperties2d {
                mass: 3.0,
                bare_inertia: 1.0,
            });
            p.ccd = Some(true);
        }),
        collider_edit(collider, |p| p.desc = Some(desc)),
        body_edit(other, |p| {
            p.pose = Some(Pose2d {
                position: [f64::NAN, 1.0],
                angle: 0.0,
            })
        }),
    ];
    assert!(matches!(
        w.apply_edits(&edits, CLEARANCE),
        Err(PhysicsEditError2d::Operation {
            index: 2,
            cause: PhysicsError::InvalidNumber(_)
        })
    ));
    assert!(matches!(w.apply_edits(&edits[..2], CLEARANCE),
        Err(PhysicsEditError2d::Blocked { edited, blocker }) if edited == collider && blocker == floor));
    assert_eq!(w.body(ball).unwrap(), before);
    assert_eq!(w.body(other).unwrap(), second);
    assert!(!w.body_ccd_enabled(ball).unwrap());
    assert_eq!(w.completed_ticks(), 12);
    assert_eq!(w.detailed_contact_batches().last().unwrap().tick, 12);
    let mut reference = snapshot.fork().unwrap();
    let mapped = reference.handles.body(ball).unwrap();
    for _ in 0..30 {
        let a = w.step().unwrap();
        let b = reference.world.step().unwrap();
        assert!(a.cache_hits > 0);
        assert_eq!(a.cache_hits, b.cache_hits);
        assert_eq!(
            w.body(ball).unwrap().pose,
            reference.world.body(mapped).unwrap().pose
        );
        assert_eq!(
            w.body(ball).unwrap().velocity,
            reference.world.body(mapped).unwrap().velocity
        );
    }
}

#[test]
fn clearance_checks_final_multi_body_geometry_and_immediate_query() {
    let mut w = make([0.0; 2]);
    let (a, ca) = add(&mut w, [-1.0, 0.0], disk(0.4), true);
    let (b, cb) = add(&mut w, [1.0, 0.0], disk(0.4), true);
    let pose = |x| {
        Some(Pose2d {
            position: [x, 0.0],
            angle: 0.0,
        })
    };
    let point = GeometryQuery2d::Point {
        position: [1.0, 0.0],
        mode: QueryMode2d::All,
    };
    assert_eq!(
        w.query_geometry(point, GeometryFilter2d::default())
            .unwrap()
            .hits[0]
            .collider,
        cb
    );
    let report = w
        .apply_edits(
            &[
                body_edit(a, |p| p.pose = pose(1.0)),
                body_edit(b, |p| p.pose = pose(-1.0)),
            ],
            CLEARANCE,
        )
        .unwrap();
    assert_eq!(report.changed_bodies, 2);
    assert_eq!(
        w.query_geometry(point, GeometryFilter2d::default())
            .unwrap()
            .hits[0]
            .collider,
        ca
    );
    assert!(
        matches!(w.apply_edits(&[body_edit(b, |p| p.pose = pose(1.0))], CLEARANCE),
        Err(PhysicsEditError2d::Blocked { edited, blocker }) if edited == cb && blocker == ca)
    );
    assert_eq!(
        w.query_geometry(point, GeometryFilter2d::default())
            .unwrap()
            .hits[0]
            .collider,
        ca
    );
}

#[test]
fn final_sensor_classification_and_repeated_properties_compose() {
    let mut w = make([0.0; 2]);
    let (a, ca) = add(&mut w, [1.0, 0.0], disk(0.4), true);
    let mut desc = w.collider(ca).unwrap().desc;
    desc.sensor = true;
    let pose = Pose2d {
        position: [3.0, 0.0],
        angle: 0.5,
    };
    w.apply_edits(
        &[
            collider_edit(ca, |p| p.continuous_sensor = Some(true)),
            body_edit(a, |p| {
                p.pose = Some(Pose2d {
                    position: [f64::NAN, 0.0],
                    angle: 0.0,
                })
            }),
            collider_edit(ca, |p| p.desc = Some(desc)),
            body_edit(a, |p| p.pose = Some(pose)),
        ],
        CLEARANCE,
    )
    .unwrap();
    assert!(w.sensor_continuous_enabled(ca).unwrap());
    assert_eq!(w.body(a).unwrap().pose, pose);
    desc.sensor = false;
    assert!(
        w.apply_edits(
            &[collider_edit(ca, |p| {
                p.desc = Some(desc);
                p.continuous_sensor = Some(true);
            })],
            ClearancePolicy2d::Ignore
        )
        .is_err()
    );
    assert!(w.sensor_continuous_enabled(ca).unwrap());
    w.apply_edits(
        &[collider_edit(ca, |p| p.desc = Some(desc))],
        ClearancePolicy2d::Ignore,
    )
    .unwrap();
    assert!(!w.sensor_continuous_enabled(ca).unwrap());
}

#[test]
fn no_op_is_clean_and_forks_reject_stale_or_foreign_handles() {
    let mut w = make([0.0; 2]);
    let (a, ca) = add(&mut w, [1.0, 0.0], disk(0.4), true);
    let pose = w.body(a).unwrap().pose;
    let desc = w.collider(ca).unwrap().desc;
    let query = GeometryQuery2d::Point {
        position: [1.0, 0.0],
        mode: QueryMode2d::All,
    };
    w.query_geometry(query, GeometryFilter2d::default())
        .unwrap();
    let report = w
        .apply_edits(
            &[
                body_edit(a, |p| p.pose = Some(pose)),
                collider_edit(ca, |p| p.desc = Some(desc)),
            ],
            CLEARANCE,
        )
        .unwrap();
    assert_eq!(
        report.changed_bodies + report.changed_colliders + report.clearance_checks,
        0
    );
    assert!(
        !w.query_geometry(query, GeometryFilter2d::default())
            .unwrap()
            .stats
            .synchronized
    );
    let snapshot = w.capture_snapshot().unwrap();
    let mut branch = snapshot.fork().unwrap();
    let mapped = branch.handles.body(a).unwrap();
    assert!(matches!(
        branch.world.apply_edits(&[body_edit(a, |_| {})], CLEARANCE),
        Err(PhysicsEditError2d::Operation {
            cause: PhysicsError::ForeignWorld,
            ..
        })
    ));
    branch
        .world
        .apply_edits(
            &[body_edit(mapped, |p| p.pose = Some(Pose2d::default()))],
            CLEARANCE,
        )
        .unwrap();
    assert_eq!(w.body(a).unwrap().pose, pose);
    branch.world.destroy_body(mapped).unwrap();
    assert!(matches!(
        branch
            .world
            .apply_edits(&[body_edit(mapped, |_| {})], CLEARANCE),
        Err(PhysicsEditError2d::Operation {
            cause: PhysicsError::StaleIdentity,
            ..
        })
    ));
    let restored = w.restore_snapshot(&snapshot).unwrap();
    assert_eq!(w.body(restored.body(a).unwrap()).unwrap().pose, pose);
}

#[test]
fn editing_geometry_ends_active_contact_and_updates_bounds() {
    use gamorama5000_engine::physics::events::ContactEndReason2d;
    let mut w = make([0.0, -9.81]);
    add(&mut w, [0.0, -0.5], rect(3.0, 0.5), false);
    let (a, ca) = add(&mut w, [0.0, 0.4], rect(0.4, 0.4), true);
    w.set_detailed_contact_tracking(true);
    w.step().unwrap();
    assert!(w.step().unwrap().cache_hits > 0);
    let mut desc = w.collider(ca).unwrap().desc;
    desc.shape = rect(0.2, 0.2);
    let mut pose = w.body(a).unwrap().pose;
    pose.position[1] = 2.0;
    w.apply_edits(
        &[
            body_edit(a, |p| p.pose = Some(pose)),
            collider_edit(ca, |p| p.desc = Some(desc)),
        ],
        CLEARANCE,
    )
    .unwrap();
    assert!(w.collider_bounds(ca).unwrap().min[1] > 1.79);
    assert_eq!(w.step().unwrap().cache_hits, 0);
    assert_eq!(
        w.detailed_contact_batches().last().unwrap().ended[0].reason,
        ContactEndReason2d::GeometryChanged
    );
}

#[test]
fn clearance_options_and_material_only_index_preservation() {
    let mut w = make([0.0; 2]);
    let (a, ca) = add(&mut w, [-2.0, 0.0], disk(0.25), true);
    let (_, cb) = add(&mut w, [0.0; 2], disk(0.25), false);
    let touching = [body_edit(a, |p| {
        p.pose = Some(Pose2d {
            position: [-0.5, 0.0],
            angle: 0.0,
        })
    })];
    let strict = ClearancePolicy2d::Require {
        allow_touching: false,
        include_sensors: false,
        respect_filters: true,
    };
    assert!(matches!(
        w.apply_edits(&touching, strict),
        Err(PhysicsEditError2d::Blocked { .. })
    ));
    w.apply_edits(&touching, CLEARANCE).unwrap();
    let query = GeometryQuery2d::Point {
        position: [-0.5, 0.0],
        mode: QueryMode2d::All,
    };
    w.query_geometry(query, GeometryFilter2d::default())
        .unwrap();
    let mut desc = w.collider(ca).unwrap().desc;
    desc.material.friction = 0.89;
    w.apply_edits(&[collider_edit(ca, |p| p.desc = Some(desc))], CLEARANCE)
        .unwrap();
    assert!(
        !w.query_geometry(query, GeometryFilter2d::default())
            .unwrap()
            .stats
            .synchronized
    );
    let mut sensor = w.collider(cb).unwrap().desc;
    sensor.sensor = true;
    sensor.filter.mask = 0;
    let overlap = [
        body_edit(a, |p| p.pose = Some(Pose2d::default())),
        collider_edit(cb, |p| p.desc = Some(sensor)),
    ];
    let obstacles = ClearancePolicy2d::Require {
        allow_touching: true,
        include_sensors: true,
        respect_filters: false,
    };
    assert!(w.apply_edits(&overlap, obstacles).is_err());
    let filtered = ClearancePolicy2d::Require {
        allow_touching: true,
        include_sensors: true,
        respect_filters: true,
    };
    w.apply_edits(&overlap, filtered).unwrap();
}

#[test]
fn cold_batch_matches_ordered_blockers_and_warm_results() {
    type Outcome = (Option<(usize, usize)>, Vec<Pose2d>);
    fn scenario(warm: bool) -> Vec<Outcome> {
        let mut w = make([0.; 2]);
        let ids: Vec<_> = (0..48)
            .map(|i| {
                add(
                    &mut w,
                    [i as f64, 0.],
                    if i % 2 == 0 {
                        disk(0.25)
                    } else {
                        rect(0.25, 0.25)
                    },
                    true,
                )
            })
            .collect();
        let mut seed = 7654321u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 12) as f64 / 1048576.
        };
        let mut outcomes = vec![];
        for iter in 0..160 {
            if warm {
                w.query_geometry(
                    GeometryQuery2d::Point {
                        position: [0., 0.],
                        mode: QueryMode2d::All,
                    },
                    GeometryFilter2d::default(),
                )
                .unwrap();
            }
            let poses = |w: &PhysicsWorld2d| {
                ids.iter()
                    .map(|&(b, _)| w.body(b).unwrap().pose)
                    .collect::<Vec<_>>()
            };
            let before = poses(&w);
            let mut edits = Vec::new();
            for (i, &(body, collider)) in ids[..32].iter().enumerate() {
                let x = match (iter % 5, i) {
                    (0, 0) => 32.,
                    (1, 0) => 1.,
                    (2, 0) => 0.5,
                    _ => i as f64 + 0.2 * next(),
                };
                let pose = Pose2d {
                    position: [x, 0.],
                    angle: if iter % 5 == 2 { 0. } else { next() * 3. },
                };
                edits.push(body_edit(body, |p| p.pose = Some(pose)));
                if i % 7 == 0 {
                    let mut desc = ColliderDesc2d::new(if iter % 2 == 0 {
                        disk(0.25)
                    } else {
                        rect(0.26, 0.22)
                    });
                    desc.sensor = iter % 11 == 0;
                    edits.push(collider_edit(collider, |p| p.desc = Some(desc)));
                }
            }
            let policy = ClearancePolicy2d::Require {
                allow_touching: iter % 2 == 0,
                include_sensors: iter % 3 == 0,
                respect_filters: iter % 4 == 0,
            };
            let blocker = match w.apply_edits(&edits, policy) {
                Ok(report) => {
                    if !warm {
                        assert!(report.bounds_rejections > 100);
                    }
                    None
                }
                Err(PhysicsEditError2d::Blocked { edited, blocker }) => {
                    assert_eq!(poses(&w), before);
                    let index = |c| ids.iter().position(|&(_, id)| id == c).unwrap();
                    Some((index(edited), index(blocker)))
                }
                other => panic!("{other:?}"),
            };
            outcomes.push((blocker, poses(&w)));
        }
        outcomes
    }
    let cold = scenario(false);
    assert!(cold.iter().any(|x| x.0.is_some()) && cold.iter().any(|x| x.0.is_none()));
    assert_eq!(cold, scenario(true));
}
