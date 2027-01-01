use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

use super::*;
use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, Force2d, MassProperties2d, Pose2d, Shape2d,
    StepConfig2d, Velocity2d,
};

mod geometry;

fn add(
    world: &mut PhysicsWorld2d,
    p: [f64; 2],
    angle: f64,
    mode: BodyMode2d,
    collider: ColliderDesc2d,
) -> (BodyId, ColliderId) {
    let body = world
        .create_body(BodyDesc2d {
            pose: Pose2d { position: p, angle },
            mode,
        })
        .unwrap();
    (body, world.attach_collider(body, collider).unwrap())
}

fn ball(radius: f64) -> ColliderDesc2d {
    ColliderDesc2d::new(Shape2d::Circle { radius })
}
fn rect(half_extents: [f64; 2]) -> ColliderDesc2d {
    ColliderDesc2d::new(Shape2d::Box { half_extents })
}
fn dynamic(linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}
fn cast(from: [f64; 2], to: [f64; 2], mode: RayMode) -> SpatialQuery {
    SpatialQuery::Segment { from, to, mode }
}
fn hit_ids(world: &mut PhysicsWorld2d, kind: SpatialQuery) -> Vec<ColliderId> {
    world
        .query(kind, QueryFilter::default())
        .unwrap()
        .hits
        .iter()
        .map(|hit| hit.collider)
        .collect()
}

#[test]
fn exact_overlap_rejects_rotated_box_and_circle_aabb_false_positives() {
    let mut w = PhysicsWorld2d::new().unwrap();
    let (_, circle) = add(&mut w, [0.0; 2], 0.0, BodyMode2d::Static, ball(1.0));
    let (_, box_id) = add(
        &mut w,
        [5.0, 0.0],
        FRAC_PI_4,
        BodyMode2d::Static,
        rect([2.0, 0.2]),
    );
    assert_eq!(hit_ids(&mut w, SpatialQuery::Point([1.0, 0.0])), [circle]);
    assert!(hit_ids(&mut w, SpatialQuery::Point([0.95, 0.95])).is_empty());
    assert_eq!(hit_ids(&mut w, SpatialQuery::Point([5.9, 0.9])), [box_id]);
    assert!(hit_ids(&mut w, SpatialQuery::Point([5.9, -0.9])).is_empty());
    assert_eq!(
        hit_ids(
            &mut w,
            SpatialQuery::Region {
                min: [1.0, -0.1],
                max: [1.1, 0.1]
            }
        ),
        [circle]
    );
    assert!(
        hit_ids(
            &mut w,
            SpatialQuery::Region {
                min: [0.9, 0.9],
                max: [1.1, 1.1]
            }
        )
        .is_empty()
    );
    assert!(
        hit_ids(
            &mut w,
            SpatialQuery::Region {
                min: [5.8, -1.1],
                max: [6.0, -0.8]
            }
        )
        .is_empty()
    );
    assert_eq!(
        hit_ids(
            &mut w,
            SpatialQuery::Region {
                min: [5.8, 0.8],
                max: [6.0, 1.0]
            }
        ),
        [box_id]
    );
}

