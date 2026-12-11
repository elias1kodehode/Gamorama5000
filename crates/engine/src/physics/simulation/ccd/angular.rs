//! Ordered interval search along one constant-velocity segment.

use super::super::wrap_angle;
use super::sweep::Motion;
use super::{CONTACT_SKIN, CcdStats};
use crate::physics::PhysicsError;
use crate::physics::collision::query::shapes_overlap;
use crate::physics::geometry::{Box2, Shape, Vec2, projected_radius};

const PAIR_SAMPLES: usize = 8_192;
const TICK_SAMPLES: usize = 262_144;
const MAX_DEPTH: u8 = 60;
const REFINE_DISTANCE: f64 = 1e-9;
const REFINE_TIME: f64 = 1e-10;
const MAX_DRIFT: f64 = 2e-7;
pub(super) const MAX_TIME_ERROR: f64 = 2e-7;
const CONTACT_RELEASE: f64 = 2.0 * CONTACT_SKIN;

pub(super) enum Prediction {
    Clear,
    Hit(f64),
    Unresolved { from: f64, error: PhysicsError },
}

fn inconclusive(from: f64) -> Prediction {
    Prediction::Unresolved {
        from,
        error: PhysicsError::SimulationNumerical("CCD angular impact unresolved"),
    }
}

pub(super) fn predict(
    a: Motion,
    b: Motion,
    end: f64,
    left: f64,
    minimum: f64,
    was_solved: bool,
    stats: &mut CcdStats,
) -> Result<Prediction, PhysicsError> {
    let relative = b.linear - a.linear;
    let radius = |m: Motion| match m.shape {
        Shape::Box(rect) if m.angular != 0.0 => rect.half().length(),
        _ => 0.0,
    };
    let angular_speed = radius(a) * a.angular.abs() + radius(b) * b.angular.abs();
    let speed = ((relative.length() + angular_speed) * (1.0 + 8.0 * f64::EPSILON)).next_up();
    if speed * left <= minimum {
        return Ok(Prediction::Clear);
    }
    // Cover coordinates used by the eventual manifold and angular phase
    // arithmetic as well as the relative-frame separation calculation.
    let scale = 1.0
        + a.shape.center().max_abs()
        + b.shape.center().max_abs()
        + (a.linear.length() + b.linear.length() + angular_speed) * end;
    let roundoff = 32.0 * f64::EPSILON * scale;
    if !speed.is_finite() || !roundoff.is_finite() {
        return Err(PhysicsError::SimulationNumerical("CCD angular motion"));
    }
    stats.toi_tests += 1;
    stats.angular_tests += 1;
    let initial = shapes_overlap(a.shape, b.shape)
        || (was_solved
            && shapes_overlap(a.shape.padded(CONTACT_SKIN), b.shape.padded(CONTACT_SKIN)));
    stats.initial_overlaps += usize::from(initial);
    let pair_start = stats.angular_samples;
    let mut search = Search {
        a,
        b,
        offset: b.shape.center() - a.shape.center(),
        relative,
        speed,
        roundoff,
        samples: &mut stats.angular_samples,
        pair_start,
        uncertain: None,
    };
    let start = if initial {
        match search.crossing(0.0, end, Crossing::Release)? {
            Prediction::Hit(time) => time,
            other => return Ok(other),
        }
    } else {
        0.0
    };
    search.crossing(start, end, Crossing::Entry)
}

#[derive(Clone, Copy)]
enum Crossing {
    Entry,
    Release,
}

struct Search<'stats> {
    a: Motion,
    b: Motion,
    offset: Vec2,
    relative: Vec2,
    speed: f64,
    roundoff: f64,
    samples: &'stats mut usize,
    pair_start: usize,
    uncertain: Option<f64>,
}

