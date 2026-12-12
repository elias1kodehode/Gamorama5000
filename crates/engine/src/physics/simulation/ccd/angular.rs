//! Ordered interval search along one constant-velocity segment.

use super::super::wrap_angle;
use super::sweep::Motion;
use super::{CONTACT_SKIN, CcdStats};
use crate::physics::PhysicsError;
use crate::physics::collision::query::shapes_overlap;
use crate::physics::geometry::{Box2, Shape, Vec2, projected_radius};

const PAIR_SAMPLES: usize = 8_192;
pub(super) const TICK_SAMPLES: usize = 262_144;
const MAX_DEPTH: u8 = 60;
const REFINE_DISTANCE: f64 = 1e-9;
const REFINE_TIME: f64 = 1e-10;
const MAX_DRIFT: f64 = 2e-7;
pub(super) const MAX_TIME_ERROR: f64 = 2e-7;
const CONTACT_RELEASE: f64 = 2.0 * CONTACT_SKIN;
const MAX_SENSOR_INTERVALS: usize = 64;

pub(in crate::physics) enum Prediction {
    Clear,
    Hit(f64),
    Unresolved { from: f64, error: PhysicsError },
}

/// Constant pose rates over either seconds or a normalized query interval.
#[derive(Clone, Copy)]
pub(in crate::physics) struct Trajectory {
    pub shape: Shape,
    pub linear: Vec2,
    pub angle: f64,
    pub angular: f64,
}

impl From<Motion> for Trajectory {
    fn from(motion: Motion) -> Self {
        Self {
            shape: motion.shape,
            linear: motion.linear,
            angle: motion.angle,
            angular: motion.angular,
        }
    }
}

#[derive(Clone, Copy)]
struct PairPath {
    a: Trajectory,
    b: Trajectory,
    offset: Vec2,
    relative: Vec2,
    relative_speed: f64,
    radii: [f64; 2],
    speed: f64,
    roundoff: f64,
}

impl PairPath {
    fn new(a: Trajectory, b: Trajectory, end: f64) -> Self {
        let relative = b.linear - a.linear;
        let radius = |m: Trajectory| match m.shape {
            Shape::Box(rect) => rect.half().length(),
            _ => 0.0,
        };
        let radii = [radius(a), radius(b)];
        let angular_speed = radii[0] * a.angular.abs() + radii[1] * b.angular.abs();
        let relative_speed = relative.length();
        let speed = ((relative_speed + angular_speed) * (1.0 + 8.0 * f64::EPSILON)).next_up();
        // Include world-coordinate and phase arithmetic in the error bound.
        let scale = 1.0
            + a.shape.center().max_abs()
            + b.shape.center().max_abs()
            + (a.linear.length() + b.linear.length() + angular_speed) * end;
        Self {
            a,
            b,
            offset: b.shape.center() - a.shape.center(),
            relative,
            relative_speed,
            radii,
            speed,
            roundoff: 32.0 * f64::EPSILON * scale,
        }
    }

    fn sample(self, time: f64) -> ([Shape; 2], Vec2) {
        (
            [sample(self.a, time), sample(self.b, time)],
            self.offset + self.relative * time,
        )
    }
}

/// First observed interior intersection for a separated angular pair.
pub(in crate::physics) fn first_witness(
    a: Trajectory,
    b: Trajectory,
    end: f64,
    samples: &mut usize,
    limit: usize,
) -> Result<Prediction, PhysicsError> {
    Search::new(PairPath::new(a, b, end), samples, limit).crossing(0.0, end, Crossing::Entry)
}

/// Test a swept moving-face bound for a prefix. This evaluates an interval
/// enclosure without sampling the separation or classifying an interior pose.
pub(in crate::physics) fn separated_prefix(a: Trajectory, b: Trajectory, end: f64) -> bool {
    let path = PairPath::new(a, b, 1.0);
    prefix_lower_bound(path, end) > path.roundoff
}

