use std::f64::consts::{FRAC_PI_2, TAU};

#[test]
fn generated_overlap_witnesses_and_metamorphic_checks() {
    assert!(crate::audit::run());
}

#[test]
fn small_dyadic_shapes_touch_at_extreme_offsets_without_padding_the_narrow_phase() {
    let size = 2.0_f64.powi(-12);
    let x = MAX_CENTER - 2.0 * size;
    let row = -MAX_CENTER;
    let a = disk(x, row, size);
    let b = disk(MAX_CENTER, row, size);
    let m = hit(a, b);
    assert_eq!(m.points()[0].a, v(MAX_CENTER - size, row));
    assert_eq!(m.points()[0].a, m.points()[0].b);
    assert_eq!(m.points()[0].separation, 0.0);
    assert_eq!(contact(1, disk(x.next_down(), row, size), 2, b), Ok(None));

    let left = rect(x, row, size, size, 0.0);
    let right = rect(MAX_CENTER, row, size, size, 0.0);
    let m = hit(left, right);
    assert_eq!(m.points().len(), 2);
    for p in m.points() {
        assert_eq!(p.separation, 0.0);
        assert_eq!(p.a, p.b);
    }
}

#[test]
fn box_faces_have_two_ordered_witness_pairs_and_exact_touching() {
    let a = rect(0.0, 0.0, 2.0, 2.0, 0.0);
    for depth in [0.0, 1e-12, 0.5] {
        let b = rect(3.0 - depth, 0.5, 1.0, 1.0, 0.0);
        let m = hit(a, b);
        assert_eq!(m.normal, Vec2::X);
        assert_eq!(m.points().len(), 2);
        for (p, y) in m.points().iter().zip([-0.5, 1.5]) {
            assert_eq!(p.a, v(2.0, y));
            assert_eq!(p.b, v(2.0 - depth, y));
            near(p.separation, -depth, 1e-15);
            assert_eq!(p.features[0], Feature::Face(Face::new(0, true)));
            assert_eq!(
                p.features[1],
                Feature::Vertex {
                    x: false,
                    y: y > 0.0
                }
            );
        }
    }
    assert_eq!(
        contact(1, a, 2, rect(3.0_f64.next_up(), 0.0, 1.0, 1.0, 0.0)),
        Ok(None)
    );
    let corner = hit(a, rect(3.0, 3.0, 1.0, 1.0, 0.0));
    assert_eq!(corner.points().len(), 1);
    assert_eq!(corner.points()[0].a, v(2.0, 2.0));
    assert_eq!(corner.points()[0].b, v(2.0, 2.0));
    assert_eq!(corner.points()[0].separation, 0.0);
}

#[test]
fn box_containment_uses_end_to_end_projection_and_deterministic_ties() {
    let a = rect(0.0, 0.0, 5.0, 8.0, 0.0);
    let b = rect(1.0, 0.5, 1.0, 2.0, 0.0);
    let m = hit(a, b);
    assert_eq!(m.normal, Vec2::X);
    for (p, y) in m.points().iter().zip([-1.5, 2.5]) {
        assert_eq!(p.a, v(5.0, y));
        assert_eq!(p.b, v(0.0, y));
        assert_eq!(p.separation, -5.0);
    }
    assert_eq!(m.points().len(), 2);
    assert_eq!(contact(1, a, 2, rect(6.001, 0.5, 1.0, 2.0, 0.0)), Ok(None));
    let same = rect(0.0, 0.0, 1.0, 1.0, 0.0);
    let m = hit(same, same);
    assert_eq!(m.normal, Vec2::X);
    assert_eq!(m.points().len(), 2);
    assert!(m.points().iter().all(|p| p.separation == -2.0));
}

#[test]
fn clipping_keys_track_coherent_motion_then_transition_from_vertex_to_face() {
    let a = rect(0.0, 0.0, 2.0, 2.0, 0.0);
    let at = |y| hit(a, rect(2.75, y, 1.0, 1.0, 0.0));
    let features = |m: Manifold| m.points().iter().map(|p| p.features).collect::<Vec<_>>();
    assert_eq!(features(at(0.5)), features(at(0.6)));
    assert_eq!(features(at(1.1)), features(at(1.2)));
    assert_ne!(features(at(0.9)), features(at(1.1)));
    let m = at(1.2);
    assert_eq!(m.points().len(), 2);
    let clipped = &m.points()[1];
    assert_eq!(
        clipped.features,
        [
            Feature::Vertex { x: true, y: true },
            Feature::Face(Face::new(0, false)),
        ]
    );
    assert_eq!(clipped.a, v(2.0, 2.0));
    assert_eq!(clipped.b, v(1.75, 2.0));
    assert_eq!(clipped.separation, -0.25);
}

