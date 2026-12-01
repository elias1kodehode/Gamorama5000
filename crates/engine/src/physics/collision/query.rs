//! Current-pose queries over the production collision index.

use std::cmp::Ordering;
use std::mem::size_of;
use std::time::{Duration, Instant};

use super::super::geometry::{Shape, Vec2};
use super::super::{BodyId, BodyKind, ColliderId, PhysicsError, PhysicsWorld2d};
use super::{CollisionStats, CollisionTimings, MAX_COLLIDERS, proxy};

pub const MAX_QUERY_COORDINATE: f64 = 1_000_000.0;
pub const MAX_QUERY_RESULTS: usize = 65_536;
const MAX_VISITS: usize = 2 * MAX_COLLIDERS - 1;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RayMode {
    Closest,
    All,
}

/// Inclusive queries in meters, with Y up. Region extents and segment length
/// must be positive. Segment direction is normalized internally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpatialQuery {
    Point([f64; 2]),
    Region {
        min: [f64; 2],
        max: [f64; 2],
    },
    Segment {
        from: [f64; 2],
        to: [f64; 2],
        mode: RayMode,
    },
}

/// `categories` selects colliders whose own category intersects these bits.
/// Their accepted mask plays no role in a query. An exclusion must be live
/// in this world. Static colliders can be selected just like other kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFilter {
    pub include_sensors: bool,
    pub categories: u16,
    pub exclude_body: Option<BodyId>,
    pub exclude_collider: Option<ColliderId>,
    pub body_kind: Option<BodyKind>,
}