#[test]
fn segment_tangency_endpoint_inside_corner_and_ties_are_explicit() {
    let mut w = PhysicsWorld2d::new().unwrap();
    let (_, a) = add(&mut w, [0.0; 2], 0.0, BodyMode2d::Static, ball(1.0));
    let (_, b) = add(&mut w, [0.0; 2], 0.0, BodyMode2d::Static, ball(1.0));
    let (_, c) = add(
        &mut w,
        [5.0, 0.0],
        FRAC_PI_2,
        BodyMode2d::Static,
        rect([2.0, 0.5]),
    );
    assert_eq!(
        hit_ids(&mut w, cast([-3.0, 0.0], [6.0, 0.0], RayMode::All)),
        [a, b, c]
    );
    assert_eq!(
        hit_ids(&mut w, cast([-3.0, 0.0], [6.0, 0.0], RayMode::Closest)),
        [a]
    );
    let tangent = w
        .query(
            cast([-2.0, 1.0], [0.0, 1.0], RayMode::Closest),
            QueryFilter::default(),
        )
        .unwrap()
        .hits[0]
        .ray
        .unwrap();
    assert_eq!(
        tangent,
        RayIntersection {
            position: [0.0, 1.0],
            distance: 2.0,
            normal: Some([0.0, 1.0])
        }
    );
    for from in [[0.0, 0.0], [1.0, 0.0]] {
        let ray = w
            .query(
                cast(from, [2.0, 0.0], RayMode::Closest),
                QueryFilter::default(),
            )
            .unwrap()
            .hits[0]
            .ray
            .unwrap();
        assert_eq!(
            ray,
            RayIntersection {
                position: from,
                distance: 0.0,
                normal: None
            }
        );
    }
    let box_hit = w
        .query(
            cast([3.0, 0.0], [5.0, 0.0], RayMode::Closest),
            QueryFilter::default(),
        )
        .unwrap()
        .hits[0];
    assert_eq!(box_hit.collider, c);
    let ray = box_hit.ray.unwrap();
    assert!((ray.distance - 1.5).abs() < 1e-12 && ray.normal.unwrap()[0] < -0.999999);
    let (_, corner_box) = add(&mut w, [10.0, 0.0], 0.0, BodyMode2d::Static, rect([1.0; 2]));
    let corner = w
        .query(
            cast([7.0, -3.0], [10.0, 0.0], RayMode::Closest),
            QueryFilter::default(),
        )
        .unwrap()
        .hits[0];
    assert_eq!(corner.collider, corner_box);
    assert!(corner.ray.unwrap().normal.is_none());
    assert!(hit_ids(&mut w, cast([-3.0, 0.0], [-1.1, 0.0], RayMode::All)).is_empty());
}