#[test]
fn rotated_vertex_face_and_nearly_parallel_box_cases() {
    let angle = 0.37;
    let frame = Box2::new(v(-100.0, 200.0), v(2.0, 2.0), angle).unwrap();
    let rotated = frame.world_point(v(2.7, 0.25));
    let m = hit(
        Shape::Box(frame),
        rect(rotated.x, rotated.y, 1.0, 1.0, angle),
    );
    assert_eq!(m.points().len(), 2);
    near_vec(m.normal, frame.axis(0), 1e-15);
    for (p, y) in m.points().iter().zip([-0.75, 1.25]) {
        near_vec(p.a, frame.world_point(v(2.0, y)), 3e-14);
        near_vec(p.b, frame.world_point(v(1.7, y)), 3e-14);
        near(p.separation, -0.3, 3e-14);
    }

    let wide = rect(0.0, 0.0, 5.0, 1.0, 0.0);
    let diamond = rect(0.0, 2.3, 1.0, 1.0, std::f64::consts::FRAC_PI_4);
    let m = hit(wide, diamond);
    assert_eq!(m.normal, Vec2::Y);
    assert_eq!(m.points().len(), 1);
    near_vec(m.points()[0].a, v(0.0, 1.0), 4e-15);
    near_vec(m.points()[0].b, v(0.0, 2.3 - 2.0_f64.sqrt()), 4e-15);
    near(m.points()[0].separation, 1.3 - 2.0_f64.sqrt(), 4e-15);
    // Reassign IDs so the chosen reference face belongs to canonical B.
    let opposite_ids = hit(diamond, wide);
    assert_eq!(opposite_ids, m.reversed());
    assert_eq!(
        opposite_ids.points()[0].features,
        [
            Feature::Vertex { x: false, y: false },
            Feature::Face(Face::PosY)
        ]
    );

    for angle in [-1e-12, 0.0, 1e-12] {
        let m = hit(wide, rect(0.0, 1.8, 4.0, 1.0, angle));
        assert_eq!(m.points().len(), 2);
        near_vec(m.normal, Vec2::Y, 2e-12);
        for p in m.points() {
            near(p.separation, -0.2, 5e-12);
        }
    }
    let a = rect(MAX_CENTER - 1.0, -MAX_CENTER, MIN_SIZE, MAX_SIZE, 0.0);
    let b = rect(MAX_CENTER - 1.0, -MAX_CENTER, MIN_SIZE, MIN_SIZE, 1e-9);
    let m = hit(a, b);
    assert_eq!(m.points().len(), 2);
    near(m.points()[0].separation, -2.0 * MIN_SIZE, 1e-12);
}

use crate::manifold::{Face, Feature, Manifold, contact};

fn hit(a: Shape, b: Shape) -> Manifold {
    let m = contact(1, a, 2, b).unwrap().unwrap();
    assert_eq!(contact(2, b, 1, a), Ok(Some(m.reversed())));
    assert!(a.aabb().overlaps(b.aabb()));
    for p in m.points() {
        near((p.b - p.a).dot(m.normal), p.separation, 5e-10);
    }
    m
}

#[test]
fn circles_have_analytical_witnesses_including_containment_and_ties() {
    let a = disk(0.0, 0.0, 2.0);
    assert_eq!(
        contact(1, a, 2, disk(3.0_f64.next_up(), 0.0, 1.0)),
        Ok(None)
    );
    assert_eq!(contact(1, a, 1, a), Err(Error::SameId));
    for (x, radius, separation) in [
        (3.0, 1.0, 0.0),
        (2.5, 1.0, -0.5),
        (0.25, 0.5, -2.25),
        (0.0, 1.0, -3.0),
    ] {
        let m = hit(a, disk(x, 0.0, radius));
        assert_eq!(m.normal, Vec2::X);
        assert_eq!(m.points().len(), 1);
        assert_eq!(m.points()[0].a, v(2.0, 0.0));
        assert_eq!(m.points()[0].b, v(x - radius, 0.0));
        assert_eq!(m.points()[0].separation, separation);
        assert_eq!(m.points()[0].features, [Feature::Circle; 2]);
    }
    for radius in [MIN_SIZE, MAX_SIZE] {
        let m = hit(disk(0.0, 0.0, radius), disk(0.0, f64::from_bits(1), radius));
        assert_eq!(m.normal, Vec2::Y);
        assert_eq!(m.points()[0].separation, -2.0 * radius);
    }
    let m = hit(
        disk(-MAX_CENTER, MAX_CENTER, MIN_SIZE),
        disk(-MAX_CENTER + MIN_SIZE, MAX_CENTER, MIN_SIZE),
    );
    near(m.points()[0].separation, -MIN_SIZE, 1e-10);
}