impl Search<'_> {
    fn crossing(
        &mut self,
        start: f64,
        end: f64,
        kind: Crossing,
    ) -> Result<Prediction, PhysicsError> {
        self.uncertain = None;
        match self.interval(start, end, kind, 0)? {
            Prediction::Clear => Ok(self.uncertain.map_or(Prediction::Clear, inconclusive)),
            result => Ok(result),
        }
    }

    fn interval(
        &mut self,
        start: f64,
        end: f64,
        kind: Crossing,
        depth: u8,
    ) -> Result<Prediction, PhysicsError> {
        if let Some(first) = self.uncertain
            && self.too_late(first, start)
        {
            return Ok(inconclusive(first));
        }
        if *self.samples - self.pair_start == PAIR_SAMPLES {
            return Ok(Prediction::Unresolved {
                from: self.uncertain.unwrap_or(start),
                error: PhysicsError::SimulationLimit("CCD angular samples per pair"),
            });
        }
        if *self.samples == TICK_SAMPLES {
            return Err(PhysicsError::SimulationLimit(
                "CCD angular samples per tick",
            ));
        }
        *self.samples += 1;
        let middle = start.midpoint(end);
        let offset = self.offset + self.relative * middle;
        let shapes = [sample(self.a, middle), sample(self.b, middle)];
        let (clearance, axis) = separation(shapes[0], shapes[1], offset, kind);
        // A fixed support plane cannot move faster than relative center speed
        // plus the sum of the two rotating support radii times angular speed.
        let half_width = (middle - start).max(end - middle);
        let range = (self.speed * half_width + self.roundoff).next_up();
        let omega = [self.a.angular, self.b.angular];
        match kind {
            Crossing::Entry if clearance > range => return Ok(Prediction::Clear),
            Crossing::Release => {
                if clearance + range < 2.0 * CONTACT_RELEASE {
                    return Ok(Prediction::Clear);
                }
                if clearance - range > CONTACT_RELEASE {
                    // The entire preceding half is already separated.
                    return Ok(Prediction::Hit(middle));
                }
                if clearance > CONTACT_RELEASE + self.roundoff
                    && axis.is_some_and(|axis| {
                        projected_lower(shapes, offset, self.relative, omega, axis, half_width)
                            > self.roundoff
                    })
                {
                    return Ok(Prediction::Hit(middle));
                }
                if release_upper(shapes, offset, self.relative, omega, half_width) + self.roundoff
                    < 2.0 * CONTACT_RELEASE
                    || face_bounds(shapes, offset, self.relative, omega, half_width).1
                        + self.roundoff
                        < 2.0 * CONTACT_RELEASE
                {
                    return Ok(Prediction::Clear);
                }
            }
            Crossing::Entry => {
                if clearance > self.roundoff
                    && (axis.is_some_and(|axis| {
                        projected_lower(shapes, offset, self.relative, omega, axis, half_width)
                            > self.roundoff
                    }) || face_bounds(shapes, offset, self.relative, omega, half_width).0
                        > self.roundoff)
                {
                    return Ok(Prediction::Clear);
                }
            }
        }
        let terminal = (end - start <= REFINE_TIME
            && self.speed * (end - start) <= REFINE_DISTANCE.max(self.roundoff))
            || depth == MAX_DEPTH
            || middle == start
            || middle == end;
        if terminal {
            let first = *self.uncertain.get_or_insert(start);
            if self.too_late(first, middle) {
                return Ok(inconclusive(first));
            }
            return Ok(
                if matches!(kind, Crossing::Entry) && clearance < -self.roundoff {
                    Prediction::Hit(middle)
                } else {
                    Prediction::Clear
                },
            );
        }
        match self.interval(start, middle, kind, depth + 1)? {
            Prediction::Clear => self.interval(middle, end, kind, depth + 1),
            result => Ok(result),
        }
    }

    fn too_late(&self, first: f64, time: f64) -> bool {
        time - first > MAX_TIME_ERROR || self.speed * (time - first) > MAX_DRIFT
    }
}

fn sample(motion: Motion, time: f64) -> Shape {
    match motion.shape {
        Shape::Box(rect) if motion.angular != 0.0 => {
            Shape::Box(rect.with_angle(wrap_angle(motion.angle + motion.angular * time)))
        }
        shape => shape,
    }
}

pub(super) fn overlaps_at(a: Motion, b: Motion, time: f64) -> bool {
    let actual = |motion: Motion| sample(motion, time).translated(motion.linear * time);
    shapes_overlap(actual(a), actual(b))
}