#[test]
fn filters_and_limits_fail_cleanly_and_index_observes_edits_steps_and_rollback() {
    let mut w = PhysicsWorld2d::new().unwrap();
    assert!(hit_ids(&mut w, SpatialQuery::Point([0.0; 2])).is_empty());
    let mut desc = ball(0.5);
    desc.sensor = true;
    desc.filter.category = 4;
    desc.filter.mask = 0;
    let (sensor, collider) = add(&mut w, [0.0; 2], 0.0, BodyMode2d::Static, desc);
    let (mover, solid) = add(&mut w, [0.0; 2], 0.0, dynamic([120.0, 0.0]), ball(0.5));
    let point = SpatialQuery::Point([0.0; 2]);
    let q = w.query(point, QueryFilter::default()).unwrap();
    assert!(q.stats.synchronized && q.hits.len() == 2);
    let q = w
        .query(
            point,
            QueryFilter {
                categories: 4,
                body_kind: Some(BodyKind::Static),
                ..QueryFilter::default()
            },
        )
        .unwrap();
    assert!(!q.stats.synchronized);
    assert_eq!(q.hits[0].collider, collider);
    assert!(
        w.query(
            point,
            QueryFilter {
                include_sensors: false,
                exclude_body: Some(mover),
                ..QueryFilter::default()
            }
        )
        .unwrap()
        .hits
        .is_empty()
    );
    assert_eq!(
        w.query(
            point,
            QueryFilter {
                exclude_collider: Some(collider),
                ..QueryFilter::default()
            }
        )
        .unwrap()
        .hits[0]
            .collider,
        solid
    );
    for query in [
        SpatialQuery::Point([f64::INFINITY, 0.0]),
        SpatialQuery::Point([f64::NAN, 0.0]),
        SpatialQuery::Point([MAX_QUERY_COORDINATE + 1.0, 0.0]),
        SpatialQuery::Region {
            min: [0.0; 2],
            max: [0.0, 1.0],
        },
        cast([1.0; 2], [1.0; 2], RayMode::All),
    ] {
        assert!(matches!(
            w.query(query, QueryFilter::default()),
            Err(PhysicsError::InvalidNumber(_))
        ));
    }
    for budget in [
        QueryLimits {
            visits: 1,
            ..QueryLimits::default()
        },
        QueryLimits {
            leaves: 1,
            ..QueryLimits::default()
        },
        QueryLimits {
            results: 1,
            ..QueryLimits::default()
        },
    ] {
        assert!(matches!(
            w.query_inner(point, QueryFilter::default().into(), budget, false),
            Err(PhysicsError::QueryLimit(_))
        ));
        assert!(w.spatial_results.is_empty());
    }
    assert_eq!(hit_ids(&mut w, point), [collider, solid]);
    w.set_contact_tracking(true);
    w.step().unwrap();
    assert_eq!(w.contact_batches().next().unwrap().events.len(), 0); // collider mask is empty
    assert!(
        w.query(point, QueryFilter::default())
            .unwrap()
            .stats
            .synchronized
    );
    assert_eq!(hit_ids(&mut w, point), [collider]);
    assert_eq!(hit_ids(&mut w, SpatialQuery::Point([2.0, 0.0])), [solid]);
    desc.shape = Shape2d::Circle { radius: 1.0 };
    desc.sensor = false;
    desc.filter.category = 8;
    w.edit_collider(collider, desc).unwrap();
    assert_eq!(
        w.query(
            SpatialQuery::Point([0.8, 0.0]),
            QueryFilter {
                categories: 8,
                include_sensors: false,
                ..QueryFilter::default()
            }
        )
        .unwrap()
        .hits[0]
            .collider,
        collider
    );
    w.teleport(
        sensor,
        Pose2d {
            position: [-4.0, 0.0],
            angle: 0.0,
        },
    )
    .unwrap();
    assert!(hit_ids(&mut w, point).is_empty());
    let state = w.body(mover).unwrap().pose;
    w.set_force(
        mover,
        Force2d {
            linear: [1_000_000.0, 0.0],
            torque: 0.0,
        },
    )
    .unwrap();
    assert!(w.step().is_err());
    assert_eq!(w.completed_ticks(), 1);
    assert_eq!(w.contact_batches().next().unwrap().tick, 1);
    assert_eq!(
        w.query(SpatialQuery::Point(state.position), QueryFilter::default())
            .unwrap()
            .hits[0]
            .collider,
        solid
    );
    w.destroy_collider(collider).unwrap();
    let replacement = w.attach_collider(sensor, ball(1.0)).unwrap();
    assert_ne!(collider, replacement);
    assert!(matches!(
        w.query(
            point,
            QueryFilter {
                exclude_collider: Some(collider),
                ..QueryFilter::default()
            }
        ),
        Err(PhysicsError::StaleIdentity)
    ));
    assert_eq!(
        hit_ids(&mut w, SpatialQuery::Point([-4.0, 0.0])),
        [replacement]
    );
    let mut foreign = PhysicsWorld2d::new().unwrap();
    let (external, _) = add(&mut foreign, [0.0; 2], 0.0, BodyMode2d::Static, ball(1.0));
    assert!(matches!(
        w.query(
            point,
            QueryFilter {
                exclude_body: Some(external),
                ..QueryFilter::default()
            }
        ),
        Err(PhysicsError::ForeignWorld)
    ));
    w.destroy_body(sensor).unwrap();
    assert!(hit_ids(&mut w, SpatialQuery::Point([-4.0, 0.0])).is_empty());
}

