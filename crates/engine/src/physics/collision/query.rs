//! Current-pose queries over the production collision index.

use std::cmp::Ordering;
use std::mem::size_of;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use super::super::geometry::{self, Shape, Vec2};
use super::super::{BodyId, BodyKind, ColliderId, PhysicsError, PhysicsWorld2d, Pose2d, Shape2d};
use super::{CollisionStats, CollisionTimings, Detection, MAX_COLLIDERS, Policy, proxy};

mod angular_sweep;
mod casts;
pub use angular_sweep::{
    AngularSweepHit2d, AngularSweepIssue2d, AngularSweepOutcome2d, AngularSweepResult2d,
    RotationalSweep2d,
};
use casts::Cast;
pub(in crate::physics) use casts::translation_entry;
pub(in crate::physics) use casts::translation_overlap;
pub(in crate::physics) use casts::{shapes_overlap, shapes_penetrate};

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

/// Select all matches or the first result in deterministic query order.
pub use RayMode as QueryMode2d;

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

/// Body-kind switches for a geometry query. All are included by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryBodyKinds2d {
    pub static_bodies: bool,
    pub kinematic: bool,
    pub dynamic: bool,
}

impl Default for QueryBodyKinds2d {
    fn default() -> Self {
        Self {
            static_bodies: true,
            kinematic: true,
            dynamic: true,
        }
    }
}

impl QueryBodyKinds2d {
    fn includes(self, kind: BodyKind) -> bool {
        match kind {
            BodyKind::Static => self.static_bodies,
            BodyKind::Kinematic => self.kinematic,
            BodyKind::Dynamic => self.dynamic,
        }
    }
}

/// Shared geometry query filter. Membership selects a collider's category.
/// Supply accepted-category bits to also test its mask, as for a virtual collider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeometryFilter2d {
    pub include_sensors: bool,
    pub categories: u16,
    pub accepted_categories: Option<u16>,
    pub kinds: QueryBodyKinds2d,
    pub exclude_body: Option<BodyId>,
    pub exclude_collider: Option<ColliderId>,
}

impl Default for GeometryFilter2d {
    fn default() -> Self {
        QueryFilter::default().into()
    }
}

impl From<QueryFilter> for GeometryFilter2d {
    fn from(filter: QueryFilter) -> Self {
        let includes = |kind| filter.body_kind.is_none_or(|only| only == kind);
        Self {
            include_sensors: filter.include_sensors,
            categories: filter.categories,
            accepted_categories: None,
            kinds: QueryBodyKinds2d {
                static_bodies: includes(BodyKind::Static),
                kinematic: includes(BodyKind::Kinematic),
                dynamic: includes(BodyKind::Dynamic),
            },
            exclude_body: filter.exclude_body,
            exclude_collider: filter.exclude_collider,
        }
    }
}

impl GeometryFilter2d {
    fn accepts(self, collider: ColliderId, body: BodyId, policy: Policy) -> bool {
        (self.include_sensors || !policy.sensor)
            && self.categories & policy.filter.category != 0
            && self.exclude_body != Some(body)
            && self.exclude_collider != Some(collider)
            && self.kinds.includes(policy.kind)
            && self
                .accepted_categories
                .is_none_or(|bits| bits & policy.filter.mask != 0)
    }
}

/// Closed shape and sweep queries against the current world in meters, Y up.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum GeometryQuery2d {
    Point {
        position: [f64; 2],
        mode: QueryMode2d,
    },
    Overlap {
        pose: Pose2d,
        shape: Shape2d,
    },
    Segment {
        from: [f64; 2],
        to: [f64; 2],
        mode: QueryMode2d,
    },
    /// Translate a centered shape without changing its orientation.
    Cast {
        pose: Pose2d,
        shape: Shape2d,
        translation: [f64; 2],
        mode: QueryMode2d,
    },
}