impl Default for QueryFilter {
    fn default() -> Self {
        Self {
            include_sensors: true,
            categories: u16::MAX,
            exclude_body: None,
            exclude_collider: None,
            body_kind: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayIntersection {
    pub position: [f64; 2],
    pub distance: f64,
    /// Outward unit normal, absent on initial containment or ambiguous box corners.
    pub normal: Option<[f64; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueryHit {
    pub collider: ColliderId,
    pub body: BodyId,
    pub sensor: bool,
    pub ray: Option<RayIntersection>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct QueryStats {
    pub synchronized: bool,
    pub geometry_updates: usize,
    pub node_visits: usize,
    pub leaf_examinations: usize,
    pub narrow_tests: usize,
    pub result_capacity: usize,
    pub reserved_result_bytes: usize,
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct QueryTimings {
    pub synchronization: Duration,
    pub traversal_and_geometry: Duration,
    pub ordering: Duration,
    pub total: Duration,
}

/// A successful query. Overlaps sort by collider identity. Segment hits sort
/// by distance then collider identity. Closest mode returns at most one hit.
#[derive(Debug)]
pub struct QueryResult<'world> {
    pub hits: &'world [QueryHit],
    pub stats: QueryStats,
}

#[derive(Clone, Copy)]
struct QueryLimits {
    visits: usize,
    leaves: usize,
    results: usize,
}

impl Default for QueryLimits {
    fn default() -> Self {
        Self {
            visits: MAX_VISITS,
            leaves: MAX_COLLIDERS,
            results: MAX_QUERY_RESULTS,
        }
    }
}

impl PhysicsWorld2d {
    /// Inspect current colliders without stepping the world.
    ///
    /// ```
    /// use gamorama5000_engine::physics::{BodyDesc2d, BodyMode2d, ColliderDesc2d,
    ///     PhysicsWorld2d, Pose2d, Shape2d};
    /// use gamorama5000_engine::physics::query::{QueryFilter, RayMode, SpatialQuery};
    /// let mut world = PhysicsWorld2d::new()?;
    /// let wall = world.create_body(BodyDesc2d {pose: Pose2d::default(), mode: BodyMode2d::Static})?;
    /// world.attach_collider(wall, ColliderDesc2d::new(Shape2d::Box {half_extents:[0.5, 2.0]}))?;
    /// let result = world.query(SpatialQuery::Segment {from:[-2.0,0.0], to:[2.0,0.0],
    ///     mode: RayMode::Closest}, QueryFilter::default())?;
    /// assert_eq!(result.hits[0].body, wall);
    /// assert_eq!(result.hits[0].ray.unwrap().distance, 1.5);
    /// # Ok::<(), gamorama5000_engine::physics::PhysicsError>(())
    /// ```
    pub fn query(
        &mut self,
        kind: SpatialQuery,
        filter: QueryFilter,
    ) -> Result<QueryResult<'_>, PhysicsError> {
        self.query_inner(kind, filter, QueryLimits::default(), false)
            .map(|(result, _)| result)
    }

    #[cfg(feature = "profiling")]
    pub fn query_profiled(
        &mut self,
        kind: SpatialQuery,
        filter: QueryFilter,
    ) -> Result<(QueryResult<'_>, QueryTimings), PhysicsError> {
        self.query_inner(kind, filter, QueryLimits::default(), true)
    }

    fn query_inner(
        &mut self,
        kind: SpatialQuery,
        filter: QueryFilter,
        limits: QueryLimits,
        profile: bool,
    ) -> Result<(QueryResult<'_>, QueryTimings), PhysicsError> {
        self.spatial_results.clear();
        let start = profile.then(Instant::now);
        let test = Test::new(kind)?;
        if let Some(id) = filter.exclude_body {
            self.body(id)?;
        }
        if let Some(id) = filter.exclude_collider {
            self.collider(id)?;
        }
        let mut stats = QueryStats::default();
        let mut times = QueryTimings::default();
        if !self.detection.spatial_current {
            let t = profile.then(Instant::now);
            let mut detection = std::mem::take(&mut self.detection);
            let mut sync = CollisionStats::default();
            let result =
                detection.synchronize(self, &mut sync, &mut CollisionTimings::default(), false);
            self.detection = detection;
            result?;
            stats.synchronized = true;
            stats.geometry_updates = sync.geometry_updates;
            times.synchronization = super::elapsed(t);
        }
        let t = profile.then(Instant::now);
        let result = self.detection.tree.search(
            limits.visits,
            |min, max| test.intersects_bounds(min, max),
            |id| {
                stats.leaf_examinations += 1;
                if stats.leaf_examinations > limits.leaves {
                    return Err(PhysicsError::QueryLimit("leaf examinations"));
                }
                let proxy = proxy(&self.detection.slots, id)?;
                let collider = ColliderId {
                    token: self.token,
                    local: id,
                };
                let body = BodyId {
                    token: self.token,
                    local: proxy.body,
                };
                let policy = proxy.policy;
                if (!filter.include_sensors && policy.sensor)
                    || filter.categories & policy.filter.category == 0
                    || filter.exclude_body == Some(body)
                    || filter.exclude_collider == Some(collider)
                    || filter.body_kind.is_some_and(|kind| kind != policy.kind)
                    || !test.intersects_bounds(proxy.bounds.min(), proxy.bounds.max())
                {
                    return Ok(());
                }
                stats.narrow_tests += 1;
                let Some(ray) = test.hit(proxy.shape) else {
                    return Ok(());
                };
                let hit = QueryHit {
                    collider,
                    body,
                    sensor: policy.sensor,
                    ray,
                };
                if test.closest()
                    && let Some(best) = self.spatial_results.first_mut()
                {
                    if order(&hit, best).is_lt() {
                        *best = hit;
                    }
                    return Ok(());
                }
                let needed = self.spatial_results.len() + 1;
                if needed > limits.results {
                    return Err(PhysicsError::QueryLimit("returned results"));
                }
                if needed > self.spatial_results.capacity() {
                    let capacity = needed
                        .max(self.spatial_results.capacity() * 2)
                        .min(limits.results);
                    self.spatial_results
                        .try_reserve_exact(capacity - self.spatial_results.len())?;
                }
                self.spatial_results.push(hit);
                Ok(())
            },
        );
        stats.node_visits = match result {
            Ok(visits) => visits,
            Err(error) => {
                self.spatial_results.clear();
                return Err(error);
            }
        };
        times.traversal_and_geometry = super::elapsed(t);
        let t = profile.then(Instant::now);
        self.spatial_results.sort_unstable_by(order);
        times.ordering = super::elapsed(t);
        stats.result_capacity = self.spatial_results.capacity();
        stats.reserved_result_bytes = stats.result_capacity * size_of::<QueryHit>();
        times.total = super::elapsed(start);
        Ok((
            QueryResult {
                hits: &self.spatial_results,
                stats,
            },
            times,
        ))
    }
}

fn order(a: &QueryHit, b: &QueryHit) -> Ordering {
    match (a.ray, b.ray) {
        (Some(a), Some(b)) => a.distance.total_cmp(&b.distance),
        _ => Ordering::Equal,
    }
    .then_with(|| a.collider.cmp(&b.collider))
}

#[derive(Clone, Copy)]
enum Test {
    Point(Vec2),
    Region { min: Vec2, max: Vec2 },
    Ray { ray: Ray, mode: RayMode },
}

impl Test {
    fn new(query: SpatialQuery) -> Result<Self, PhysicsError> {
        fn point(p: [f64; 2]) -> Result<Vec2, PhysicsError> {
            if p.into_iter()
                .all(|x| (-MAX_QUERY_COORDINATE..=MAX_QUERY_COORDINATE).contains(&x))
            {
                Ok(p.into())
            } else {
                Err(PhysicsError::InvalidNumber("spatial query coordinate"))
            }
        }
        Ok(match query {
            SpatialQuery::Point(p) => Self::Point(point(p)?),
            SpatialQuery::Region { min, max } => {
                let (min, max) = (point(min)?, point(max)?);
                if min.x >= max.x || min.y >= max.y {
                    return Err(PhysicsError::InvalidNumber("spatial query region extents"));
                }
                Self::Region { min, max }
            }
            SpatialQuery::Segment { from, to, mode } => {
                let from = point(from)?;
                let delta = point(to)? - from;
                let direction = delta
                    .unit()
                    .ok_or(PhysicsError::InvalidNumber("spatial query segment length"))?;
                Self::Ray {
                    ray: Ray {
                        from,
                        direction,
                        length: delta.length(),
                    },
                    mode,
                }
            }
        })
    }

    fn closest(self) -> bool {
        matches!(
            self,
            Self::Ray {
                mode: RayMode::Closest,
                ..
            }
        )
    }

    fn intersects_bounds(self, min: Vec2, max: Vec2) -> bool {
        match self {
            Self::Point(p) => in_bounds(p, min, max),
            Self::Region { min: a, max: b } => {
                a.x <= max.x && min.x <= b.x && a.y <= max.y && min.y <= b.y
            }
            Self::Ray { ray, .. } => slab(ray, min, max).is_some(),
        }
    }

    fn hit(self, shape: Shape) -> Option<Option<RayIntersection>> {
        match self {
            Self::Point(p) => contains(shape, p).then_some(None),
            Self::Region { min, max } => overlaps(shape, min, max).then_some(None),
            Self::Ray { ray, .. } => ray.hit(shape).map(Some),
        }
    }
}

fn in_bounds(p: Vec2, min: Vec2, max: Vec2) -> bool {
    min.x <= p.x && p.x <= max.x && min.y <= p.y && p.y <= max.y
}

fn contains(shape: Shape, point: Vec2) -> bool {
    match shape {
        Shape::Circle(circle) => (point - circle.center()).length() <= circle.radius(),
        Shape::Box(rect) => in_bounds(rect.local_point(point), -rect.half(), rect.half()),
    }
}

fn overlaps(shape: Shape, min: Vec2, max: Vec2) -> bool {
    match shape {
        Shape::Circle(circle) => {
            let p = circle.center();
            let closest = Vec2::new(p.x.clamp(min.x, max.x), p.y.clamp(min.y, max.y));
            (closest - p).length() <= circle.radius()
        }
        Shape::Box(rect) => {
            // The two region axes and two box axes form a complete separating set.
            let half = (max - min) * 0.5;
            let offset = min + half - rect.center();
            let axes = [rect.axis(0), rect.axis(1)];
            [Vec2::X, Vec2::X.perp(), axes[0], axes[1]]
                .into_iter()
                .all(|axis| {
                    let a = half.x * axis.x.abs() + half.y * axis.y.abs();
                    let b = rect.half().x * axis.dot(axes[0]).abs()
                        + rect.half().y * axis.dot(axes[1]).abs();
                    offset.dot(axis).abs() <= a + b
                })
        }
    }
}

#[derive(Clone, Copy)]
struct Ray {
    from: Vec2,
    direction: Vec2,
    length: f64,
}

impl Ray {
    fn hit(self, shape: Shape) -> Option<RayIntersection> {
        let (distance, normal) = if contains(shape, self.from) {
            (0.0, None)
        } else {
            match shape {
                Shape::Circle(circle) => {
                    let to_center = circle.center() - self.from;
                    let projected = to_center.dot(self.direction);
                    let side = to_center.cross(self.direction).abs();
                    let radius = circle.radius();
                    if side > radius {
                        return None;
                    }
                    let half_chord = ((radius - side) * (radius + side)).sqrt();
                    // Use the product of the two roots near the front surface to
                    // avoid cancellation in a very short entry distance.
                    let exit = projected + half_chord;
                    if exit <= 0.0 {
                        return None;
                    }
                    let offset = to_center.length();
                    let distance = if projected >= 2.0 * half_chord {
                        projected - half_chord
                    } else {
                        ((offset - radius) * (offset + radius)) / exit
                    };
                    let normal = (self.from + self.direction * distance - circle.center()).unit();
                    (distance, normal)
                }
                Shape::Box(rect) => {
                    let local = Ray {
                        from: rect.local_point(self.from),
                        direction: rect.local_direction(self.direction),
                        length: self.length,
                    };
                    let (distance, normal) = slab(local, -rect.half(), rect.half())?;
                    (distance, normal.map(|n| rect.world_direction(n)))
                }
            }
        };
        if !(0.0..=self.length).contains(&distance) {
            return None;
        }
        Some(RayIntersection {
            position: (self.from + self.direction * distance).into(),
            distance,
            normal: normal.map(Into::into),
        })
    }
}

fn slab(ray: Ray, min: Vec2, max: Vec2) -> Option<(f64, Option<Vec2>)> {
    let mut near: f64 = 0.0;
    let mut far = ray.length;
    let mut entry = None;
    let mut along_boundary = false;
    for axis in 0..2 {
        let p = ray.from.component(axis);
        let direction = ray.direction.component(axis);
        let (low, high) = (min.component(axis), max.component(axis));
        if direction == 0.0 {
            if p < low || high < p {
                return None;
            }
            along_boundary |= p == low || p == high;
            continue;
        }
        let a = (low - p) / direction;
        let b = (high - p) / direction;
        let candidate = a.min(b);
        if candidate > near {
            near = candidate;
            entry = Some(Vec2::ZERO.with_component(axis, -direction.signum()));
        } else if candidate == near {
            entry = None;
        }
        far = far.min(a.max(b));
        if near > far {
            return None;
        }
    }
    if along_boundary {
        entry = None;
    }
    // A corner can be the intersection of one entry and the other slab's
    // exit. Check the actual slab boundaries independently of segment length.
    if near == far && entry.is_some() {
        let p = ray.from + ray.direction * near;
        if (p.x == min.x || p.x == max.x) && (p.y == min.y || p.y == max.y) {
            entry = None;
        }
    }
    Some((near, entry))
}