#[test]
fn independent_exhaustive_polygon_and_quadratic_oracle_matches_bounded_queries() {
    #[derive(Clone, Copy)]
    struct Fixture {
        center: Vec2,
        angle: f64,
        shape: Shape2d,
    }
    fn corners(center: Vec2, half: [f64; 2], angle: f64) -> [Vec2; 4] {
        let [x, y] = half;
        let (s, c) = angle.sin_cos();
        [[-x, -y], [x, -y], [x, y], [-x, y]]
            .map(|[x, y]| center + Vec2::new(c * x - s * y, s * x + c * y))
    }
    fn edges(p: [Vec2; 4]) -> impl Iterator<Item = (Vec2, Vec2)> {
        (0..4).map(move |i| (p[i], p[(i + 1) % 4]))
    }
    fn crosses(start: Vec2, delta: Vec2, p: Vec2, q: Vec2) -> Option<f64> {
        let d = q - p;
        let det = delta.cross(d);
        if det == 0.0 {
            return None;
        }
        let (t, u) = ((p - start).cross(d) / det, (p - start).cross(delta) / det);
        ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
    }
    fn inside(p: Vec2, poly: [Vec2; 4]) -> bool {
        edges(poly).all(|(a, b)| (b - a).cross(p - a) >= 0.0)
    }
    fn point(f: Fixture, p: Vec2) -> bool {
        match f.shape {
            Shape2d::Circle { radius } => (p - f.center).dot(p - f.center) <= radius * radius,
            Shape2d::Box { half_extents } => inside(p, corners(f.center, half_extents, f.angle)),
        }
    }
    fn region(f: Fixture, min: Vec2, max: Vec2) -> bool {
        let r = corners((min + max) * 0.5, ((max - min) * 0.5).into(), 0.0);
        match f.shape {
            Shape2d::Circle { radius } => {
                inside(f.center, r)
                    || edges(r).any(|(a, b)| {
                        let d = b - a;
                        let t = ((f.center - a).dot(d) / d.dot(d)).clamp(0.0, 1.0);
                        (a + d * t - f.center).length() <= radius
                    })
            }
            Shape2d::Box { half_extents } => {
                let poly = corners(f.center, half_extents, f.angle);
                poly.into_iter().any(|p| inside(p, r))
                    || r.into_iter().any(|p| inside(p, poly))
                    || edges(poly)
                        .any(|(a, b)| edges(r).any(|(p, q)| crosses(a, b - a, p, q).is_some()))
            }
        }
    }
    fn ray(f: Fixture, start: Vec2, end: Vec2) -> Option<f64> {
        if point(f, start) {
            return Some(0.0);
        }
        let delta = end - start;
        let t = match f.shape {
            Shape2d::Circle { radius } => {
                let p = start - f.center;
                let b = p.dot(delta);
                let a = delta.dot(delta);
                let d = b * b - a * (p.dot(p) - radius * radius);
                if d < 0.0 {
                    return None;
                }
                (-b - d.sqrt()) / a
            }
            Shape2d::Box { half_extents } => edges(corners(f.center, half_extents, f.angle))
                .filter_map(|(a, b)| crosses(start, delta, a, b))
                .min_by(f64::total_cmp)?,
        };
        (0.0..=1.0).contains(&t).then_some(t * delta.length())
    }
    let mut w = PhysicsWorld2d::new().unwrap();
    let mut fixtures = Vec::new();
    for i in 0..120 {
        let f = Fixture {
            center: Vec2::new(f64::from(i % 12) * 2.1, f64::from(i / 12) * 2.1),
            angle: f64::from(i % 17) * 0.14,
            shape: if i % 2 == 0 {
                Shape2d::Circle {
                    radius: 0.3 + f64::from(i % 7) * 0.08,
                }
            } else {
                Shape2d::Box {
                    half_extents: [0.61, 0.23],
                }
            },
        };
        let (_, id) = add(
            &mut w,
            f.center.into(),
            f.angle,
            BodyMode2d::Static,
            ColliderDesc2d::new(f.shape),
        );
        fixtures.push((id, f));
    }
    for i in 0..100 {
        let x = f64::from((i * 29) % 123) * 0.19;
        let y = f64::from((i * 17) % 103) * 0.21;
        let p = Vec2::new(x, y);
        let max = p + Vec2::new(0.8, 1.2);
        let expected = |keep: &dyn Fn(Fixture) -> bool| {
            fixtures
                .iter()
                .filter(|(_, f)| keep(*f))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            hit_ids(&mut w, SpatialQuery::Point(p.into())),
            expected(&|f| point(f, p))
        );
        assert_eq!(
            hit_ids(
                &mut w,
                SpatialQuery::Region {
                    min: p.into(),
                    max: max.into()
                }
            ),
            expected(&|f| region(f, p, max))
        );
        let end = Vec2::new(24.0, 19.85 - y);
        let mut wanted = fixtures
            .iter()
            .filter_map(|&(id, f)| ray(f, p, end).map(|d| (id, d)))
            .collect::<Vec<_>>();
        wanted.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let found = w
            .query(
                cast(p.into(), end.into(), RayMode::All),
                QueryFilter::default(),
            )
            .unwrap();
        assert_eq!(found.hits.len(), wanted.len());
        for (hit, (id, d)) in found.hits.iter().zip(wanted) {
            assert_eq!(hit.collider, id);
            assert!((hit.ray.unwrap().distance - d).abs() < 1e-10);
        }
    }
}

