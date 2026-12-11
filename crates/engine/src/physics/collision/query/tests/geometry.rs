use super::*;

fn pose(position: [f64; 2], angle: f64) -> Pose2d {
    Pose2d { position, angle }
}

fn sweep(start: [f64; 2], shape: Shape2d, angle: f64, translation: [f64; 2]) -> GeometryQuery2d {
    GeometryQuery2d::Cast {
        pose: pose(start, angle),
        shape,
        translation,
        mode: QueryMode2d::All,
    }
}

fn overlap(position: [f64; 2], shape: Shape2d, angle: f64) -> GeometryQuery2d {
    GeometryQuery2d::Overlap {
        pose: pose(position, angle),
        shape,
    }
}

fn impacts(w: &mut PhysicsWorld2d, query: GeometryQuery2d) -> Vec<QueryImpact2d> {
    w.query_geometry(query, GeometryFilter2d::default())
        .unwrap()
        .hits
        .iter()
        .map(|hit| hit.impact.unwrap())
        .collect()
}

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b}, tolerance {tol}");
}

fn near_point(a: [f64; 2], b: [f64; 2], tol: f64) {
    for (a, b) in a.into_iter().zip(b) {
        near(a, b, tol);
    }
}

#[test]
fn placement_clearance_and_radius_material_edits_use_current_shapes() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let (peg, peg_collider) = add(&mut world, [1.4, 0.0], 0.0, BodyMode2d::Static, ball(0.5));
    let (part, part_collider) = add(&mut world, [0.0; 2], 0.0, dynamic([0.0; 2]), ball(0.5));
    let filter = GeometryFilter2d {
        exclude_body: Some(part),
        ..Default::default()
    };
    let test = |radius| overlap([0.0; 2], ball(radius).shape, 0.0);
    assert!(
        world
            .query_geometry(test(0.5), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    let result = world.query_geometry(test(0.95), filter).unwrap();
    assert_eq!(result.hits[0].collider, peg_collider);
    assert!(!result.stats.synchronized);
    let mut desc = ball(0.32);
    desc.material.restitution = 0.8;
    world.edit_collider(peg_collider, desc).unwrap();
    let result = world.query_geometry(test(0.95), filter).unwrap();
    assert!(result.hits.is_empty());
    assert!(result.stats.synchronized);
    desc.material.restitution = 0.2;
    world.edit_collider(peg_collider, desc).unwrap();
    assert!(
        world
            .query_geometry(test(0.95), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    world.teleport(peg, pose([0.8, 0.0], 0.0)).unwrap();
    assert_eq!(
        world.query_geometry(test(0.5), filter).unwrap().hits[0].body,
        peg
    );
    world.destroy_collider(peg_collider).unwrap();
    assert!(
        world
            .query_geometry(test(0.5), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    world.destroy_body(part).unwrap();
    assert!(matches!(
        world.query_geometry(test(1.0), filter),
        Err(PhysicsError::StaleIdentity)
    ));
    assert!(world.collider(part_collider).is_err());
    assert_eq!(world.completed_ticks(), 0);
}

#[test]
fn oriented_overlap_rejects_aabb_candidates_and_observes_box_edits() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let mode = BodyMode2d::Kinematic {
        velocity: Velocity2d::default(),
    };
    let (body, id) = add(&mut world, [0.0; 2], FRAC_PI_4, mode, rect([2.0, 0.1]));
    let query = |p| overlap(p, rect([0.1; 2]).shape, FRAC_PI_4);
    let filter = GeometryFilter2d::default();
    let miss = world.query_geometry(query([1.0, -1.0]), filter).unwrap();
    assert!(miss.hits.is_empty());
    assert_eq!(miss.stats.narrow_tests, 1);
    assert_eq!(
        world
            .query_geometry(query([1.0, 1.0]), filter)
            .unwrap()
            .hits[0]
            .collider,
        id
    );
    world.teleport(body, pose([0.0; 2], -FRAC_PI_4)).unwrap();
    assert!(
        world
            .query_geometry(query([1.0, 1.0]), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    assert_eq!(
        world
            .query_geometry(query([1.0, -1.0]), filter)
            .unwrap()
            .hits[0]
            .body,
        body
    );
    world.edit_collider(id, rect([0.2, 0.1])).unwrap();
    assert!(
        world
            .query_geometry(query([1.0, -1.0]), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    let point = GeometryQuery2d::Point {
        position: [0.0; 2],
        mode: QueryMode2d::Closest,
    };
    assert_eq!(
        world.query_geometry(point, filter).unwrap().hits[0].body,
        body
    );
}

#[test]
fn common_filter_applies_to_all_modes_before_picking() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let mut static_desc = ball(0.5);
    static_desc.filter = crate::physics::CollisionFilter2d {
        category: 2,
        mask: 8,
    };
    let (static_body, first) = add(&mut world, [0.0; 2], 0.0, BodyMode2d::Static, static_desc);
    let mut sensor = static_desc;
    sensor.sensor = true;
    let (_, second) = add(&mut world, [0.0; 2], 0.0, dynamic([0.0; 2]), sensor);
    let (_, third) = add(
        &mut world,
        [0.0; 2],
        0.0,
        BodyMode2d::Kinematic {
            velocity: Velocity2d::default(),
        },
        static_desc,
    );
    let queries = [
        GeometryQuery2d::Point {
            position: [0.0; 2],
            mode: QueryMode2d::Closest,
        },
        overlap([0.0; 2], ball(0.2).shape, 0.0),
        GeometryQuery2d::ray([-2.0, 0.0], [9.0, 0.0], 4.0, QueryMode2d::Closest).unwrap(),
        GeometryQuery2d::Cast {
            mode: QueryMode2d::Closest,
            pose: pose([-2.0, 0.0], 0.0),
            shape: ball(0.2).shape,
            translation: [4.0, 0.0],
        },
    ];
    for query in queries {
        assert_eq!(
            world
                .query_geometry(query, GeometryFilter2d::default())
                .unwrap()
                .hits[0]
                .collider,
            first
        );
        let filter = GeometryFilter2d {
            include_sensors: false,
            categories: 2,
            accepted_categories: Some(8),
            exclude_body: Some(static_body),
            kinds: QueryBodyKinds2d {
                static_bodies: false,
                dynamic: true,
                kinematic: true,
            },
            ..Default::default()
        };
        assert_eq!(
            world.query_geometry(query, filter).unwrap().hits[0].collider,
            third
        );
        assert!(
            world
                .query_geometry(
                    query,
                    GeometryFilter2d {
                        accepted_categories: Some(4),
                        ..filter
                    }
                )
                .unwrap()
                .hits
                .is_empty()
        );
        let sensors = GeometryFilter2d {
            include_sensors: true,
            exclude_collider: Some(third),
            ..filter
        };
        assert_eq!(
            world.query_geometry(query, sensors).unwrap().hits[0].collider,
            second
        );
    }
}

#[test]
fn ray_result_reports_fraction_normal_and_boundary_semantics() {
    let mut world = PhysicsWorld2d::new().unwrap();
    add(&mut world, [0.0; 2], 0.0, BodyMode2d::Static, ball(0.5));
    let ray = |from, to| GeometryQuery2d::Segment {
        from,
        to,
        mode: QueryMode2d::All,
    };
    let tangent = impacts(&mut world, ray([-1.0, 0.5], [1.0, 0.5]))[0];
    near(tangent.fraction, 0.5, 1e-14);
    assert_eq!(tangent.position, [0.0, 0.5]);
    assert_eq!(tangent.normal, Some([0.0, 1.0]));
    let touching = impacts(&mut world, ray([0.5, 0.0], [1.0, 0.0]))[0];
    assert!(touching.initial_overlap);
    assert_eq!(touching.fraction, 0.0);
    assert_eq!(touching.normal, None);
    let filter = GeometryFilter2d::default();
    assert!(
        world
            .query_geometry(ray([0.0; 2], [0.0; 2]), filter)
            .is_err()
    );
    assert!(GeometryQuery2d::ray([0.0; 2], [f64::INFINITY, 0.0], 4.0, QueryMode2d::All).is_err());
    assert!(
        world
            .query_geometry(sweep([0.0; 2], ball(0.2).shape, 0.0, [0.0; 2]), filter)
            .is_err()
    );
}

#[test]
fn all_shape_cast_pairs_have_analytical_distance_normal_and_overlap() {
    let quarter = FRAC_PI_4;
    let along = [quarter.cos(), quarter.sin()];
    let world_point = |x: f64| along.map(|v| v * x);
    for (target, moving) in [
        (ball(0.5), ball(0.25)),
        (ball(0.5), rect([0.25, 0.1])),
        (rect([0.5, 0.3]), ball(0.25)),
        (rect([0.5, 0.3]), rect([0.25, 0.1])),
    ] {
        let mut world = PhysicsWorld2d::new().unwrap();
        add(&mut world, [0.0; 2], quarter, BodyMode2d::Static, target);
        let attack = sweep(world_point(-3.0), moving.shape, quarter, world_point(6.0));
        let impact = impacts(&mut world, attack)[0];
        near(impact.distance, 2.25, 1e-13);
        near(impact.fraction, 0.375, 1e-13);
        near_point(impact.position, world_point(-0.75), 1e-13);
        near_point(impact.normal.unwrap(), world_point(-1.0), 1e-13);
        if matches!(
            (target.shape, moving.shape),
            (Shape2d::Box { .. }, Shape2d::Box { .. })
        ) {
            assert_eq!(impact.witness, None);
        } else {
            near_point(impact.witness.unwrap(), world_point(-0.5), 1e-13);
        }
        let snapshot = impacts(
            &mut world,
            sweep([0.0; 2], moving.shape, quarter, world_point(1.0)),
        )[0];
        assert!(snapshot.initial_overlap);
        assert_eq!(snapshot.normal, None);
        assert_eq!(snapshot.witness, None);
        assert_eq!(snapshot.distance, 0.0);
    }
}

#[test]
fn circle_cast_hits_rounded_corner_and_exposes_tunneling_at_scale() {
    let mut world = PhysicsWorld2d::new().unwrap();
    add(
        &mut world,
        [0.0; 2],
        0.0,
        BodyMode2d::Static,
        rect([0.5; 2]),
    );
    let circle = ball(0.25).shape;
    let cast = sweep([-2.0, 0.65], circle, 0.0, [4.0, 0.0]);
    let impact = impacts(&mut world, cast)[0];
    near_point(impact.position, [-0.7, 0.65], 1e-13);
    near_point(impact.normal.unwrap(), [-0.8, 0.6], 1e-13);
    near_point(impact.witness.unwrap(), [-0.5, 0.5], 1e-13);
    assert!(impacts(&mut world, sweep([-2.0, 0.76], circle, 0.0, [4.0, 0.0])).is_empty());

    for (base, radius) in [(99_900.0, 0.005), (0.0, 0.005)] {
        let mut world = PhysicsWorld2d::new().unwrap();
        let shape = ball(radius).shape;
        add(
            &mut world,
            [base, 0.0],
            0.0,
            BodyMode2d::Static,
            ball(radius),
        );
        for x in [base - 10.0, base + 10.0] {
            assert!(
                world
                    .query_geometry(overlap([x, 0.0], shape, 0.0), GeometryFilter2d::default())
                    .unwrap()
                    .hits
                    .is_empty()
            );
        }
        let hit = impacts(
            &mut world,
            sweep([base - 10.0, 0.0], shape, 0.0, [20.0, 0.0]),
        )[0];
        near(hit.fraction, (10.0 - 2.0 * radius) / 20.0, 1e-13);
        assert_eq!(hit.normal, Some([-1.0, 0.0]));
        let short = impacts(
            &mut world,
            sweep([base - 0.01 - 5e-8, 0.0], shape, 0.0, [1e-7, 0.0]),
        )[0];
        near(short.fraction, 0.5, 2e-4);
    }
}

#[test]
fn seeded_circle_casts_match_independent_axis_aligned_reference() {
    let mut seed = 481u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as f64 / (u32::MAX as f64)
    };
    for _ in 0..180 {
        let target_x = -2.0 + next() * 4.0;
        let b = 0.05 + next() * 0.9;
        let a = 0.05 + next() * 0.6;
        let height = -1.8 + next() * 3.6;
        let mut world = PhysicsWorld2d::new().unwrap();
        add(
            &mut world,
            [target_x, 0.0],
            0.0,
            BodyMode2d::Static,
            ball(b),
        );
        let hits = impacts(
            &mut world,
            sweep([-5.0, height], ball(a).shape, 0.0, [10.0, 0.0]),
        );
        let radius = a + b;
        let discriminant = radius * radius - height * height;
        if discriminant < 0.0 {
            assert!(hits.is_empty());
        } else {
            let entry_x = target_x - discriminant.sqrt();
            near(hits[0].fraction, (entry_x + 5.0) / 10.0, 1e-13);
            near_point(
                hits[0].normal.unwrap(),
                [(entry_x - target_x) / radius, height / radius],
                1e-12,
            );
        }
    }
}

#[test]
fn oriented_box_cast_matches_wall_support_distance_with_different_rotations() {
    let mut seed = 19877u64;
    let mut unit = || {
        seed = seed
            .wrapping_mul(2862933555777941757)
            .wrapping_add(3037000493);
        (seed >> 32) as f64 / f64::from(u32::MAX)
    };
    for _ in 0..120 {
        let wall_angle = 6.0 * unit() - 3.0;
        let probe_angle = 6.0 * unit() - 3.0;
        let hx = 0.08 + 0.9 * unit();
        let hy = 0.08 + 0.9 * unit();
        let relative = probe_angle - wall_angle;
        let support = hx * relative.cos().abs() + hy * relative.sin().abs();
        let distance = 4.0 - 0.25 - support;
        let n = [wall_angle.cos(), wall_angle.sin()];
        for sign in [-1.0, 1.0] {
            let mut w = PhysicsWorld2d::new().unwrap();
            add(
                &mut w,
                [0.0; 2],
                wall_angle,
                BodyMode2d::Static,
                rect([0.25, 5.0]),
            );
            let query = sweep(
                n.map(|v| 4.0 * sign * v),
                rect([hx, hy]).shape,
                probe_angle,
                n.map(|v| -8.0 * sign * v),
            );
            let hit = impacts(&mut w, query)[0];
            near(hit.distance, distance, 1e-13);
            near(hit.fraction, distance / 8.0, 1e-13);
            near_point(hit.normal.unwrap(), n.map(|v| v * sign), 1e-13);
        }
    }
}

#[test]
fn synced_geometry_observes_kinematic_integration_and_hard_numeric_edges() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let filter = GeometryFilter2d::default();
    let point = |position| GeometryQuery2d::Point {
        position,
        mode: QueryMode2d::Closest,
    };
    assert!(
        world
            .query_geometry(point([0.0; 2]), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    let (id, _) = add(
        &mut world,
        [0.0; 2],
        0.0,
        BodyMode2d::Kinematic {
            velocity: Velocity2d {
                linear: [60.0, 0.0],
                angular: 2.0,
            },
        },
        ball(0.005),
    );
    assert_eq!(
        world.query_geometry(point([0.0; 2]), filter).unwrap().hits[0].body,
        id
    );
    world.step().unwrap();
    assert!(
        world
            .query_geometry(point([0.0; 2]), filter)
            .unwrap()
            .hits
            .is_empty()
    );
    assert_eq!(
        world
            .query_geometry(point([1.0, 0.0]), filter)
            .unwrap()
            .hits[0]
            .body,
        id
    );
    let ray =
        GeometryQuery2d::ray([1.006, 0.0], [-1e-310, 0.0], 0.002, QueryMode2d::Closest).unwrap();
    let hit = impacts(&mut world, ray)[0];
    near(hit.distance, 0.001, 1e-14);
    assert_eq!(hit.normal, Some([1.0, 0.0]));
    assert!(
        world
            .query_geometry(point([f64::NAN, 0.0]), filter)
            .is_err()
    );
    assert!(
        world
            .query_geometry(overlap([100_001.0, 0.0], ball(1.0).shape, 0.0), filter)
            .is_err()
    );
    assert!(
        world
            .query_geometry(
                sweep([99_999.0, 0.0], ball(1.0).shape, 0.0, [2.0, 0.0]),
                filter
            )
            .is_err()
    );
}