impl GeometryQuery2d {
    /// Create a finite segment using a direction of any nonzero magnitude.
    pub fn ray(
        origin: [f64; 2],
        direction: [f64; 2],
        max_distance: f64,
        mode: QueryMode2d,
    ) -> Result<Self, PhysicsError> {
        if !max_distance.is_finite() || max_distance <= 0.0 {
            return Err(PhysicsError::InvalidNumber("ray distance"));
        }
        let from = query_point(origin)?;
        let direction = Vec2::from(direction)
            .unit()
            .ok_or(PhysicsError::InvalidNumber("ray direction"))?;
        let to = (from + direction * max_distance).into();
        Ray::between(from, query_point(to)?)?;
        Ok(Self::Segment {
            from: origin,
            to,
            mode,
        })
    }
}

/// First intersection along one query path.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct QueryImpact2d {
    /// Ray intersection or cast shape center at impact, in world meters.
    pub position: [f64; 2],
    pub distance: f64,
    pub fraction: f64,
    /// World unit normal from the target toward the query. Ambiguous normals are absent.
    pub normal: Option<[f64; 2]>,
    /// Surface point on a ray or circle-based cast at an outside impact.
    pub witness: Option<[f64; 2]>,
    /// Initial containment, overlap or touching, reported as distance zero.
    pub initial_overlap: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct GeometryHit2d {
    pub collider: ColliderId,
    pub body: BodyId,
    pub sensor: bool,
    pub impact: Option<QueryImpact2d>,
    /// Application-owned `u64` tag copied from the hit body (defaults to `0`).
    pub body_user_data: u64,
    /// Application-owned `u64` tag copied from the hit collider (defaults to `0`).
    pub collider_user_data: u64,
}

/// Results sorted by collider ID for point and overlap queries, or by
/// distance and then collider ID for rays and casts.
#[derive(Debug)]
pub struct GeometryQueryResult2d<'world> {
    pub hits: &'world [GeometryHit2d],
    pub stats: QueryStats,
}

impl GeometryQueryResult2d<'_> {
    /// Returns the `u64` user-data tag of `body` if present in `self.hits`,
    /// avoiding a separate borrow of the physics world while inspecting results.
    pub fn body_user_data(&self, body: BodyId) -> Option<u64> {
        self.hits
            .iter()
            .find(|hit| hit.body == body)
            .map(|hit| hit.body_user_data)
    }

    /// Returns the `u64` user-data tag of `collider` if present in `self.hits`,
    /// avoiding a separate borrow of the physics world while inspecting results.
    pub fn collider_user_data(&self, collider: ColliderId) -> Option<u64> {
        self.hits
            .iter()
            .find(|hit| hit.collider == collider)
            .map(|hit| hit.collider_user_data)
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

/// Zero-allocation unified query facade over a [`PhysicsWorld2d`].
///
/// Groups point containment, AABB region overlap, ray/segment casts, shape
/// overlap, linear shape casts, and rotational sweeps in one discoverable
/// interface. Every method delegates directly to the validated AABB-tree
/// query paths and accepts either [`GeometryFilter2d`] or [`QueryFilter`].
///
/// ```
/// use gamorama5000_engine::physics::{
///     BodyDesc2d, BodyMode2d, ColliderDesc2d, PhysicsWorld2d, Pose2d, Shape2d,
/// };
/// use gamorama5000_engine::physics::query::{GeometryFilter2d, QueryMode2d};
///
/// let mut world = PhysicsWorld2d::new()?;
/// let wall = world.create_body(
///     BodyDesc2d::new(Pose2d::default(), BodyMode2d::Static).with_user_data(7),
/// )?;
/// world.attach_collider(
///     wall,
///     ColliderDesc2d::new(Shape2d::Box { half_extents: [0.5, 2.0] }).with_user_data(99),
/// )?;
/// let hit = world.queries().ray(
///     [-2.0, 0.0],
///     [1.0, 0.0],
///     5.0,
///     QueryMode2d::Closest,
///     GeometryFilter2d::default(),
/// )?.hits[0];
/// assert_eq!(world.body_user_data(hit.body)?, 7);
/// assert_eq!(world.collider_user_data(hit.collider)?, 99);
/// # Ok::<(), gamorama5000_engine::physics::PhysicsError>(())
/// ```
pub struct PhysicsQueries<'world> {
    world: &'world mut PhysicsWorld2d,
}