#[test]
fn query_sync_and_event_tracking_do_not_change_authoritative_replay() {
    fn replay(observe: bool) -> Vec<Vec<(Pose2d, Velocity2d)>> {
        let mut w = PhysicsWorld2d::with_step_config(StepConfig2d::default()).unwrap();
        add(
            &mut w,
            [0.0, -0.5],
            0.0,
            BodyMode2d::Static,
            rect([10.0, 0.5]),
        );
        for i in 0..5 {
            add(
                &mut w,
                [2.0, 0.499 + f64::from(i) * 0.999],
                0.0,
                dynamic([0.0; 2]),
                rect([0.5; 2]),
            );
        }
        add(&mut w, [-2.0, 3.1], 0.0, dynamic([0.4, 0.0]), ball(0.5));
        w.set_contact_tracking(observe);
        let mut states = Vec::new();
        for _ in 0..220 {
            w.step().unwrap();
            if observe {
                w.query(
                    cast([-4.0, 0.1], [5.0, 2.0], RayMode::All),
                    QueryFilter::default(),
                )
                .unwrap();
                assert_eq!(
                    w.contact_batches().next().unwrap().tick,
                    w.completed_ticks()
                );
            }
            states.push(w.bodies().map(|(_, s)| (s.pose, s.velocity)).collect());
        }
        states
    }
    assert_eq!(replay(true), replay(false));
}