fn prefix_lower_bound(path: PairPath, end: f64) -> f64 {
    let middle = end * 0.5;
    let half = middle.max(end - middle);
    let (shapes, offset) = path.sample(middle);
    signed_face_bounds::<true, false>(shapes, offset, path, half).0
}

fn inconclusive(from: f64) -> Prediction {
    Prediction::Unresolved {
        from,
        error: PhysicsError::SimulationNumerical("CCD angular impact unresolved"),
    }
}

#[derive(Clone, Copy)]
pub(super) struct AngularPair {
    pub a: Trajectory,
    pub b: Trajectory,
    pub was_solved: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Window {
    pub end: f64,
    pub left: f64,
    pub prefix: Option<f64>,
    pub minimum: f64,
}

pub(super) fn predict(
    AngularPair { a, b, was_solved }: AngularPair,
    Window {
        end,
        left,
        prefix,
        minimum,
    }: Window,
    stats: &mut CcdStats,
    limit: usize,
) -> Result<Prediction, PhysicsError> {
    let path = PairPath::new(a, b, end);
    if path.speed * left <= minimum {
        return Ok(Prediction::Clear);
    }
    if !path.speed.is_finite() || !path.roundoff.is_finite() {
        return Err(PhysicsError::SimulationNumerical("CCD angular motion"));
    }
    if !was_solved && let Some(prefix) = prefix {
        stats.angular_prefix_checks += 1;
        if prefix_lower_bound(path, prefix) > path.roundoff + CONTACT_SKIN {
            stats.angular_prefix_exclusions += 1;
            return Ok(Prediction::Clear);
        }
    }
    stats.toi_tests += 1;
    stats.angular_tests += 1;
    let initial = shapes_overlap(a.shape, b.shape)
        || (was_solved
            && shapes_overlap(a.shape.padded(CONTACT_SKIN), b.shape.padded(CONTACT_SKIN)));
    stats.initial_overlaps += usize::from(initial);
    let mut search = Search::new(path, &mut stats.angular_samples, limit);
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
    path: PairPath,
    samples: &'stats mut usize,
    pair_start: usize,
    limit: usize,
    uncertain: Option<f64>,
}

impl<'stats> Search<'stats> {
    fn new(path: PairPath, samples: &'stats mut usize, limit: usize) -> Self {
        let pair_start = *samples;
        Self {
            path,
            samples,
            pair_start,
            limit,
            uncertain: None,
        }
    }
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
        if *self.samples == self.limit {
            return Err(PhysicsError::SimulationLimit(
                "CCD angular samples per tick",
            ));
        }
        *self.samples += 1;
        let middle = start.midpoint(end);
        let (shapes, offset) = self.path.sample(middle);
        let PairPath {
            a,
            b,
            relative,
            speed,
            roundoff,
            ..
        } = self.path;
        let (clearance, axis) = separation(shapes[0], shapes[1], offset, kind);
        // A fixed support plane cannot move faster than relative center speed
        // plus the sum of the two rotating support radii times angular speed.
        let half_width = (middle - start).max(end - middle);
        let range = (speed * half_width + roundoff).next_up();
        let omega = [a.angular, b.angular];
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
                if clearance > CONTACT_RELEASE + roundoff
                    && axis.is_some_and(|axis| {
                        projected_lower(shapes, offset, self.path, axis, half_width) > roundoff
                    })
                {
                    return Ok(Prediction::Hit(middle));
                }
                if release_upper(shapes, offset, relative, omega, half_width) + roundoff
                    < 2.0 * CONTACT_RELEASE
                    || release_face_upper(shapes, offset, self.path, half_width) + roundoff
                        < 2.0 * CONTACT_RELEASE
                {
                    return Ok(Prediction::Clear);
                }
            }
            Crossing::Entry => {
                if clearance > roundoff
                    && (axis.is_some_and(|axis| {
                        projected_lower(shapes, offset, self.path, axis, half_width) > roundoff
                    }) || signed_face_bounds::<true, false>(
                        shapes, offset, self.path, half_width,
                    )
                    .0 > roundoff)
                {
                    return Ok(Prediction::Clear);
                }
            }
        }
        let terminal = (end - start <= REFINE_TIME
            && speed * (end - start) <= REFINE_DISTANCE.max(roundoff))
            || depth == MAX_DEPTH
            || middle == start
            || middle == end;
        if terminal {
            let first = *self.uncertain.get_or_insert(start);
            if self.too_late(first, middle) {
                return Ok(inconclusive(first));
            }
            return Ok(
                if matches!(kind, Crossing::Entry) && clearance < -roundoff {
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
        time - first > MAX_TIME_ERROR || self.path.speed * (time - first) > MAX_DRIFT
    }
}

fn sample(motion: Trajectory, time: f64) -> Shape {
    match motion.shape {
        Shape::Box(rect) if motion.angular != 0.0 => {
            Shape::Box(rect.with_angle(wrap_angle(motion.angle + motion.angular * time)))
        }
        shape => shape,
    }
}

pub(in crate::physics) fn shape_at(motion: Trajectory, time: f64) -> Shape {
    sample(motion, time).translated(motion.linear * time)
}

pub(super) fn overlaps_at(a: Motion, b: Motion, time: f64) -> bool {
    shapes_overlap(shape_at(a.into(), time), shape_at(b.into(), time))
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

fn projected_lower(shapes: [Shape; 2], offset: Vec2, path: PairPath, axis: Vec2, half: f64) -> f64 {
    let offset = offset.dot(axis);
    let speed = path.relative.dot(axis);
    let ends = [-half, half];
    let mut gaps = ends.map(|time| offset + time * speed);
    for ((shape, spin), radius) in shapes
        .into_iter()
        .zip([path.a.angular, path.b.angular])
        .zip(path.radii)
    {
        match shape {
            Shape::Circle(circle) => {
                for gap in &mut gaps {
                    *gap -= circle.radius();
                }
            }
            Shape::Box(rect) => {
                let x = rect.axis(0).dot(axis);
                let y = rect.axis(1).dot(axis);
                let half = rect.half();
                for (gap, end) in gaps.iter_mut().zip(ends) {
                    let turn = spin * end;
                    let support = (x + y * turn).abs() * half.x + (y - x * turn).abs() * half.y;
                    *gap -= support + 0.5 * radius * turn.powi(2);
                }
            }
        }
    }
    // The linearized support is a maximum of linear vertex projections.
    // Subtracting the two supports gives a concave gap. Its minimum is at
    // an endpoint. The quadratic remainder bounds the rotation error.
    gaps[0].min(gaps[1])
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
fn release_face_upper(shapes: [Shape; 2], offset: Vec2, path: PairPath, half: f64) -> f64 {
    let (_, upper) = signed_face_bounds::<false, true>(shapes, offset, path, half);
    // Rectangle separation is a polygon support gap. Adjacent face
    // normals are at most 90 degrees apart, so Euclidean distance outside
    // the Minkowski sum is no more than sqrt(2) times its maximum gap.
    if matches!(shapes, [Shape::Box(_), Shape::Box(_)]) {
        upper.max(0.0) * std::f64::consts::SQRT_2
    } else {
        upper
    }
}

fn signed_face_bounds<const LOWER: bool, const UPPER: bool>(
    [a, b]: [Shape; 2],
    offset: Vec2,
    path: PairPath,
    half: f64,
) -> (f64, f64) {
    let velocity = path.relative;
    let [omega_a, omega_b] = [path.a.angular, path.b.angular];
    let travel = path.relative_speed * half;
    let center_length = offset.length();
    let remainder = |turn: f64| (center_length + travel) * 0.5 * turn.powi(2) + travel * turn.abs();
    let moving_projection = |axis: Vec2, center: Vec2, velocity: Vec2, turn: f64| {
        let initial = center.dot(axis);
        let change = half * velocity.dot(axis) + turn * center.dot(axis.perp());
        (initial, change)
    };
    let disk_gap = |rect: Box2, offset: Vec2, velocity: Vec2, spin: f64, radius: f64| {
        let turn = spin * half;
        let error = remainder(turn);
        let bounds = |i| {
            let (center, change) = moving_projection(rect.axis(i), offset, velocity, turn);
            let base = center.abs() - rect.half().component(i);
            let deviation = change.abs() + error;
            (base - deviation, (base + deviation).max(0.0))
        };
        let x = bounds(0);
        let y = bounds(1);
        (
            if LOWER { x.0.max(y.0) - radius } else { 0.0 },
            if UPPER { x.1.hypot(y.1) - radius } else { 0.0 },
        )
    };
    match (a, b) {
        (Shape::Box(a), Shape::Circle(b)) => disk_gap(a, offset, velocity, omega_a, b.radius()),
        (Shape::Circle(a), Shape::Box(b)) => disk_gap(b, -offset, -velocity, omega_b, a.radius()),
        (Shape::Box(a), Shape::Box(b)) => {
            let mut upper = f64::NEG_INFINITY;
            let mut lower = f64::NEG_INFINITY;
            for (rect, other, center, speed, spin, other_spin, other_radius) in [
                (a, b, offset, velocity, omega_a, omega_b, path.radii[1]),
                (b, a, -offset, -velocity, omega_b, omega_a, path.radii[0]),
            ] {
                let turn = (other_spin - spin) * half;
                let support_error = 0.5 * other_radius * turn.powi(2);
                let own_turn = spin * half;
                let error = remainder(own_turn);
                for i in 0..2 {
                    for sign in [-1.0, 1.0] {
                        let axis = rect.axis(i) * sign;
                        let (center, change) = moving_projection(axis, center, speed, own_turn);
                        let local = other.local_direction(axis);
                        if UPPER {
                            let vertex = other.world_direction(Vec2::new(
                                other.half().x * local.x.signum(),
                                other.half().y * local.y.signum(),
                            ));
                            let face_gap = center - rect.half().component(i) - vertex.dot(axis);
                            let gap_change = change - turn * vertex.perp().dot(axis);
                            upper = upper.max(face_gap + gap_change.abs() + error + support_error);
                        }
                        if LOWER {
                            let endpoint = |dt: f64| {
                                let support = (local.x + dt * turn * local.y).abs()
                                    * other.half().x
                                    + (local.y - dt * turn * local.x).abs() * other.half().y;
                                center + dt * change - rect.half().component(i) - support
                            };
                            lower = lower
                                .max(endpoint(-1.0).min(endpoint(1.0)) - error - support_error);
                        }
                    }
                }
            }
            (lower, upper)
        }
        (Shape::Circle(_), Shape::Circle(_)) => unreachable!("circle spin uses linear casts"),
    }
}

/// A fully classified sensor segment, with bounded crossing brackets.
pub(in crate::physics) struct AngularIntervals {
    intervals: [[f64; 2]; MAX_SENSOR_INTERVALS],
    len: usize,
    pub start_inside: bool,
    pub end_inside: bool,
}

impl AngularIntervals {
    pub fn intervals(&self) -> &[[f64; 2]] {
        &self.intervals[..self.len]
    }
}

/// Enumerate every resolved positive-duration episode on the accepted path.
/// None means unresolved coverage and carries no provisional transitions.
pub(in crate::physics) fn sensor_intervals(
    a: Trajectory,
    b: Trajectory,
    end: f64,
    samples: &mut usize,
    limit: usize,
) -> Option<AngularIntervals> {
    let path = PairPath::new(a, b, end);
    let pair_start = *samples;
    let mut search = SensorSearch {
        path,
        end,
        samples,
        pair_start,
        limit,
        pending: None,
        current: None,
        opened: None,
        result: AngularIntervals {
            intervals: [[0.0; 2]; MAX_SENSOR_INTERVALS],
            len: 0,
            start_inside: false,
            end_inside: false,
        },
    };
    let initial = search.point(0.0)?;
    let final_state = search.point(end)?;
    search.result.start_inside = initial == Some(true);
    search.result.end_inside = final_state == Some(true);
    if let Some(initial) = initial {
        search.set(initial, 0.0)?;
    }
    search.refine(0.0, end, 0)?;
    if let Some(final_state) = final_state {
        search.proven(final_state, end)?;
    }
    search.current?;
    if search.current == Some(true) {
        search.set(false, end)?;
    }
    Some(search.result)
}

struct SensorSearch<'a> {
    path: PairPath,
    end: f64,
    samples: &'a mut usize,
    pair_start: usize,
    limit: usize,
    pending: Option<f64>,
    current: Option<bool>,
    opened: Option<f64>,
    result: AngularIntervals,
}

impl SensorSearch<'_> {
    fn sample(&mut self, time: f64) -> Option<([Shape; 2], Vec2, f64, Option<Vec2>)> {
        if *self.samples >= self.limit || *self.samples - self.pair_start == PAIR_SAMPLES {
            return None;
        }
        *self.samples += 1;
        let (shapes, offset) = self.path.sample(time);
        let (gap, axis) = separation(shapes[0], shapes[1], offset, Crossing::Entry);
        Some((shapes, offset, gap, axis))
    }

    fn point(&mut self, time: f64) -> Option<Option<bool>> {
        let (_, _, gap, _) = self.sample(time)?;
        Some((gap.abs() > self.path.roundoff).then_some(gap < 0.0))
    }

    fn refine(&mut self, start: f64, end: f64, depth: u8) -> Option<()> {
        if let Some(first) = self.pending
            && (start - first > MAX_TIME_ERROR || self.path.speed * (start - first) > MAX_DRIFT)
        {
            return None;
        }
        let mid = start.midpoint(end);
        let half = (mid - start).max(end - mid);
        let (shapes, offset, gap, axis) = self.sample(mid)?;
        let PairPath {
            speed, roundoff, ..
        } = self.path;
        let change = (speed * half + roundoff).next_up();
        if gap.abs() > change {
            return self.proven(gap < 0.0, start);
        }
        if axis.is_some_and(|n| projected_lower(shapes, offset, self.path, n, half) > roundoff) {
            return self.proven(false, start);
        }
        let (lower, upper) = signed_face_bounds::<true, true>(shapes, offset, self.path, half);
        if lower > roundoff {
            return self.proven(false, start);
        }
        if upper < -roundoff {
            return self.proven(true, start);
        }
        if (end - start <= REFINE_TIME && speed * (end - start) <= REFINE_DISTANCE.max(roundoff))
            || depth == MAX_DEPTH
            || mid == start
            || mid == end
        {
            let first = *self.pending.get_or_insert(start);
            return (end - first <= MAX_TIME_ERROR && speed * (end - first) <= MAX_DRIFT)
                .then_some(());
        }
        self.refine(start, mid, depth + 1)?;
        self.refine(mid, end, depth + 1)
    }

    fn proven(&mut self, inside: bool, start: f64) -> Option<()> {
        let time = if let Some(first) = self.pending.take() {
            match self.current {
                // A short uncertain bracket between opposite certified
                // states contains a crossing. Equal states might hide an
                // entire visit or an isolated tangent.
                Some(prior) if prior == inside => return None,
                Some(_) => first.midpoint(start),
                None => 0.0,
            }
        } else {
            start
        };
        self.set(inside, time)
    }

    fn set(&mut self, inside: bool, time: f64) -> Option<()> {
        if self.current == Some(inside) {
            return Some(());
        }
        self.current = Some(inside);
        if inside {
            self.opened = Some(time);
        } else if let Some(entry) = self.opened.take()
            && entry < time
        {
            *self.result.intervals.get_mut(self.result.len)? = [entry / self.end, time / self.end];
            self.result.len += 1;
        }
        Some(())
    }
}
