//! Comparison target only. The production physics module imports no research files.
#![allow(dead_code)] // Historical modules include additional standalone diagnostics.

#[path = "../../../investigations/physics-geometry/box_box.rs"]
mod box_box;
#[path = "../../../investigations/physics-geometry/circle_box.rs"]
mod circle_box;
#[path = "../../../investigations/physics-geometry/circles.rs"]
mod circles;
#[path = "../../../investigations/physics-geometry/manifold.rs"]
mod manifold;
#[path = "../../../investigations/physics-geometry/math.rs"]
mod math;
#[path = "../../../investigations/physics-geometry/shapes.rs"]
mod shapes;

use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, ContactFace, ContactFeature, MassProperties2d,
    PhysicsError, PhysicsWorld2d, Pose2d, Shape2d, Velocity2d,
};
use math::Vec2;
use shapes::{Box2, Circle, Shape};

#[test]
fn containment_witnesses_follow_canonical_identity_in_both_orders() {
    let circle = Shape2d::Circle { radius: 0.25 };
    let rectangle = Shape2d::Box {
        half_extents: [2.0, 3.0],
    };
    for circle_first in [true, false] {
        let mut world = PhysicsWorld2d::new().unwrap();
        let shapes = if circle_first {
            [circle, rectangle]
        } else {
            [rectangle, circle]
        };
        let [a, b] = shapes.map(|shape| {
            let body = world
                .create_body(BodyDesc2d {
                    pose: Pose2d::default(),
                    mode: BodyMode2d::Dynamic {
                        velocity: Velocity2d::default(),
                        mass: MassProperties2d {
                            mass: 1.0,
                            bare_inertia: 1.0,
                        },
                    },
                })
                .unwrap();
            world
                .attach_collider(body, ColliderDesc2d::new(shape))
                .unwrap()
        });
        let report = world.detect_collisions().unwrap();
        assert_eq!(report.contacts.len(), 1);
        let m = &report.contacts[0];
        assert_eq!((m.pair.a, m.pair.b), (a, b));
        assert_eq!(m.normal, [if circle_first { -1.0 } else { 1.0 }, 0.0]);
        let [p] = m.points() else {
            panic!("expected one contained witness pair");
        };
        let ([wa, wb], features) = if circle_first {
            (
                [[-0.25, 0.0], [2.0, 0.0]],
                [
                    ContactFeature::Circle,
                    ContactFeature::Face(ContactFace::PosX),
                ],
            )
        } else {
            (
                [[2.0, 0.0], [-0.25, 0.0]],
                [
                    ContactFeature::Face(ContactFace::PosX),
                    ContactFeature::Circle,
                ],
            )
        };
        assert_eq!([p.witness_a, p.witness_b], [wa, wb]);
        assert_eq!(p.features, features);
        assert_eq!(p.separation, -2.25);
    }
}

fn historical(pose: Pose2d, shape: Shape2d) -> Shape {
    let [x, y] = pose.position;
    let center = Vec2::new(x, y);
    match shape {
        Shape2d::Circle { radius } => Shape::Circle(Circle::new(center, radius).unwrap()),
        Shape2d::Box {
            half_extents: [a, b],
        } => Shape::Box(Box2::new(center, Vec2::new(a, b), pose.angle).unwrap()),
    }
}

fn feature(f: manifold::Feature) -> ContactFeature {
    use manifold::{Face, Feature};
    match f {
        Feature::Circle => ContactFeature::Circle,
        Feature::Vertex { x, y } => ContactFeature::Vertex { x, y },
        Feature::Face(face) => ContactFeature::Face(match face {
            Face::NegX => ContactFace::NegX,
            Face::PosX => ContactFace::PosX,
            Face::NegY => ContactFace::NegY,
            Face::PosY => ContactFace::PosY,
        }),
    }
}