#[test]
fn unified_queries_facade_matches_spatial_geometry_and_rotational_queries() {
    let mut w = PhysicsWorld2d::new().unwrap();
    let floor = w
        .create_body(
            BodyDesc2d::new(
                Pose2d {
                    position: [0.0, -1.0],
                    angle: 0.0,
                },
                BodyMode2d::Static,
            )
            .with_user_data(101),
        )
        .unwrap();
    let floor_col = w
        .attach_collider(floor, rect([5.0, 0.5]).with_user_data(1001))
        .unwrap();

    let box_body = w
        .create_body(
            BodyDesc2d::new(
                Pose2d {
                    position: [2.0, 0.0],
                    angle: 0.35,
                },
                BodyMode2d::Static,
            )
            .with_user_data(202),
        )
        .unwrap();
    let box_col = w
        .attach_collider(box_body, rect([0.6, 0.4]).with_user_data(2002))
        .unwrap();

    let mut sensor_desc = ball(0.8).with_user_data(3003);
    sensor_desc.sensor = true;
    sensor_desc.filter.category = 2;
    let sensor_body = w
        .create_body(
            BodyDesc2d::new(
                Pose2d {
                    position: [0.2, 0.0],
                    angle: 0.0,
                },
                BodyMode2d::Kinematic {
                    velocity: Velocity2d::default(),
                },
            )
            .with_user_data(303),
        )
        .unwrap();
    let sensor_col = w.attach_collider(sensor_body, sensor_desc).unwrap();

    let solid_only = QueryFilter {
        include_sensors: false,
        ..QueryFilter::default()
    };
    let all_geom = GeometryFilter2d::default();

    // Point containment parity (All and Closest).
    for mode in [QueryMode2d::All, QueryMode2d::Closest] {
        let direct = w
            .query_geometry(
                GeometryQuery2d::Point {
                    position: [0.2, 0.0],
                    mode,
                },
                all_geom,
            )
            .unwrap()
            .hits
            .to_vec();
        let facade = w
            .queries()
            .point([0.2, 0.0], mode, QueryFilter::default())
            .unwrap()
            .hits
            .to_vec();
        assert_eq!(facade, direct);
        assert_eq!(facade.len(), 1);
        assert_eq!(w.body_user_data(facade[0].body).unwrap(), 303);
        assert_eq!(w.collider_user_data(facade[0].collider).unwrap(), 3003);
    }

    // Region overlap parity (accepting both QueryFilter and GeometryFilter2d).
    let direct_region = w
        .query(
            SpatialQuery::Region {
                min: [-1.0, -2.0],
                max: [3.0, 1.0],
            },
            solid_only,
        )
        .unwrap()
        .hits
        .to_vec();
    let facade_region = w
        .queries()
        .region([-1.0, -2.0], [3.0, 1.0], solid_only)
        .unwrap()
        .hits
        .to_vec();
    assert_eq!(facade_region, direct_region);
    assert_eq!(
        facade_region.iter().map(|h| h.collider).collect::<Vec<_>>(),
        vec![floor_col, box_col]
    );
    let facade_region_geom = w
        .queries()
        .region([-1.0, -2.0], [3.0, 1.0], all_geom)
        .unwrap()
        .hits
        .to_vec();
    assert_eq!(facade_region_geom.len(), 3);
    assert!(facade_region_geom.iter().any(|h| h.collider == sensor_col));

    // Segment cast parity.
    for mode in [QueryMode2d::Closest, QueryMode2d::All] {
        let direct = w
            .query_geometry(
                GeometryQuery2d::Segment {
                    from: [-2.0, 0.0],
                    to: [4.0, 0.0],
                    mode,
                },
                all_geom,
            )
            .unwrap()
            .hits
            .to_vec();
        let facade = w
            .queries()
            .segment([-2.0, 0.0], [4.0, 0.0], mode, all_geom)
            .unwrap()
            .hits
            .to_vec();
        assert_eq!(facade, direct);
    }

    // Ray cast parity and invalid-ray validation.
    let direct_ray = w
        .query_geometry(
            GeometryQuery2d::ray([-2.0, 0.0], [1.0, 0.0], 6.0, QueryMode2d::Closest).unwrap(),
            solid_only.into(),
        )
        .unwrap()
        .hits
        .to_vec();
    let facade_ray = w
        .queries()
        .ray(
            [-2.0, 0.0],
            [1.0, 0.0],
            6.0,
            QueryMode2d::Closest,
            solid_only,
        )
        .unwrap()
        .hits
        .to_vec();
    assert_eq!(facade_ray, direct_ray);
    assert_eq!(facade_ray.len(), 1);
    assert_eq!(w.body_user_data(facade_ray[0].body).unwrap(), 202);
    assert_eq!(w.collider_user_data(facade_ray[0].collider).unwrap(), 2002);
    assert!(matches!(
        w.queries()
            .ray([0.0, 0.0], [0.0, 0.0], 5.0, QueryMode2d::Closest, all_geom),
        Err(PhysicsError::InvalidNumber("ray direction"))
    ));

    // Shape overlap parity.
    let probe_pose = Pose2d {
        position: [0.0, -0.3],
        angle: 0.0,
    };
    let probe_shape = Shape2d::Circle { radius: 0.4 };
    let direct_overlap = w
        .query_geometry(
            GeometryQuery2d::Overlap {
                pose: probe_pose,
                shape: probe_shape,
            },
            all_geom,
        )
        .unwrap()
        .hits
        .to_vec();
    let facade_overlap = w
        .queries()
        .shape_overlap(probe_pose, probe_shape, all_geom)
        .unwrap()
        .hits
        .to_vec();
    assert_eq!(facade_overlap, direct_overlap);
    assert_eq!(facade_overlap.len(), 2);

    // Linear shape cast parity.
    let cast_pose = Pose2d {
        position: [-2.0, 0.0],
        angle: 0.0,
    };
    let direct_cast = w
        .query_geometry(
            GeometryQuery2d::Cast {
                pose: cast_pose,
                shape: probe_shape,
                translation: [6.0, 0.0],
                mode: QueryMode2d::Closest,
            },
            solid_only.into(),
        )
        .unwrap()
        .hits
        .to_vec();
    let facade_cast = w
        .queries()
        .shape_cast(
            cast_pose,
            probe_shape,
            [6.0, 0.0],
            QueryMode2d::Closest,
            solid_only,
        )
        .unwrap()
        .hits
        .to_vec();
    assert_eq!(facade_cast, direct_cast);
    assert_eq!(facade_cast[0].collider, box_col);

    // Rotational sweep parity.
    let sweep = RotationalSweep2d::new(
        Pose2d {
            position: [-1.0, 0.0],
            angle: 0.0,
        },
        Shape2d::Box {
            half_extents: [0.3, 0.2],
        },
        [4.0, 0.0],
        1.2,
    );
    let direct_sweep = w.query_rotational_sweep(sweep, solid_only.into()).unwrap();
    let facade_sweep = w.queries().rotational_sweep(sweep, solid_only).unwrap();
    assert_eq!(facade_sweep.outcome, direct_sweep.outcome);
    assert_eq!(facade_sweep.bounds, direct_sweep.bounds);
    assert_eq!(facade_sweep.angular_samples, direct_sweep.angular_samples);
}