impl<'world> PhysicsQueries<'world> {
    /// Test whether any collider contains `position` (inclusive).
    pub fn point(
        self,
        position: [f64; 2],
        mode: QueryMode2d,
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<GeometryQueryResult2d<'world>, PhysicsError> {
        self.world
            .query_geometry(GeometryQuery2d::Point { position, mode }, filter.into())
    }

    /// Test all colliders overlapping the inclusive axis-aligned region `[min, max]`.
    pub fn region(
        self,
        min: [f64; 2],
        max: [f64; 2],
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<QueryResult<'world>, PhysicsError> {
        self.world
            .query_inner(
                SpatialQuery::Region { min, max },
                filter.into(),
                QueryLimits::default(),
                false,
            )
            .map(|(result, _)| result)
    }

    /// Cast a finite segment from `from` to `to`.
    pub fn segment(
        self,
        from: [f64; 2],
        to: [f64; 2],
        mode: QueryMode2d,
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<GeometryQueryResult2d<'world>, PhysicsError> {
        self.world
            .query_geometry(GeometryQuery2d::Segment { from, to, mode }, filter.into())
    }

    /// Cast a finite ray from `origin` along `direction` up to `max_distance`.
    pub fn ray(
        self,
        origin: [f64; 2],
        direction: [f64; 2],
        max_distance: f64,
        mode: QueryMode2d,
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<GeometryQueryResult2d<'world>, PhysicsError> {
        let query = GeometryQuery2d::ray(origin, direction, max_distance, mode)?;
        self.world.query_geometry(query, filter.into())
    }

    /// Test all colliders overlapping a centered shape at `pose`.
    pub fn shape_overlap(
        self,
        pose: Pose2d,
        shape: Shape2d,
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<GeometryQueryResult2d<'world>, PhysicsError> {
        self.world
            .query_geometry(GeometryQuery2d::Overlap { pose, shape }, filter.into())
    }

    /// Sweep a centered shape linearly from `pose` by `translation` without rotation.
    pub fn shape_cast(
        self,
        pose: Pose2d,
        shape: Shape2d,
        translation: [f64; 2],
        mode: QueryMode2d,
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<GeometryQueryResult2d<'world>, PhysicsError> {
        self.world.query_geometry(
            GeometryQuery2d::Cast {
                pose,
                shape,
                translation,
                mode,
            },
            filter.into(),
        )
    }

    /// Sweep a centered shape with simultaneous translation and rotation.
    pub fn rotational_sweep(
        self,
        sweep: RotationalSweep2d,
        filter: impl Into<GeometryFilter2d>,
    ) -> Result<AngularSweepResult2d, PhysicsError> {
        self.world.query_rotational_sweep(sweep, filter.into())
    }
}

