use super::constraints::{self, Constraints};
use super::{StepReport, validate_pose, wrap_angle};
use crate::physics::geometry::Vec2;
use crate::physics::storage::Dense;
use crate::physics::{Body, PhysicsError, Pose2d};

const SLOP: f64 = 0.002;
const STRENGTH: f64 = 0.25;
const MAX_LINEAR: f64 = 0.10;
const MAX_ANGULAR: f64 = 0.10;

pub(super) fn sweep(
    constraints: &Constraints,
    bodies: &mut Dense<Body>,
    report: &mut StepReport,
) -> Result<(), PhysicsError> {
    for g in &constraints.groups {
        let poses = g.indices.map(|row| bodies.get(row).pose);
        report.position_geometry_checks += 1;
        let Some(m) = g.manifold(poses)? else {
            continue;
        };
        let normal = m.normal;
        let [a, b] = constraints::endpoints(bodies, g.indices)?;
        for point in m.points() {
            let local_a = constraints::local_point(poses[0], point.a);
            let local_b = constraints::local_point(poses[1], point.b);
            let arms = [rotate(a.pose, local_a), rotate(b.pose, local_b)];
            let centers = Vec2::from(b.pose.position) - Vec2::from(a.pose.position);
            let s = (centers + (arms[1] - arms[0])).dot(normal);
            if !s.is_finite() {
                return Err(PhysicsError::SimulationNumerical("position separation"));
            }
            let distance = (STRENGTH * (-s - SLOP).max(0.0)).min(MAX_LINEAR);
            if distance == 0.0 {
                continue;
            }
            let k = constraints::effective_inverse_mass(g.inverse, arms, normal)?;
            let turn =
                std::array::from_fn::<_, 2, _>(|i| g.inverse[i].inertia * arms[i].cross(normal));
            let max_turn = turn[0].abs().max(turn[1].abs());
            let impulse = (distance / k).min(if max_turn > 0.0 {
                MAX_ANGULAR / max_turn
            } else {
                f64::INFINITY
            });
            for (i, body) in [&mut *a, &mut *b].into_iter().enumerate() {
                if g.inverse[i].mass > 0.0 {
                    let signed = if i == 0 { -impulse } else { impulse };
                    body.pose.position = (Vec2::from(body.pose.position)
                        + normal * (signed * g.inverse[i].mass))
                        .into();
                    body.pose.angle = wrap_angle(body.pose.angle + signed * turn[i]);
                    validate_pose(body.pose)?;
                }
            }
            report.correction_points += 1;
        }
    }
    Ok(())
}

fn rotate(pose: Pose2d, v: Vec2) -> Vec2 {
    let (sin, cos) = pose.angle.sin_cos();
    Vec2::new(cos * v.x - sin * v.y, sin * v.x + cos * v.y)
}