#[test]
fn query_result_exposes_body_and_collider_user_data_without_reborrowing_world() {
    let mut w = PhysicsWorld2d::new().unwrap();
    let target = w
        .create_body(
            BodyDesc2d::new(
                Pose2d {
                    position: [2.0, 0.0],
                    angle: 0.0,
                },
                BodyMode2d::Static,
            )
            .with_user_data(707),
        )
        .unwrap();
    let target_col = w
        .attach_collider(target, ball(0.5).with_user_data(808))
        .unwrap();

    if let Ok(res) = w.queries().ray(
        [0.0, 0.0],
        [1.0, 0.0],
        5.0,
        QueryMode2d::Closest,
        GeometryFilter2d::default(),
    ) {
        let hit = res.hits[0];
        assert_eq!(hit.body, target);
        assert_eq!(hit.collider, target_col);
        assert_eq!(hit.body_user_data, 707);
        assert_eq!(hit.collider_user_data, 808);
        assert_eq!(res.body_user_data(hit.body), Some(707));
        assert_eq!(res.collider_user_data(hit.collider), Some(808));
    } else {
        panic!("expected ray hit");
    }

    if let Ok(res) = w.queries().shape_overlap(
        Pose2d {
            position: [2.1, 0.0],
            angle: 0.0,
        },
        Shape2d::Circle { radius: 0.3 },
        GeometryFilter2d::default(),
    ) {
        let hit = res.hits[0];
        assert_eq!(hit.body_user_data, 707);
        assert_eq!(hit.collider_user_data, 808);
        assert_eq!(res.body_user_data(target), Some(707));
        assert_eq!(res.collider_user_data(target_col), Some(808));
    } else {
        panic!("expected overlap hit");
    }
}