impl PhysicsWorld2d {
    /// Access the unified, zero-allocation query facade over this world.
    pub fn queries(&mut self) -> PhysicsQueries<'_> {
        PhysicsQueries { world: self }
    }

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
        self.query_inner(kind, filter.into(), QueryLimits::default(), false)
            .map(|(result, _)| result)
    }

    #[cfg(feature = "profiling")]
    pub fn query_profiled(
        &mut self,
        kind: SpatialQuery,
        filter: QueryFilter,
    ) -> Result<(QueryResult<'_>, QueryTimings), PhysicsError> {
        self.query_inner(kind, filter.into(), QueryLimits::default(), true)
    }

    fn query_inner(
        &mut self,
        kind: SpatialQuery,
        filter: GeometryFilter2d,
        limits: QueryLimits,
        profile: bool,
    ) -> Result<(QueryResult<'_>, QueryTimings), PhysicsError> {
        self.spatial_results.clear();
        let start = profile.then(Instant::now);
        let test = Test::new(kind)?;
        self.validate_query_filter(filter)?;
        let (mut stats, mut times) = self.sync_query(profile)?;
        Search {
            test,
            filter,
            limits,
            profile,
        }
        .collect(
            &self.detection,
            self.state.token,
            &mut self.spatial_results,
            (&mut stats, &mut times),
            order,
            |id, body, sensor, impact| QueryHit {
                collider: id,
                body,
                sensor,
                ray: impact.map(|ray| RayIntersection {
                    position: ray.position,
                    distance: ray.distance,
                    normal: ray.normal,
                }),
            },
        )?;
        times.total = super::elapsed(start);
        Ok((
            QueryResult {
                hits: &self.spatial_results,
                stats,
            },
            times,
        ))
    }

    /// Test authoritative current geometry, refreshing derived bounds if needed.
    pub fn query_geometry(
        &mut self,
        query: GeometryQuery2d,
        filter: GeometryFilter2d,
    ) -> Result<GeometryQueryResult2d<'_>, PhysicsError> {
        self.query_geometry_inner(query, filter, false)
            .map(|(result, _)| result)
    }

    #[cfg(feature = "profiling")]
    pub fn query_geometry_profiled(
        &mut self,
        query: GeometryQuery2d,
        filter: GeometryFilter2d,
    ) -> Result<(GeometryQueryResult2d<'_>, QueryTimings), PhysicsError> {
        self.query_geometry_inner(query, filter, true)
    }

    fn query_geometry_inner(
        &mut self,
        query: GeometryQuery2d,
        filter: GeometryFilter2d,
        profile: bool,
    ) -> Result<(GeometryQueryResult2d<'_>, QueryTimings), PhysicsError> {
        self.geometry_results.clear();
        let start = profile.then(Instant::now);
        let test = Test::geometry(query)?;
        self.validate_query_filter(filter)?;
        let (mut stats, mut times) = self.sync_query(profile)?;
        Search {
            test,
            filter,
            limits: QueryLimits::default(),
            profile,
        }
        .collect(
            &self.detection,
            self.state.token,
            &mut self.geometry_results,
            (&mut stats, &mut times),
            |a, b| {
                match (a.impact, b.impact) {
                    (Some(a), Some(b)) => a.distance.total_cmp(&b.distance),
                    _ => Ordering::Equal,
                }
                .then_with(|| a.collider.cmp(&b.collider))
            },
            |collider, body, sensor, impact| {
                let body_user_data = self
                    .state
                    .bodies
                    .index(body.local)
                    .map(|row| self.state.bodies.get(row).user_data)
                    .unwrap_or(0);
                let collider_user_data = self
                    .state
                    .colliders
                    .index(collider.local)
                    .map(|row| self.state.colliders.get(row).desc.user_data)
                    .unwrap_or(0);
                GeometryHit2d {
                    collider,
                    body,
                    sensor,
                    impact,
                    body_user_data,
                    collider_user_data,
                }
            },
        )?;
        times.total = super::elapsed(start);
        Ok((
            GeometryQueryResult2d {
                hits: &self.geometry_results,
                stats,
            },
            times,
        ))
    }

    fn validate_query_filter(&self, filter: GeometryFilter2d) -> Result<(), PhysicsError> {
        if let Some(id) = filter.exclude_body {
            self.body_index(id)?;
        }
        if let Some(id) = filter.exclude_collider {
            self.collider_index(id)?;
        }
        Ok(())
    }

    fn sync_query(&mut self, profile: bool) -> Result<(QueryStats, QueryTimings), PhysicsError> {
        let mut stats = QueryStats::default();
        let mut times = QueryTimings::default();
        if !self.detection.spatial_current {
            let t = profile.then(Instant::now);
            let mut sync = CollisionStats::default();
            self.detection.synchronize(
                &self.state,
                &mut sync,
                &mut CollisionTimings::default(),
                false,
                false,
            )?;
            stats.synchronized = true;
            stats.geometry_updates = sync.geometry_updates;
            times.synchronization = super::elapsed(t);
        }
        Ok((stats, times))
    }
}