fn separation(a: Shape, b: Shape, offset: Vec2, kind: Crossing) -> (f64, Option<Vec2>) {
    match (a, b) {
        (Shape::Box(rect), Shape::Circle(circle)) => circle_gap(rect, offset, circle.radius()),
        (Shape::Circle(circle), Shape::Box(rect)) => {
            let (gap, axis) = circle_gap(rect, -offset, circle.radius());
            (gap, axis.map(|axis| -axis))
        }
        (Shape::Box(a), Shape::Box(b)) => {
            let mut gap = f64::NEG_INFINITY;
            let mut best_axis = Vec2::ZERO;
            for (reference, other) in [(a, b), (b, a)] {
                for i in 0..2 {
                    let axis = reference.axis(i);
                    let projection = offset.dot(axis);
                    let separation = projection.abs()
                        - (reference.half().component(i) + projected_radius(other, axis));
                    if separation > gap {
                        gap = separation;
                        best_axis = axis * projection.signum();
                    }
                }
            }
            // Outside a vertex, a face gap is only a lower bound on distance.
            // Release culling needs an upper bound, so check closest vertices.
            let clearance = if gap > 0.0 && matches!(kind, Crossing::Release) {
                vertex_gap(a, b, offset).min(vertex_gap(b, a, -offset))
            } else {
                gap
            };
            (clearance, (gap > 0.0).then_some(best_axis))
        }
        (Shape::Circle(_), Shape::Circle(_)) => unreachable!("circle spin uses linear casts"),
    }
}

fn circle_gap(rect: Box2, offset: Vec2, radius: f64) -> (f64, Option<Vec2>) {
    let local = rect.local_direction(offset);
    let x = local.x.abs() - rect.half().x;
    let y = local.y.abs() - rect.half().y;
    let outside = Vec2::new(x.max(0.0), y.max(0.0));
    let distance = outside.length();
    let gap = distance + x.max(y).min(0.0) - radius;
    let axis = (gap > 0.0).then(|| {
        rect.world_direction(
            Vec2::new(outside.x * local.x.signum(), outside.y * local.y.signum())
                * distance.recip(),
        )
    });
    (gap, axis)
}

fn projected_lower(
    shapes: [Shape; 2],
    offset: Vec2,
    velocity: Vec2,
    omega: [f64; 2],
    axis: Vec2,
    half: f64,
) -> f64 {
    let projected = |dt: f64| {
        let mut gap = offset.dot(axis) + dt * velocity.dot(axis);
        for (shape, spin) in shapes.into_iter().zip(omega) {
            gap -= match shape {
                Shape::Circle(circle) => circle.radius(),
                Shape::Box(rect) => {
                    let turn = spin * dt;
                    let x = rect.axis(0).dot(axis);
                    let y = rect.axis(1).dot(axis);
                    let support =
                        (x + y * turn).abs() * rect.half().x + (y - x * turn).abs() * rect.half().y;
                    support + 0.5 * rect.half().length() * turn.powi(2)
                }
            };
        }
        gap
    };
    // The linearized support is a maximum of linear vertex projections.
    // Subtracting the two supports gives a concave gap. Its minimum is at
    // an endpoint. The quadratic remainder bounds the rotation error.
    projected(-half).min(projected(half))
}

fn vertex_gap(a: Box2, b: Box2, offset: Vec2) -> f64 {
    closest_vertex(a, b, offset).0
}

fn closest_vertex(a: Box2, b: Box2, offset: Vec2) -> (f64, [Vec2; 2]) {
    let mut best = (f64::INFINITY, [Vec2::ZERO; 2]);
    for x in [-a.half().x, a.half().x] {
        for y in [-a.half().y, a.half().y] {
            let vertex = a.world_direction(Vec2::new(x, y));
            let local = b.local_direction(vertex - offset);
            let clamped = b.clamp_local(local);
            let distance = (local - clamped).length();
            if distance < best.0 {
                best = (distance, [vertex, b.world_direction(clamped)]);
            }
        }
    }
    best
}

