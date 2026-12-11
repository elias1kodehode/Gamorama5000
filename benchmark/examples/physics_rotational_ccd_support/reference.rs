//! Independent polygon reference using world vertices and point-to-edge distances.

use super::{FixtureBody, Shape2d};

type Point = [f64; 2];

pub enum Entry {
    Hit(f64),
    Clear,
    Persistent,
    Unresolved,
}

pub fn entry(bodies: [FixtureBody; 2], hz: u32) -> Entry {
    const PARTS: u32 = 32_768;
    let hz = f64::from(hz);
    let start = geometry(bodies, hz, 0.0).0;
    if start <= 0.0 {
        return Entry::Persistent;
    }
    let speed: f64 = bodies
        .iter()
        .map(|body| {
            let [x, y] = body.velocity.linear;
            let rotation = match body.shape {
                Shape2d::Box {
                    half_extents: [x, y],
                } => x.hypot(y) * body.velocity.angular.abs(),
                Shape2d::Circle { .. } => 0.0,
            };
            x.hypot(y) + rotation
        })
        .sum();
    let resolution = 0.5 * speed / hz / f64::from(PARTS) + 1e-12;
    let mut smallest = start;
    for i in 1..=PARTS {
        let fraction = f64::from(i) / f64::from(PARTS);
        let gap = geometry(bodies, hz, fraction).0;
        smallest = smallest.min(gap);
        if gap <= 0.0 {
            let mut lo = f64::from(i - 1) / f64::from(PARTS);
            let mut hi = fraction;
            for _ in 0..45 {
                let mid = lo.midpoint(hi);
                if geometry(bodies, hz, mid).0 > 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return Entry::Hit(hi);
        }
    }
    if smallest > resolution {
        Entry::Clear
    } else {
        Entry::Unresolved
    }
}

pub fn geometry(bodies: [FixtureBody; 2], hz: f64, fraction: f64) -> (f64, Point) {
    let [a, b] = bodies;
    let t = fraction / hz;
    let a = vertices(a, t);
    let center = position(b, t);
    match b.shape {
        Shape2d::Circle { radius } => circle(a, center, radius),
        Shape2d::Box { .. } => polygons(a, vertices(b, t)),
    }
}

fn position(body: FixtureBody, t: f64) -> Point {
    plus(body.pose.position, mul(body.velocity.linear, t))
}

fn vertices(body: FixtureBody, t: f64) -> [Point; 4] {
    let Shape2d::Box {
        half_extents: [x, y],
    } = body.shape
    else {
        unreachable!()
    };
    let th = body.pose.angle + body.velocity.angular * t;
    let c = th.cos();
    let s = th.sin();
    let center = position(body, t);
    [[-x, -y], [x, -y], [x, y], [-x, y]].map(|[x, y]| plus(center, [x * c - y * s, x * s + y * c]))
}

fn circle(polygon: [Point; 4], center: Point, radius: f64) -> (f64, Point) {
    let mut min = f64::INFINITY;
    let mut normal = [0.0; 2];
    let mut inside = true;
    for i in 0..4 {
        let a = polygon[i];
        let edge = sub(polygon[(i + 1) % 4], a);
        let rel = sub(center, a);
        inside &= dot(rel, [-edge[1], edge[0]]) >= 0.0;
        let u = (dot(rel, edge) / dot(edge, edge)).clamp(0.0, 1.0);
        let delta = sub(rel, mul(edge, u));
        let distance = delta[0].hypot(delta[1]);
        if distance < min {
            min = distance;
            normal = mul(delta, distance.recip());
        }
    }
    if inside {
        (-min - radius, mul(normal, -1.0))
    } else {
        (min - radius, normal)
    }
}

fn polygons(a: [Point; 4], b: [Point; 4]) -> (f64, Point) {
    let mut best = (f64::NEG_INFINITY, [0.0; 2]);
    for polygon in [a, b] {
        for i in 0..2 {
            let [x, y] = sub(polygon[i + 1], polygon[i]);
            let axis = mul([-y, x], x.hypot(y).recip());
            let [amin, amax] = project(a, axis);
            let [bmin, bmax] = project(b, axis);
            for (gap, normal) in [(bmin - amax, axis), (amin - bmax, mul(axis, -1.0))] {
                if gap > best.0 {
                    best = (gap, normal);
                }
            }
        }
    }
    best
}

fn project(polygon: [Point; 4], axis: Point) -> Point {
    polygon
        .into_iter()
        .map(|p| dot(p, axis))
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[min, max], x| {
            [min.min(x), max.max(x)]
        })
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn plus(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Point, x: f64) -> Point {
    [a[0] * x, a[1] * x]
}