struct Search {
    test: Test,
    filter: GeometryFilter2d,
    limits: QueryLimits,
    profile: bool,
}

impl Search {
    fn collect<H>(
        &self,
        detection: &Detection,
        token: NonZeroU64,
        results: &mut Vec<H>,
        observations: (&mut QueryStats, &mut QueryTimings),
        order: impl Fn(&H, &H) -> Ordering,
        make: impl Fn(ColliderId, BodyId, bool, Option<QueryImpact2d>) -> H,
    ) -> Result<(), PhysicsError> {
        let Self {
            test,
            filter,
            limits,
            profile,
        } = self;
        let (stats, times) = observations;
        let t = profile.then(Instant::now);
        let result = detection.tree.search(
            limits.visits,
            |min, max| test.intersects_bounds(min, max),
            |id| {
                stats.leaf_examinations += 1;
                if stats.leaf_examinations > limits.leaves {
                    return Err(PhysicsError::QueryLimit("leaf examinations"));
                }
                let proxy = proxy(&detection.slots, id)?;
                let collider = ColliderId { token, local: id };
                let body = BodyId {
                    token,
                    local: proxy.body,
                };
                let policy = proxy.policy;
                if !filter.accepts(collider, body, policy)
                    || !test.intersects_bounds(proxy.bounds.min(), proxy.bounds.max())
                {
                    return Ok(());
                }
                stats.narrow_tests += 1;
                let Some(impact) = test.hit(proxy.shape) else {
                    return Ok(());
                };
                let hit = make(collider, body, policy.sensor, impact);
                if test.closest()
                    && let Some(best) = results.first_mut()
                {
                    if order(&hit, best).is_lt() {
                        *best = hit;
                    }
                    return Ok(());
                }
                let needed = results.len() + 1;
                if needed > limits.results {
                    return Err(PhysicsError::QueryLimit("returned results"));
                }
                if needed > results.capacity() {
                    let capacity = needed.max(results.capacity() * 2).min(limits.results);
                    results.try_reserve_exact(capacity - results.len())?;
                }
                results.push(hit);
                Ok(())
            },
        );
        stats.node_visits = match result {
            Ok(visits) => visits,
            Err(error) => {
                results.clear();
                return Err(error);
            }
        };
        times.traversal_and_geometry = super::elapsed(t);
        let t = profile.then(Instant::now);
        results.sort_unstable_by(order);
        times.ordering = super::elapsed(t);
        stats.result_capacity = results.capacity();
        stats.reserved_result_bytes = stats.result_capacity * size_of::<H>();
        Ok(())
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
    Point {
        position: Vec2,
        mode: QueryMode2d,
    },
    Region {
        min: Vec2,
        max: Vec2,
    },
    Ray {
        ray: Ray,
        mode: RayMode,
    },
    Overlap {
        shape: Shape,
        bounds: geometry::Aabb,
    },
    Cast {
        cast: Cast,
        mode: QueryMode2d,
    },
}

fn query_point(p: [f64; 2]) -> Result<Vec2, PhysicsError> {
    if p.into_iter()
        .all(|x| (-MAX_QUERY_COORDINATE..=MAX_QUERY_COORDINATE).contains(&x))
    {
        Ok(p.into())
    } else {
        Err(PhysicsError::InvalidNumber("spatial query coordinate"))
    }
}

impl Test {
    fn new(query: SpatialQuery) -> Result<Self, PhysicsError> {
        Ok(match query {
            SpatialQuery::Point(p) => Self::Point {
                position: query_point(p)?,
                mode: QueryMode2d::All,
            },
            SpatialQuery::Region { min, max } => {
                let (min, max) = (query_point(min)?, query_point(max)?);
                if min.x >= max.x || min.y >= max.y {
                    return Err(PhysicsError::InvalidNumber("spatial query region extents"));
                }
                Self::Region { min, max }
            }
            SpatialQuery::Segment { from, to, mode } => Self::Ray {
                ray: Ray::between(query_point(from)?, query_point(to)?)?,
                mode,
            },
        })
    }