fn release_upper(
    [a, b]: [Shape; 2],
    offset: Vec2,
    velocity: Vec2,
    [omega_a, omega_b]: [f64; 2],
    half: f64,
) -> f64 {
    let ([arm_a, arm_b], margin) = match (a, b) {
        (Shape::Box(rect), Shape::Circle(circle)) => (
            [
                rect.world_direction(rect.clamp_local(rect.local_direction(offset))),
                Vec2::ZERO,
            ],
            circle.radius(),
        ),
        (Shape::Circle(circle), Shape::Box(rect)) => (
            [
                Vec2::ZERO,
                rect.world_direction(rect.clamp_local(rect.local_direction(-offset))),
            ],
            circle.radius(),
        ),
        (Shape::Box(a), Shape::Box(b)) => {
            let (gap_a, arms_a) = closest_vertex(a, b, offset);
            let (gap_b, [on_b, on_a]) = closest_vertex(b, a, -offset);
            (if gap_a <= gap_b { arms_a } else { [on_a, on_b] }, 0.0)
        }
        (Shape::Circle(_), Shape::Circle(_)) => unreachable!("circle spin uses linear casts"),
    };
    // Material-point distance bounds separation from above. The maximum
    // length of the linearized difference occurs at an endpoint. Add the
    // centripetal acceleration remainder for the two rotating points.
    let delta = offset + arm_b - arm_a;
    let change = (velocity + arm_b.perp() * omega_b - arm_a.perp() * omega_a) * half;
    let curvature = 0.5
        * (arm_a.length() * (omega_a * half).powi(2) + arm_b.length() * (omega_b * half).powi(2));
    (delta - change).length().max((delta + change).length()) + curvature - margin
}

// Bound the separation on moving face axes. In the reference box's frame,
// the center offset and the opposing support evolve with different angular
// velocities. Keeping their first derivatives together avoids charging
// tangential sliding as if it were normal separation.
fn face_bounds(
    [a, b]: [Shape; 2],
    offset: Vec2,
    velocity: Vec2,
    [omega_a, omega_b]: [f64; 2],
    half: f64,
) -> (f64, f64) {
    let moving_projection = |axis: Vec2, center: Vec2, velocity: Vec2, spin: f64| {
        let turn = spin * half;
        let travel = velocity.length() * half;
        let remainder = (center.length() + travel) * 0.5 * turn.powi(2) + travel * turn.abs();
        let initial = center.dot(axis);
        let change = half * velocity.dot(axis) + turn * center.dot(axis.perp());
        (initial, change, remainder)
    };
    let disk_gap = |rect: Box2, offset: Vec2, velocity: Vec2, spin: f64, radius: f64| {
        let bounds = |i| {
            let (center, change, error) = moving_projection(rect.axis(i), offset, velocity, spin);
            let base = center.abs() - rect.half().component(i);
            let deviation = change.abs() + error;
            (base - deviation, (base + deviation).max(0.0))
        };
        let x = bounds(0);
        let y = bounds(1);
        (x.0.max(y.0) - radius, x.1.hypot(y.1) - radius)
    };
    match (a, b) {
        (Shape::Box(a), Shape::Circle(b)) => disk_gap(a, offset, velocity, omega_a, b.radius()),
        (Shape::Circle(a), Shape::Box(b)) => disk_gap(b, -offset, -velocity, omega_b, a.radius()),
        (Shape::Box(a), Shape::Box(b)) => {
            let mut upper: f64 = 0.0;
            let mut lower = f64::NEG_INFINITY;
            for (rect, other, center, speed, spin, other_spin) in [
                (a, b, offset, velocity, omega_a, omega_b),
                (b, a, -offset, -velocity, omega_b, omega_a),
            ] {
                let turn = (other_spin - spin) * half;
                let support_error = 0.5 * other.half().length() * turn.powi(2);
                for i in 0..2 {
                    for sign in [-1.0, 1.0] {
                        let axis = rect.axis(i) * sign;
                        let (center, change, error) = moving_projection(axis, center, speed, spin);
                        let local = other.local_direction(axis);
                        let vertex = other.world_direction(Vec2::new(
                            other.half().x * local.x.signum(),
                            other.half().y * local.y.signum(),
                        ));
                        let face_gap = center - rect.half().component(i) - vertex.dot(axis);
                        let gap_change = change - turn * vertex.perp().dot(axis);
                        upper = upper.max(face_gap + gap_change.abs() + error + support_error);
                        let endpoint = |dt: f64| {
                            let support = (local.x + dt * turn * local.y).abs() * other.half().x
                                + (local.y - dt * turn * local.x).abs() * other.half().y;
                            center + dt * change - rect.half().component(i) - support
                        };
                        lower =
                            lower.max(endpoint(-1.0).min(endpoint(1.0)) - error - support_error);
                    }
                }
            }
            // The Minkowski rectangle sum has adjacent face normals at most
            // 90 degrees apart. The largest positive face gap therefore
            // bounds Euclidean distance from below by distance / sqrt(2).
            (lower, upper * std::f64::consts::SQRT_2)
        }
        (Shape::Circle(_), Shape::Circle(_)) => unreachable!("circle spin uses linear casts"),
    }
}