#[test]
fn mixed_contacts_cover_faces_corners_and_both_dispatches() {
    let b = rect(0.0, 0.0, 4.0, 4.0, 0.0);
    for axis in 0..2 {
        for positive in [false, true] {
            let face = Face::new(axis, positive);
            let n = Vec2::ZERO.with_component(axis, face.sign());
            let a = n * 5.0;
            let c = disk(a.x, a.y, 1.0);
            let m = hit(c, b);
            assert_eq!(m.normal, -n);
            assert_eq!(m.points()[0].a, n * 4.0);
            assert_eq!(m.points()[0].b, n * 4.0);
            assert_eq!(m.points()[0].separation, 0.0);
            assert_eq!(
                m.points()[0].features,
                [Feature::Circle, Feature::Face(face)]
            );
            assert_eq!(contact(1, b, 2, c), Ok(Some(m.reversed())));
        }
    }
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            let m = hit(disk(7.0 * x, 8.0 * y, 5.0), b);
            near_vec(m.normal, v(-0.6 * x, -0.8 * y), 1e-15);
            near_vec(m.points()[0].a, v(4.0 * x, 4.0 * y), 3e-15);
            assert_eq!(m.points()[0].b, v(4.0 * x, 4.0 * y));
            assert_eq!(m.points()[0].separation, 0.0);
            assert_eq!(
                m.points()[0].features[1],
                Feature::Vertex {
                    x: x > 0.0,
                    y: y > 0.0
                }
            );
        }
    }
    let Shape::Box(rotated) = rect(-20.0, 31.0, 4.0, 4.0, 0.37) else {
        unreachable!()
    };
    for (local, radius, target, expected) in [
        (v(4.75, 1.0), 1.0, v(4.0, 1.0), -0.25),
        (v(7.0, 8.0), 5.25, v(4.0, 4.0), -0.25),
    ] {
        let center = rotated.world_point(local);
        let m = hit(disk(center.x, center.y, radius), Shape::Box(rotated));
        near(m.points()[0].separation, expected, 1e-14);
        near_vec(m.points()[0].b, rotated.world_point(target), 1e-14);
        near_vec(
            m.normal,
            rotated.world_direction((target - local).unit().unwrap()),
            1e-15,
        );
    }
    assert_eq!(
        contact(1, disk(5.0_f64.next_up(), 0.0, 1.0), 2, b),
        Ok(None)
    );
}

#[test]
fn mixed_inside_and_boundary_exits_include_the_radius() {
    let b = rect(0.0, 0.0, 4.0, 4.0, 0.0);
    for (x, y, r, depth, witness) in [
        (0.0, 0.0, 0.25, 4.25, v(4.0, 0.0)),
        (3.0, 3.0, 0.25, 1.25, v(4.0, 3.0)),
        (4.0, 1.0, 1.0, 1.0, v(4.0, 1.0)),
        (4.0, 4.0, 1.0, 1.0, v(4.0, 4.0)),
        (0.0, 0.0, MAX_SIZE, MAX_SIZE + 4.0, v(4.0, 0.0)),
    ] {
        let m = hit(disk(x, y, r), b);
        assert_eq!(m.normal, -Vec2::X);
        assert_eq!(m.points()[0].separation, -depth);
        assert_eq!(m.points()[0].a, v(x - r, y));
        assert_eq!(m.points()[0].b, witness);
        assert_eq!(m.points()[0].features[1], Feature::Face(Face::new(0, true)));
        assert_eq!(contact(1, disk(x + depth + 0.001, y, r), 2, b), Ok(None));
    }
    let thin = rect(0.0, 0.0, MIN_SIZE, MAX_SIZE, 0.0);
    assert_eq!(
        hit(disk(0.0, 0.0, MIN_SIZE), thin).points()[0].separation,
        -2.0 * MIN_SIZE
    );
}

use crate::math::Vec2;
use crate::shapes::{Box2, Circle, Error, MAX_CENTER, MAX_SIZE, MIN_SIZE, Shape};

pub(super) const fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

pub(super) fn disk(x: f64, y: f64, r: f64) -> Shape {
    Shape::Circle(Circle::new(v(x, y), r).unwrap())
}

pub(super) fn rect(x: f64, y: f64, hx: f64, hy: f64, angle: f64) -> Shape {
    Shape::Box(Box2::new(v(x, y), v(hx, hy), angle).unwrap())
}

fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} versus {expected} (allowed {tolerance})"
    );
}

fn near_vec(actual: Vec2, expected: Vec2, tolerance: f64) {
    near((actual - expected).length(), 0.0, tolerance);
}