#[test]
fn bounded_generated_manifolds_match_historical_witnesses_and_features() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let body = BodyDesc2d {
        pose: Pose2d::default(),
        mode: BodyMode2d::Dynamic {
            velocity: Velocity2d::default(),
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        },
    };
    let a = world.create_body(body).unwrap();
    let b = world.create_body(body).unwrap();
    let small = Shape2d::Circle { radius: 0.0078125 };
    let ca = world
        .attach_collider(a, ColliderDesc2d::new(small))
        .unwrap();
    let cb = world
        .attach_collider(b, ColliderDesc2d::new(small))
        .unwrap();
    let mut seed = 0x3298_d543_20be_u64;
    let mut sample = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        f64::from((seed >> 32) as u32) / f64::from(u32::MAX)
    };
    let mut hits = 0;
    let mut separations = 0;
    let mut direct_touches = 0;
    for i in 0..2408 {
        let dim = |unit: f64| 0.08 + unit * 2.0;
        let shape = |rect, x, y| {
            if rect {
                Shape2d::Box {
                    half_extents: [dim(x), dim(y)],
                }
            } else {
                Shape2d::Circle { radius: dim(x) }
            }
        };
        let (pa, pb, sa, sb) = if i < 8 {
            let d = 0.0078125;
            let x = 100_000.0_f64;
            let off = if i % 2 == 0 {
                x - 2.0 * d
            } else {
                (x - 2.0 * d).next_down()
            };
            let box_shape = Shape2d::Box {
                half_extents: [d; 2],
            };
            (
                Pose2d {
                    position: [off, -x],
                    angle: 0.0,
                },
                Pose2d {
                    position: [x, -x],
                    angle: 0.0,
                },
                if i & 2 == 0 { small } else { box_shape },
                if i & 4 == 0 { small } else { box_shape },
            )
        } else {
            let offset = [
                (sample() * 2.0 - 1.0) * 99_000.0,
                (sample() * 2.0 - 1.0) * 99_000.0,
            ];
            (
                Pose2d {
                    position: offset,
                    angle: sample() * 5.0,
                },
                Pose2d {
                    position: [
                        offset[0] + (sample() - 0.5) * 7.0,
                        offset[1] + (sample() - 0.5) * 7.0,
                    ],
                    angle: sample() * 5.0,
                },
                shape(i & 1 != 0, sample(), sample()),
                shape(i & 2 != 0, sample(), sample()),
            )
        };
        world.teleport(a, pa).unwrap();
        world.teleport(b, pb).unwrap();
        world.edit_collider(ca, ColliderDesc2d::new(sa)).unwrap();
        world.edit_collider(cb, ColliderDesc2d::new(sb)).unwrap();
        let (ha, hb) = (historical(pa, sa), historical(pb, sb));
        let before = manifold::contact(1, ha, 2, hb);
        let after = world.detect_collisions();
        match before {
            Ok(Some(expected)) => {
                let after = after.unwrap();
                assert_eq!(after.contacts.len(), 1, "case {i}");
                let actual = &after.contacts[0];
                assert_eq!((actual.pair.a, actual.pair.b), (ca, cb));
                assert_eq!(
                    Some(expected),
                    manifold::contact(2, hb, 1, ha)
                        .unwrap()
                        .map(|m| m.reversed())
                );
                assert_eq!(actual.normal, [expected.normal.x, expected.normal.y]);
                assert!((actual.normal[0].hypot(actual.normal[1]) - 1.0).abs() < 2e-15);
                assert_eq!(actual.points().len(), expected.points().len());
                for (p, q) in actual.points().iter().zip(expected.points()) {
                    assert_eq!(p.witness_a, [q.a.x, q.a.y]);
                    assert_eq!(p.witness_b, [q.b.x, q.b.y]);
                    assert_eq!(p.separation, q.separation);
                    assert_eq!(p.features, q.features.map(feature));
                    if i < 8 {
                        assert_eq!(p.separation, 0.0);
                    }
                }
                hits += 1;
                direct_touches += usize::from(i < 8);
            }
            Ok(None) => {
                assert!(after.unwrap().contacts.is_empty(), "case {i}");
                separations += 1;
            }
            Err(_) => assert!(
                matches!(after, Err(PhysicsError::CollisionGeometry(_))),
                "case {i}"
            ),
        }
    }
    assert_eq!(direct_touches, 4);
    assert!(hits > 400 && separations > 500);
}
