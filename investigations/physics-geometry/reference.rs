//! Explicit polygon reference. Boolean box overlap is determined by edge
//! crossings or vertex containment. Projection clearance is audited separately.

use crate::fixtures::{Kind, Pair, Spec, rotate};
use crate::manifold::{Face, Feature};
use crate::math::Vec2;

type Polygon = [Vec2; 4];

fn vertices(half: Vec2, angle: f64, offset: Vec2) -> Polygon {
    [
        Vec2::new(-half.x, -half.y),
        Vec2::new(half.x, -half.y),
        Vec2::new(half.x, half.y),
        Vec2::new(-half.x, half.y),
    ]
    .map(|p| rotate(p, angle) + offset)
}

fn edges(poly: &Polygon) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    (0..4).map(|i| (poly[i], poly[(i + 1) % 4]))
}

fn inside(poly: &Polygon, p: Vec2) -> bool {
    edges(poly).all(|(a, b)| (b - a).cross(p - a) >= 0.0)
}

fn on_segment(a: Vec2, b: Vec2, p: Vec2) -> bool {
    a.x.min(b.x) <= p.x && p.x <= a.x.max(b.x) && a.y.min(b.y) <= p.y && p.y <= a.y.max(b.y)
}

fn intersects(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let side_c = (b - a).cross(c - a);
    let side_d = (b - a).cross(d - a);
    let side_a = (d - c).cross(a - c);
    let side_b = (d - c).cross(b - c);
    let opposite = |x, y| (x < 0.0 && y > 0.0) || (x > 0.0 && y < 0.0);
    (opposite(side_c, side_d) && opposite(side_a, side_b))
        || (side_c == 0.0 && on_segment(a, b, c))
        || (side_d == 0.0 && on_segment(a, b, d))
        || (side_a == 0.0 && on_segment(c, d, a))
        || (side_b == 0.0 && on_segment(c, d, b))
}

fn distance_to_edge(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let edge = b - a;
    let fraction = (p - a).dot(edge) / edge.dot(edge);
    (p - (a + edge * fraction.clamp(0.0, 1.0))).length()
}

pub struct Expected {
    pub hit: bool,
    // Directional translation clearance, whose sign is independent of Boolean
    // polygon intersection for boxes. Only use it for comparisons with bounds.
    pub gap: f64,
}

pub fn classify(Pair(a, b): Pair) -> Expected {
    // World axes with a shared translation to A's center. This avoids loss of
    // precision from constructing the oracle's vertices at a large origin.
    let delta = b.center - a.center;
    match (a.kind, b.kind) {
        (Kind::Circle(ra), Kind::Circle(rb)) => {
            let sum = ra + rb;
            Expected {
                hit: delta.dot(delta) <= sum * sum,
                gap: (delta.dot(delta) - sum * sum) / (delta.length() + sum),
            }
        }
        (Kind::Circle(r), Kind::Box { half, angle }) => mixed(delta, r, half, angle),
        (Kind::Box { half, angle }, Kind::Circle(r)) => mixed(-delta, r, half, angle),
        (
            Kind::Box {
                half: ha,
                angle: aa,
            },
            Kind::Box {
                half: hb,
                angle: ab,
            },
        ) => {
            let a = vertices(ha, aa, Vec2::ZERO);
            let b = vertices(hb, ab, delta);
            let hit = inside(&a, b[0])
                || inside(&b, a[0])
                || edges(&a).any(|(p, q)| edges(&b).any(|(r, s)| intersects(p, q, r, s)));
            // Clearance uses independent vertex projections on the analytic
            // axes. Normalizing the difference of two vertices on the short
            // edge of a thin box magnifies cancellation.
            let mut gap = f64::NEG_INFINITY;
            for axis in [
                rotate(Vec2::X, aa),
                rotate(Vec2::Y, aa),
                rotate(Vec2::X, ab),
                rotate(Vec2::Y, ab),
            ] {
                let (amin, amax) = interval(&a, axis);
                let (bmin, bmax) = interval(&b, axis);
                gap = gap.max((bmin - amax).max(amin - bmax));
            }
            Expected { hit, gap }
        }
    }
}

fn interval(points: &Polygon, axis: Vec2) -> (f64, f64) {
    points
        .iter()
        .map(|p| p.dot(axis))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        })
}

fn mixed(delta: Vec2, radius: f64, half: Vec2, angle: f64) -> Expected {
    let polygon = vertices(half, angle, Vec2::ZERO);
    let circle = -delta;
    let distance = edges(&polygon)
        .map(|(a, b)| distance_to_edge(circle, a, b))
        .fold(f64::INFINITY, f64::min);
    let gap = if inside(&polygon, circle) {
        -distance - radius
    } else {
        distance - radius
    };
    Expected {
        hit: gap <= 0.0,
        gap,
    }
}

pub fn witness_error(spec: Spec, point: Vec2, feature: Feature) -> Option<f64> {
    let point = point - spec.center;
    match (spec.kind, feature) {
        (Kind::Circle(radius), Feature::Circle) => Some((point.length() - radius).abs()),
        (Kind::Box { half, angle }, Feature::Face(face)) => {
            let v = vertices(half, angle, Vec2::ZERO);
            let start = match face {
                Face::NegX => 3,
                Face::PosX => 1,
                Face::NegY => 0,
                Face::PosY => 2,
            };
            Some(distance_to_edge(point, v[start], v[(start + 1) % 4]))
        }
        (Kind::Box { half, angle }, Feature::Vertex { x, y }) => {
            let idx = match (x, y) {
                (false, false) => 0,
                (true, false) => 1,
                (true, true) => 2,
                (false, true) => 3,
            };
            Some((point - vertices(half, angle, Vec2::ZERO)[idx]).length())
        }
        _ => None,
    }
}
