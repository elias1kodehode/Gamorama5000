use super::*;
use crate::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, Shape2d, Velocity2d,
};

const CIRCLE: Shape2d = Shape2d::Circle { radius: 0.5 };
const BOX: Shape2d = Shape2d::Box {
    half_extents: [0.5; 2],
};

fn create_body(
    world: &mut PhysicsWorld2d,
    kind: BodyKind,
    position: [f64; 2],
    angle: f64,
) -> BodyId {
    let mode = match kind {
        BodyKind::Static => BodyMode2d::Static,
        BodyKind::Kinematic => BodyMode2d::Kinematic {
            velocity: Velocity2d::default(),
        },
        BodyKind::Dynamic => BodyMode2d::Dynamic {
            velocity: Velocity2d::default(),
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        },
    };
    world
        .create_body(BodyDesc2d {
            pose: Pose2d { position, angle },
            mode,
        })
        .unwrap()
}

fn create(
    world: &mut PhysicsWorld2d,
    kind: BodyKind,
    position: [f64; 2],
    shape: Shape2d,
) -> (BodyId, ColliderId) {
    let id = create_body(world, kind, position, 0.0);
    (
        id,
        world
            .attach_collider(id, ColliderDesc2d::new(shape))
            .unwrap(),
    )
}

fn eligible_expected(a: BodyKind, b: BodyKind, sensor: bool) -> bool {
    const SOLID: [[bool; 3]; 3] = [
        [false, false, true],
        [false, false, true],
        [true, true, true],
    ];
    const SENSOR: [[bool; 3]; 3] = [[false, true, true], [true, true, true], [true, true, true]];
    let index = |kind| match kind {
        BodyKind::Static => 0,
        BodyKind::Kinematic => 1,
        BodyKind::Dynamic => 2,
    };
    (if sensor { SENSOR } else { SOLID })[index(a)][index(b)]
}

