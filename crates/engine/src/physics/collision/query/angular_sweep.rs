//! Closest sweep against current target poses.

use std::f64::consts::TAU;

use super::{
    BodyId, Cast, ColliderId, GeometryFilter2d, PhysicsError, PhysicsWorld2d, Pose2d, QueryLimits,
    QueryStats, Shape, Shape2d, Vec2, bounds_overlap, geometry, proxy, shapes_overlap,
};
use crate::physics::ColliderBounds2d;
use crate::physics::simulation::ccd::angular::{
    Prediction, Trajectory, first_witness, separated_prefix, shape_at,
};
use crate::physics::simulation::wrap_angle;

const MAX_TURN: f64 = 64.0 * TAU;
const DEFAULT_SAMPLES: usize = 262_144;

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct RotationalSweep2d {
    pub pose: Pose2d,
    pub shape: Shape2d,
    /// World-space center displacement in meters.
    pub translation: [f64; 2],
    /// Counterclockwise angle change in radians about the moving center.
    pub rotation: f64,
    pub max_angular_samples: usize,
}

impl RotationalSweep2d {
    pub fn new(pose: Pose2d, shape: Shape2d, translation: [f64; 2], rotation: f64) -> Self {
        Self {
            pose,
            shape,
            translation,
            rotation,
            max_angular_samples: DEFAULT_SAMPLES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AngularSweepHit2d {
    pub collider: ColliderId,
    pub body: BodyId,
    pub sensor: bool,
    pub fraction: f64,
    pub pose: Pose2d,
    /// World-space normal pointing out of the target, when unique.
    pub normal: Option<[f64; 2]>,
    /// Witnesses on the moving shape and target respectively.
    pub witnesses: [Option<[f64; 2]>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AngularSweepIssue2d {
    Numerical,
    SampleLimit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum AngularSweepOutcome2d {
    Clear,
    InitialOverlap(AngularSweepHit2d),
    Impact(AngularSweepHit2d),
    Inconclusive {
        collider: ColliderId,
        earliest_possible_fraction: f64,
        issue: AngularSweepIssue2d,
    },
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct AngularSweepResult2d {
    pub outcome: AngularSweepOutcome2d,
    pub bounds: ColliderBounds2d,
    pub stats: QueryStats,
    pub angular_samples: usize,
}

impl PhysicsWorld2d {
    /// Sweep a centered circle or rectangle against targets at their current
    /// poses. Only the closest result is returned. Initial touching counts
    /// as overlap. A query may refresh the derived spatial index.
    pub fn query_rotational_sweep(
        &mut self,
        sweep: RotationalSweep2d,
        filter: GeometryFilter2d,
    ) -> Result<AngularSweepResult2d, PhysicsError> {
        sweep.pose.validate()?;
        sweep.shape.validate()?;
        if !(-MAX_TURN..=MAX_TURN).contains(&sweep.rotation) {
            return Err(PhysicsError::InvalidNumber("sweep angular displacement"));
        }
        if !(1..=DEFAULT_SAMPLES).contains(&sweep.max_angular_samples) {
            return Err(PhysicsError::InvalidNumber("sweep angular samples"));
        }
        let pose_at = |fraction| Pose2d {
            position: (Vec2::from(sweep.pose.position) + Vec2::from(sweep.translation) * fraction)
                .into(),
            angle: wrap_angle(sweep.pose.angle + sweep.rotation * fraction),
        };
        pose_at(1.0).validate()?;
        self.validate_query_filter(filter)?;
        let start = geometry::shape(sweep.pose, sweep.shape)?;
        let linear = Vec2::from(sweep.translation);
        let angular = if matches!(start, Shape::Box(_)) {
            sweep.rotation
        } else {
            0.0
        };
        let motion = Trajectory {
            shape: start,
            linear,
            angle: sweep.pose.angle,
            angular,
        };
        let analytic = if angular == 0.0 && linear != Vec2::ZERO {
            Some(Cast::new(sweep.pose, sweep.shape, sweep.translation)?)
        } else {
            None
        };
        let swept = start.swept_aabb(linear, angular);
        let bounds = ColliderBounds2d {
            min: swept.min().into(),
            max: swept.max().into(),
        };
        let limits = QueryLimits::default();
        let (mut stats, _) = self.sync_query(false)?;
        let mut best = None::<(bool, AngularSweepHit2d)>;
        let mut unknown = None::<(f64, ColliderId, AngularSweepIssue2d)>;
        let mut samples = 0;
        let intersects = |min, max| bounds_overlap(swept.min(), swept.max(), min, max);
        stats.node_visits = self
            .detection
            .tree
            .search(limits.visits, intersects, |id| {
                stats.leaf_examinations += 1;
                if stats.leaf_examinations > limits.leaves {
                    return Err(PhysicsError::QueryLimit("sweep leaf examinations"));
                }
                let proxy = proxy(&self.detection.slots, id)?;
                let collider = ColliderId {
                    token: self.state.token,
                    local: id,
                };
                let body = BodyId {
                    token: self.state.token,
                    local: proxy.body,
                };
                if !filter.accepts(collider, body, proxy.policy)
                    || !intersects(proxy.bounds.min(), proxy.bounds.max())
                {
                    return Ok(());
                }
                stats.narrow_tests += 1;
                let make_hit = |fraction, normal, witnesses| AngularSweepHit2d {
                    collider,
                    body,
                    sensor: proxy.policy.sensor,
                    fraction,
                    pose: pose_at(fraction),
                    normal,
                    witnesses,
                };
                let result = if shapes_overlap(start, proxy.shape) {
                    Some((true, make_hit(0.0, None, [None; 2])))
                } else if let Some(cast) = analytic {
                    cast.hit(proxy.shape).map(|h| {
                        let witnesses = if matches!(start, Shape::Circle(_)) {
                            [h.witness, None]
                        } else {
                            [None, h.witness]
                        };
                        (false, make_hit(h.fraction, h.normal, witnesses))
                    })
                } else if angular != 0.0 {
                    let target = Trajectory {
                        shape: proxy.shape,
                        linear: Vec2::ZERO,
                        angle: 0.0,
                        angular: 0.0,
                    };
                    if sweep.max_angular_samples == DEFAULT_SAMPLES
                        && let Some((initial, hit)) = best
                        && (initial || separated_prefix(motion, target, hit.fraction))
                    {
                        return Ok(());
                    }
                    // Keep the full interval partition and witness fraction
                    // when the prefix could contain a tie or an earlier hit.
                    match first_witness(
                        motion,
                        target,
                        1.0,
                        &mut samples,
                        sweep.max_angular_samples,
                    ) {
                        Ok(Prediction::Hit(fraction)) => {
                            // Rectangle pairs can have competing first-contact
                            // normals. A circle on a rectangle supplies a unique
                            // closest surface direction at a witnessed entry.
                            let geometry = match proxy.shape {
                                Shape::Circle(_) => {
                                    geometry::query_contact(shape_at(motion, fraction), proxy.shape)
                                }
                                Shape::Box(_) => None,
                            };
                            let normal = geometry.map(|m| (-m.normal).into());
                            let witnesses = geometry.map_or([None; 2], |m| {
                                let point = m.points()[0];
                                [Some(point.a.into()), Some(point.b.into())]
                            });
                            Some((false, make_hit(fraction, normal, witnesses)))
                        }
                        Ok(Prediction::Clear) => None,
                        Ok(Prediction::Unresolved { from, error }) => {
                            let issue = if matches!(error, PhysicsError::SimulationLimit(_)) {
                                AngularSweepIssue2d::SampleLimit
                            } else {
                                AngularSweepIssue2d::Numerical
                            };
                            record_uncertainty(&mut unknown, (from, collider, issue));
                            None
                        }
                        Err(PhysicsError::SimulationLimit(_)) => {
                            record_uncertainty(
                                &mut unknown,
                                (0.0, collider, AngularSweepIssue2d::SampleLimit),
                            );
                            None
                        }
                        Err(error) => return Err(error),
                    }
                } else {
                    None
                };
                if let Some((initial, hit)) = result
                    && best.is_none_or(|(_, best)| {
                        (hit.fraction, hit.collider) < (best.fraction, best.collider)
                    })
                {
                    best = Some((initial, hit));
                }
                Ok(())
            })?;
        let outcome = match (best, unknown) {
            (Some((true, hit)), _) => AngularSweepOutcome2d::InitialOverlap(hit),
            (best, Some((from, collider, issue)))
                if best.is_none_or(|(_, hit)| from <= hit.fraction) =>
            {
                AngularSweepOutcome2d::Inconclusive {
                    collider,
                    earliest_possible_fraction: from,
                    issue,
                }
            }
            (Some((false, hit)), _) => AngularSweepOutcome2d::Impact(hit),
            (None, _) => AngularSweepOutcome2d::Clear,
        };
        Ok(AngularSweepResult2d {
            outcome,
            bounds,
            stats,
            angular_samples: samples,
        })
    }
}

fn record_uncertainty(
    current: &mut Option<(f64, ColliderId, AngularSweepIssue2d)>,
    new: (f64, ColliderId, AngularSweepIssue2d),
) {
    if current.is_none_or(|old| (new.0, new.1) < (old.0, old.1)) {
        *current = Some(new);
    }
}