#[test]
fn checked_inputs_distinguish_invalid_parameters() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(Circle::new(v(bad, 0.0), 1.0), Err(Error::NonFinite));
        assert_eq!(Circle::new(Vec2::ZERO, bad), Err(Error::NonFinite));
        assert_eq!(
            Box2::new(Vec2::ZERO, v(bad, 1.0), 0.0),
            Err(Error::NonFinite)
        );
        assert_eq!(
            Box2::new(Vec2::ZERO, v(1.0, bad), 0.0),
            Err(Error::NonFinite)
        );
        assert_eq!(
            Box2::new(Vec2::ZERO, v(1.0, 1.0), bad),
            Err(Error::NonFinite)
        );
    }
    for bad in [0.0, -0.0, -1.0] {
        assert_eq!(Circle::new(Vec2::ZERO, bad), Err(Error::NonPositiveSize));
        assert_eq!(
            Box2::new(Vec2::ZERO, v(1.0, bad), 0.0),
            Err(Error::NonPositiveSize)
        );
    }
    assert_eq!(
        Circle::new(v(MAX_CENTER.next_up(), 0.0), 1.0),
        Err(Error::CenterOutOfRange)
    );
    assert_eq!(
        Circle::new(Vec2::ZERO, MIN_SIZE.next_down()),
        Err(Error::SizeOutOfRange)
    );
    assert_eq!(
        Box2::new(Vec2::ZERO, v(MAX_SIZE.next_up(), 1.0), 0.0),
        Err(Error::SizeOutOfRange)
    );
    assert_eq!(
        Box2::new(Vec2::ZERO, v(1.0, 1.0), TAU.next_up()),
        Err(Error::AngleOutOfRange)
    );
}

#[test]
fn basis_is_ccw_orthonormal_and_point_and_direction_round_trip() {
    let frame = Box2::new(v(-4.0, 9.0), v(1.0, 2.0), FRAC_PI_2).unwrap();
    near_vec(frame.axis(0), Vec2::Y, 1e-15);
    near_vec(frame.axis(1), -Vec2::X, 1e-15);
    near(frame.axis(0).dot(frame.axis(1)), 0.0, 1e-15);
    near(frame.axis(0).cross(frame.axis(1)), 1.0, 1e-15);
    let local = v(0.3, -0.7);
    near_vec(frame.local_point(frame.world_point(local)), local, 2e-15);
    near_vec(
        frame.local_direction(frame.world_direction(local)),
        local,
        2e-15,
    );
    near_vec(
        frame.world_point(local) - frame.world_direction(local),
        frame.center(),
        2e-15,
    );
    let tiny = f64::from_bits(1);
    near_vec(
        v(tiny, tiny).unit().unwrap(),
        v(0.5_f64.sqrt(), 0.5_f64.sqrt()),
        1e-15,
    );
    assert!(Vec2::ZERO.unit().is_none());
}

#[test]
fn aabbs_are_inclusive_and_cover_nested_shapes() {
    let a = rect(-2.0, 0.0, 1.0, 2.0, 0.0).aabb();
    assert!(a.overlaps(disk(0.0, 0.0, 1.0).aabb()));
    assert!(!a.overlaps(disk(0.001, 0.0, 1.0).aabb()));
    assert!(a.overlaps(disk(-2.0, 1.99, 0.1).aabb()));
    let inner = disk(-2.0, 0.0, 0.1).aabb();
    assert!(a.contains(inner.min()) && a.contains(inner.max()));
    assert!(a.contains(a.max()));
}

#[test]
fn outward_bounds_cover_rounded_vertices_across_scales() {
    for (center, half) in [
        (Vec2::ZERO, v(MIN_SIZE, MIN_SIZE)),
        (v(-37.0, -19.0), v(2.0, 6.0)),
        (v(-MAX_CENTER, MAX_CENTER), v(MAX_SIZE, MIN_SIZE)),
        (v(MAX_CENTER, -MAX_CENTER), v(MIN_SIZE, MAX_SIZE)),
        (v(MAX_CENTER, MAX_CENTER), v(MIN_SIZE, MIN_SIZE)),
    ] {
        for index in -50..=50 {
            let b = Box2::new(center, half, f64::from(index) * TAU / 50.0).unwrap();
            let bounds = Shape::Box(b).aabb();
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                assert!(bounds.contains(b.world_point(v(x * half.x, y * half.y))));
            }
        }
    }
    for radius in [MIN_SIZE, MAX_SIZE] {
        let c = Circle::new(v(-MAX_CENTER, MAX_CENTER), radius).unwrap();
        let bounds = Shape::Circle(c).aabb();
        for axis in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            assert!(bounds.contains(c.center() + axis * radius));
        }
    }
}