fn exhaustive(world: &PhysicsWorld2d) -> Vec<ColliderPair> {
    // Build from authoritative records, without looking at the derived cache
    // or calling the production eligibility function.
    let rows: Vec<_> = world
        .bodies()
        .filter_map(|(owner, b)| {
            let id = b.collider?;
            let c = world.collider(id).unwrap().desc;
            Some((
                owner,
                id,
                b.kind,
                c,
                geometry::shape(b.pose, c.shape).unwrap().aabb(),
            ))
        })
        .collect();
    let mut pairs = Vec::new();
    for (i, &(owner_a, id_a, kind_a, a, bounds_a)) in rows.iter().enumerate() {
        for &(owner_b, id_b, kind_b, b, bounds_b) in &rows[i + 1..] {
            if owner_a != owner_b
                && a.filter.category & b.filter.mask != 0
                && b.filter.category & a.filter.mask != 0
                && eligible_expected(kind_a, kind_b, a.sensor || b.sensor)
                && bounds_a.overlaps(bounds_b)
            {
                pairs.push(ColliderPair {
                    a: id_a.min(id_b),
                    b: id_a.max(id_b),
                });
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

fn verify(world: &mut PhysicsWorld2d) -> CollisionStats {
    let expected = exhaustive(world);
    let out = world.detect_collisions().unwrap();
    assert_eq!(out.candidates, expected);
    assert!(out.candidates.windows(2).all(|p| p[0] < p[1]));
    assert!(out.contacts.windows(2).all(|p| p[0].pair < p[1].pair));
    assert_eq!(
        out.stats.candidates,
        out.stats.narrow_rejections + out.contacts.len()
    );
    assert_eq!(
        out.stats.points,
        out.contacts.iter().map(|c| c.points().len()).sum::<usize>()
    );
    let stats = out.stats;
    world.detection.validate(&world.state).unwrap();
    stats
}

#[test]
fn complete_kind_sensor_and_reciprocal_filter_matrix() {
    let kinds = [BodyKind::Static, BodyKind::Kinematic, BodyKind::Dynamic];
    for a in kinds {
        for b in kinds {
            for sensor_a in [false, true] {
                for sensor_b in [false, true] {
                    let mut world = PhysicsWorld2d::new().unwrap();
                    let (_, ca) = create(&mut world, a, [0.0; 2], CIRCLE);
                    let (_, cb) = create(&mut world, b, [0.5, 0.0], CIRCLE);
                    let mut first = world.collider(ca).unwrap().desc;
                    let mut second = world.collider(cb).unwrap().desc;
                    first.sensor = sensor_a;
                    second.sensor = sensor_b;
                    first.filter = CollisionFilter2d {
                        category: 1,
                        mask: 2,
                    };
                    second.filter = CollisionFilter2d {
                        category: 2,
                        mask: 1,
                    };
                    world.edit_collider(ca, first).unwrap();
                    world.edit_collider(cb, second).unwrap();
                    let result = world.detect_collisions().unwrap();
                    let expected = eligible_expected(a, b, sensor_a || sensor_b);
                    assert_eq!(result.contacts.len(), usize::from(expected));
                    if let Some(c) = result.contacts.first() {
                        assert_eq!(
                            c.kind,
                            if sensor_a || sensor_b {
                                ContactKind::Sensor
                            } else {
                                ContactKind::Physical
                            }
                        );
                    }
                    for masked in [ca, cb] {
                        let mut desc = world.collider(masked).unwrap().desc;
                        desc.filter.mask = 0;
                        world.edit_collider(masked, desc).unwrap();
                        let report = verify(&mut world);
                        assert_eq!(report.candidates, 0);
                        assert_eq!(report.geometry_updates, 0);
                        world
                            .edit_collider(masked, if masked == ca { first } else { second })
                            .unwrap();
                    }
                }
            }
        }
    }
}

#[test]
fn geometry_handoff_is_authoritative_and_covers_contacts_and_rejections() {
    let mut world = PhysicsWorld2d::new().unwrap();
    assert_eq!(verify(&mut world).node_visits, 0);
    create_body(&mut world, BodyKind::Dynamic, [0.0, 9.0], 0.0);
    let (a, ca) = create(&mut world, BodyKind::Dynamic, [0.0, 0.0], CIRCLE);
    assert!(verify(&mut world).initial_build);
    let (b, cb) = create(&mut world, BodyKind::Kinematic, [0.9, 0.9], CIRCLE);
    let (_floor, cf) = create(&mut world, BodyKind::Static, [10.0, 0.0], BOX);
    let (box_body, ct) = create(&mut world, BodyKind::Dynamic, [10.0, 1.0], BOX);
    let (disk, cd) = create(&mut world, BodyKind::Dynamic, [20.0, 0.0], CIRCLE);
    let (rot, cr) = create(&mut world, BodyKind::Static, [20.75, 0.0], BOX);
    world
        .teleport(
            rot,
            Pose2d {
                position: [20.75, 0.0],
                angle: 0.3,
            },
        )
        .unwrap();
    let before = world.bodies().collect::<Vec<_>>();
    let colliders = [ca, cb, cf, ct, cd, cr].map(|id| world.collider(id).unwrap());
    let report = world.detect_collisions().unwrap();
    assert_eq!(report.stats.narrow_rejections, 1);
    assert_eq!(report.contacts.len(), 2);
    assert_eq!(report.contacts[0].pair, ColliderPair { a: cf, b: ct });
    assert_eq!(report.contacts[0].normal, [0.0, 1.0]);
    assert_eq!(report.contacts[0].points().len(), 2);
    assert!(
        report.contacts[0]
            .points()
            .iter()
            .all(|p| p.separation == 0.0 && p.witness_a == p.witness_b)
    );
    assert_eq!(report.contacts[1].pair, ColliderPair { a: cd, b: cr });
    let saved = report.contacts.to_vec();
    assert_eq!(world.bodies().collect::<Vec<_>>(), before);
    assert_eq!(
        [ca, cb, cf, ct, cd, cr].map(|id| world.collider(id).unwrap()),
        colliders
    );
    let again = world.detect_collisions().unwrap();
    assert_eq!(again.stats.geometry_updates, 0);
    assert_eq!(again.contacts, saved);

    world
        .teleport(
            b,
            Pose2d {
                position: [0.9, 0.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(verify(&mut world).physical_manifolds, 3);
    world
        .teleport(
            box_body,
            Pose2d {
                position: [10.0, 0.8],
                angle: 0.2,
            },
        )
        .unwrap();
    assert_eq!(verify(&mut world).physical_manifolds, 3);
    world
        .set_velocity(
            a,
            Velocity2d {
                linear: [6.0, 0.0],
                angular: 3.0,
            },
        )
        .unwrap();
    assert_eq!(verify(&mut world).geometry_updates, 0);
    world
        .teleport(
            disk,
            Pose2d {
                position: [99_999.0, 0.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(verify(&mut world).escaped_reinsertions, 1);

    // Corners of a rotated box must be enclosed by the conservative AABB.
    let pose = Pose2d {
        position: [100_000.0, -100_000.0],
        angle: 0.31,
    };
    let bounds = geometry::shape(
        pose,
        Shape2d::Box {
            half_extents: [99.0, 0.005],
        },
    )
    .unwrap()
    .aabb();
    let (s, c) = pose.angle.sin_cos();
    for dx in [-99.0, 99.0] {
        for dy in [-0.005, 0.005] {
            assert!(bounds.contains(geometry::Vec2::new(
                pose.position[0] + (c * dx - s * dy),
                pose.position[1] + (s * dx + c * dy)
            )));
        }
    }
}

#[test]
fn same_live_identities_survive_dense_swaps_and_tree_history() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (dummy, c) = create(&mut world, BodyKind::Static, [100.0; 2], BOX);
    let (a, ca) = create(&mut world, BodyKind::Dynamic, [0.0; 2], BOX);
    let (b, cb) = create(&mut world, BodyKind::Dynamic, [0.65, 0.1], BOX);
    let (d, cd) = create(&mut world, BodyKind::Dynamic, [0.85, -0.25], CIRCLE);
    let first = world.detect_collisions().unwrap().contacts.to_vec();
    world.destroy_body(dummy).unwrap();
    assert_eq!(world.detect_collisions().unwrap().contacts, first);
    world.detection = Detection::default();
    assert_eq!(world.detect_collisions().unwrap().contacts, first);
    world.detection.validate(&world.state).unwrap();
    for id in [a, b, d] {
        world.destroy_body(id).unwrap();
    }
    assert_eq!(verify(&mut world).live_nodes, 0);
    let (_, fresh) = create(&mut world, BodyKind::Dynamic, [0.0; 2], BOX);
    assert_ne!(fresh, ca);
    assert_ne!(fresh, cb);
    assert_ne!(fresh, cd);
    assert_ne!(fresh, c);
    assert!(!verify(&mut world).initial_build);
    assert!(matches!(
        world.collider(c),
        Err(PhysicsError::StaleIdentity)
    ));
}

#[test]
fn escaped_retained_and_shrunk_bounds_use_incremental_maintenance() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (large, c) = create(
        &mut world,
        BodyKind::Dynamic,
        [0.0; 2],
        Shape2d::Circle { radius: 90.0 },
    );
    create(&mut world, BodyKind::Static, [50.0, 0.0], BOX);
    assert!(verify(&mut world).initial_build);
    world
        .teleport(
            large,
            Pose2d {
                position: [0.01, 0.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(verify(&mut world).retained_bounds, 1);
    world.edit_collider(c, ColliderDesc2d::new(CIRCLE)).unwrap();
    assert_eq!(verify(&mut world).shrink_reinsertions, 1);
    world
        .teleport(
            large,
            Pose2d {
                position: [52.0, 0.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(verify(&mut world).escaped_reinsertions, 1);
}

#[test]
fn bounded_passes_publish_nothing_on_failure_and_recover() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (first, c) = create(&mut world, BodyKind::Dynamic, [0.0; 2], CIRCLE);
    for i in 1..4 {
        create(
            &mut world,
            BodyKind::Dynamic,
            [f64::from(i) * 0.1, 0.0],
            CIRCLE,
        );
    }
    let saved = world.bodies().collect::<Vec<_>>();
    assert_eq!(verify(&mut world).candidates, 6);
    for (limits, label) in [
        (
            Limits {
                candidates: 1,
                ..Limits::default()
            },
            "candidate pairs",
        ),
        (
            Limits {
                visits: 2,
                ..Limits::default()
            },
            "tree node visits",
        ),
        (
            Limits {
                raw: 1,
                ..Limits::default()
            },
            "raw leaf encounters",
        ),
        (
            Limits {
                manifolds: 1,
                ..Limits::default()
            },
            "contact manifolds",
        ),
        (
            Limits {
                points: 1,
                ..Limits::default()
            },
            "contact points",
        ),
    ] {
        assert!(
            matches!(world.detect(false,limits),Err(PhysicsError::CollisionLimit(s)) if s==label)
        );
        assert!(world.detection.candidates.is_empty() && world.detection.contacts.is_empty());
        assert_eq!(world.bodies().collect::<Vec<_>>(), saved);
        assert!(!verify(&mut world).initial_build);
    }
    let row = world.body_index(first).unwrap();
    world.state.bodies.get_mut(row).pose.position[0] = f64::NAN;
    assert!(matches!(
        world.detect_collisions(),
        Err(PhysicsError::CollisionGeometry(_))
    ));
    assert!(world.detection.slots.is_empty());
    world.state.bodies.get_mut(row).pose = Pose2d::default();
    assert!(verify(&mut world).initial_build);

    world.detection.slots[c.local.slot() as usize]
        .as_mut()
        .unwrap()
        .leaf = NONE;
    assert!(world.detection.validate(&world.state).is_err());
    world
        .teleport(
            first,
            Pose2d {
                position: [0.1, 0.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert!(matches!(
        world.detect_collisions(),
        Err(PhysicsError::CollisionIntegrity(_))
    ));
    assert!(verify(&mut world).initial_build);
}

#[test]
fn seeded_churn_matches_exhaustive_reference_after_every_change() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let mut entries = Vec::new();
    let mut seed = 0x007c_51ef_u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize % n
    };
    let kinds = [BodyKind::Static, BodyKind::Kinematic, BodyKind::Dynamic];
    for step in 0..360 {
        let pos = [next(61) as f64 / 3.0 - 10.0, next(61) as f64 / 3.0 - 10.0];
        if entries.is_empty() || (entries.len() < 160 && (step < 100 || next(4) == 0)) {
            let shape = if next(2) == 0 { CIRCLE } else { BOX };
            entries.push(create(&mut world, kinds[next(3)], pos, shape));
        } else {
            let index = next(entries.len());
            let (id, c) = entries[index];
            match next(4) {
                0 => {
                    world.destroy_body(id).unwrap();
                    entries.swap_remove(index);
                }
                1 => world
                    .teleport(
                        id,
                        Pose2d {
                            position: pos,
                            angle: next(19) as f64 / 6.0,
                        },
                    )
                    .unwrap(),
                2 => {
                    let mut desc = world.collider(c).unwrap().desc;
                    desc.shape = Shape2d::Circle {
                        radius: 0.005 + next(20) as f64 / 3.0,
                    };
                    desc.sensor = next(3) == 0;
                    desc.filter = CollisionFilter2d {
                        category: 1 << next(2),
                        mask: next(4) as u16,
                    };
                    world.edit_collider(c, desc).unwrap();
                }
                _ => {
                    world.destroy_collider(c).unwrap();
                    entries[index].1 = world.attach_collider(id, ColliderDesc2d::new(BOX)).unwrap();
                    assert!(world.collider(c).is_err());
                }
            }
        }
        verify(&mut world);
    }
}

#[test]
fn dense_bulk_has_all_unordered_pairs_and_replays_across_worlds() {
    fn dense_world() -> PhysicsWorld2d {
        let mut w = PhysicsWorld2d::new().unwrap();
        for _ in 0..128 {
            create(&mut w, BodyKind::Dynamic, [0.0; 2], CIRCLE);
        }
        w
    }
    let mut a = dense_world();
    let mut b = dense_world();
    assert_eq!(verify(&mut a).candidates, 128 * 127 / 2);
    let a = a.detect_collisions().unwrap();
    let b = b.detect_collisions().unwrap();
    assert_ne!(a.candidates[0], b.candidates[0]);
    assert_eq!(a.contacts.len(), b.contacts.len());
    for (a, b) in a.contacts.iter().zip(b.contacts) {
        assert_eq!(
            [a.pair.a.local, a.pair.b.local],
            [b.pair.a.local, b.pair.b.local]
        );
        assert_eq!(a.normal, b.normal);
        assert_eq!(a.points(), b.points());
    }
}

#[test]
fn unwind_during_detection_and_query_refresh_preserves_detection_and_dirty_state() {
    use crate::physics::query::{
        GeometryFilter2d, GeometryQuery2d, QueryFilter, QueryMode2d, SpatialQuery,
    };

    let mut world = PhysicsWorld2d::new().unwrap();
    let (a, ca) = create(&mut world, BodyKind::Dynamic, [0.0, 0.0], CIRCLE);
    let (_, cb) = create(&mut world, BodyKind::Static, [0.5, 0.0], CIRCLE);
    assert_eq!(world.detect_collisions().unwrap().contacts.len(), 1);
    assert!(world.detection.initialized);
    let live_slots = world.detection.slots.iter().filter(|s| s.is_some()).count();
    assert_eq!(live_slots, 2);

    // Teleporting marks the collider dirty for incremental refresh.
    world
        .teleport(
            a,
            Pose2d {
                position: [0.25, 0.0],
                angle: 0.0,
            },
        )
        .unwrap();
    assert_eq!(world.detection.dirty.as_slice(), &[ca.local]);

    // Unwinding inside detect_collisions() must preserve Detection and dirty entries.
    world.detection.panic_on_refresh = true;
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = world.detect_collisions();
    }));
    assert!(unwound.is_err());
    assert!(world.detection.initialized);
    assert_eq!(
        world.detection.slots.iter().filter(|s| s.is_some()).count(),
        2
    );
    assert_eq!(world.detection.dirty.as_slice(), &[ca.local]);

    // Unwinding inside query() / sync_query() must also preserve Detection and dirty entries.
    world.detection.panic_on_refresh = true;
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = world.query(SpatialQuery::Point([0.25, 0.0]), QueryFilter::default());
    }));
    assert!(unwound.is_err());
    assert!(world.detection.initialized);
    assert_eq!(
        world.detection.slots.iter().filter(|s| s.is_some()).count(),
        2
    );
    assert_eq!(world.detection.dirty.as_slice(), &[ca.local]);

    // Normal spatial query, geometry query, and collision detection recover cleanly.
    let spatial = world
        .query(SpatialQuery::Point([0.25, 0.0]), QueryFilter::default())
        .unwrap();
    assert_eq!(spatial.hits.len(), 2);
    let geom = world
        .query_geometry(
            GeometryQuery2d::Point {
                position: [0.25, 0.0],
                mode: QueryMode2d::All,
            },
            GeometryFilter2d::default(),
        )
        .unwrap();
    assert_eq!(geom.hits.len(), 2);
    let detected = world.detect_collisions().unwrap();
    assert_eq!(detected.contacts.len(), 1);
    assert_eq!(detected.contacts[0].pair, ColliderPair { a: ca, b: cb });
    world.detection.validate(&world.state).unwrap();
}