    fn geometry(query: GeometryQuery2d) -> Result<Self, PhysicsError> {
        Ok(match query {
            GeometryQuery2d::Point { position, mode } => Self::Point {
                position: query_point(position)?,
                mode,
            },
            GeometryQuery2d::Overlap { pose, shape } => {
                pose.validate()?;
                shape.validate()?;
                let shape = geometry::shape(pose, shape)?;
                Self::Overlap {
                    shape,
                    bounds: shape.aabb(),
                }
            }
            GeometryQuery2d::Segment { from, to, mode } => {
                Self::new(SpatialQuery::Segment { from, to, mode })?
            }
            GeometryQuery2d::Cast {
                pose,
                shape,
                translation,
                mode,
            } => Self::Cast {
                cast: Cast::new(pose, shape, translation)?,
                mode,
            },
        })
    }

    fn closest(&self) -> bool {
        matches!(
            self,
            Self::Ray {
                mode: QueryMode2d::Closest,
                ..
            } | Self::Point {
                mode: QueryMode2d::Closest,
                ..
            } | Self::Cast {
                mode: QueryMode2d::Closest,
                ..
            }
        )
    }

    fn intersects_bounds(&self, min: Vec2, max: Vec2) -> bool {
        match *self {
            Self::Point { position, .. } => in_bounds(position, min, max),
            Self::Region { min: a, max: b } => {
                a.x <= max.x && min.x <= b.x && a.y <= max.y && min.y <= b.y
            }
            Self::Ray { ray, .. } => slab(ray, min, max).is_some(),
            Self::Overlap { bounds, .. } => bounds_overlap(bounds.min(), bounds.max(), min, max),
            Self::Cast { cast, .. } => cast.intersects_bounds(min, max),
        }
    }

    fn hit(&self, shape: Shape) -> Option<Option<QueryImpact2d>> {
        match *self {
            Self::Point { position, .. } => contains(shape, position).then_some(None),
            Self::Region { min, max } => overlaps(shape, min, max).then_some(None),
            Self::Ray { ray, .. } => ray.hit(shape).map(Some),
            Self::Overlap { shape: query, .. } => shapes_overlap(query, shape).then_some(None),
            Self::Cast { cast, .. } => cast.hit(shape).map(Some),
        }
    }
}

fn bounds_overlap(a_min: Vec2, a_max: Vec2, b_min: Vec2, b_max: Vec2) -> bool {
    a_min.x <= b_max.x && b_min.x <= a_max.x && a_min.y <= b_max.y && b_min.y <= a_max.y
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
    fn between(from: Vec2, to: Vec2) -> Result<Self, PhysicsError> {
        let delta = to - from;
        let direction = delta
            .unit()
            .ok_or(PhysicsError::InvalidNumber("spatial query segment length"))?;
        Ok(Self {
            from,
            direction,
            length: delta.length(),
        })
    }

    fn hit(self, shape: Shape) -> Option<QueryImpact2d> {
        let initial_overlap = contains(shape, self.from);
        let (distance, normal) = if initial_overlap {
            (0.0, None)
        } else {
            match shape {
                Shape::Circle(circle) => self.circle_entry(circle.center(), circle.radius())?,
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
        let position = (self.from + self.direction * distance).into();
        Some(QueryImpact2d {
            position,
            distance,
            fraction: distance / self.length,
            normal: normal.map(Into::into),
            witness: (!initial_overlap).then_some(position),
            initial_overlap,
        })
    }

    // Requires an origin outside this circle.
    fn circle_entry(self, center: Vec2, radius: f64) -> Option<(f64, Option<Vec2>)> {
        let to_center = center - self.from;
        let projected = to_center.dot(self.direction);
        let side = to_center.cross(self.direction).abs();
        if side > radius {
            return None;
        }
        let half_chord = ((radius - side) * (radius + side)).sqrt();
        // Use the product of the roots near the front surface to avoid cancellation.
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
        let normal = (self.direction * distance - to_center).unit();
        Some((distance, normal))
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
