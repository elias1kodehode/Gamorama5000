use super::manifold::{Face, Feature, Manifold, Point};
use super::math::Vec2;
use super::shapes::{Box2, Error};

#[derive(Clone, Copy)]
struct Axis {
    owner: usize,
    face: Face,
    separation: f64,
}

// Own radii are exact half-extents in the cached orthonormal frame. Compute only
// the other box's projection to avoid introducing a second self-dot rounding.
pub(in crate::physics) fn projected_radius(rect: Box2, direction: Vec2) -> f64 {
    let local = rect.local_direction(direction);
    local.x.abs() * rect.half().x + local.y.abs() * rect.half().y
}

pub fn contact(a: Box2, b: Box2) -> Result<Option<Manifold>, Error> {
    let shapes = [a, b];
    let delta = b.center() - a.center();
    let (mut axes, mut best, mut scale) = ([None; 4], f64::NEG_INFINITY, 0.0_f64);
    for (owner, reference) in shapes.into_iter().enumerate() {
        let other = shapes[1 - owner];
        let towards_other = if owner == 0 { delta } else { -delta };
        for axis in 0..2 {
            let direction = reference.axis(axis);
            let projection = towards_other.dot(direction);
            let radius = reference.half().component(axis) + projected_radius(other, direction);
            let separation = projection.abs() - radius;
            if separation > 0.0 {
                return Ok(None);
            }
            let positive = if projection == 0.0 {
                owner == 0
            } else {
                projection > 0.0
            };
            let face = Face::new(axis, positive);
            axes[2 * owner + axis] = Some(Axis {
                owner,
                face,
                separation,
            });
            best = best.max(separation);
            scale = scale.max(projection.abs()).max(radius);
        }
    }

    // Stable order for nearly equal axes. If roundoff prevents clipping on
    // the preferred face, try only the other numerically tied candidates.
    let tie = 16.0 * f64::EPSILON * scale;
    for axis in axes.into_iter().flatten() {
        if best - axis.separation <= tie {
            let reference = shapes[axis.owner];
            let incident = shapes[1 - axis.owner];
            if let Some(m) = clip(reference, incident, axis.face, axis.separation)? {
                return Ok(Some(if axis.owner == 0 { m } else { m.reversed() }));
            }
        }
    }
    Err(Error::UnusableManifold)
}

#[derive(Clone, Copy)]
struct End {
    t: f64,
    reference_side: Option<bool>,
}

fn clip_side_planes(origin: f64, slope: f64, half: f64) -> Option<[End; 2]> {
    let mut ends = [
        End {
            t: 0.0,
            reference_side: None,
        },
        End {
            t: 1.0,
            reference_side: None,
        },
    ];
    if slope == 0.0 {
        return (origin.abs() <= half).then_some(ends);
    }
    let positive = slope > 0.0;
    let side = if positive { half } else { -half };
    let enter = (-side - origin) / slope;
    let leave = (side - origin) / slope;
    if enter > 0.0 {
        ends[0] = End {
            t: enter,
            reference_side: Some(!positive),
        };
    }
    if leave < 1.0 {
        ends[1] = End {
            t: leave,
            reference_side: Some(positive),
        };
    }
    (ends[0].t <= ends[1].t).then_some(ends)
}

fn clip(
    reference: Box2,
    incident: Box2,
    face: Face,
    support_gap: f64,
) -> Result<Option<Manifold>, Error> {
    let outward = reference.axis(face.axis()) * face.sign();
    let tangent = 1 - face.axis();
    let tangent_axis = reference.axis(tangent);
    let half_t = reference.half().component(tangent);

    let normal_in_incident = incident.local_direction(outward);
    let axis = usize::from(normal_in_incident.y.abs() > normal_in_incident.x.abs());
    let incident_face = Face::new(axis, normal_in_incident.component(axis) < 0.0);
    let incident_tangent = 1 - axis;
    let incident_half_t = incident.half().component(incident_tangent);
    let edge_center =
        Vec2::ZERO.with_component(axis, incident_face.sign() * incident.half().component(axis));
    let edge_axis = incident.axis(incident_tangent);
    let relative_edge =
        incident.center() - reference.center() + incident.world_direction(edge_center);
    let edge_t_min =
        relative_edge.dot(tangent_axis) - edge_axis.dot(tangent_axis) * incident_half_t;
    let edge_t_span = edge_axis.dot(tangent_axis) * (2.0 * incident_half_t);
    let normal_span = normal_in_incident.component(incident_tangent) * (2.0 * incident_half_t);

    let Some(ends) = clip_side_planes(edge_t_min, edge_t_span, half_t) else {
        return Ok(None);
    };
    let mut points = [None; 2];
    for (index, end) in ends.into_iter().enumerate() {
        if index == 1 && end.t == ends[0].t {
            // Both clipped limits describe the very same point.
            break;
        }
        // Start at the incident support endpoint measured by SAT. Reusing that
        // gap avoids disagreeing with SAT about a support endpoint at zero.
        let from_support = if normal_span >= 0.0 {
            end.t
        } else {
            1.0 - end.t
        };
        let separation = normal_span.abs().mul_add(from_support, support_gap);
        if separation > 0.0 {
            continue;
        }

        let projected_t = if let Some(positive) = end.reference_side {
            if positive { half_t } else { -half_t }
        } else {
            edge_t_span
                .mul_add(end.t, edge_t_min)
                .clamp(-half_t, half_t)
        };
        let reference_local = Vec2::ZERO
            .with_component(
                face.axis(),
                face.sign() * reference.half().component(face.axis()),
            )
            .with_component(tangent, projected_t);
        let incident_local = edge_center.with_component(
            incident_tangent,
            (2.0 * incident_half_t).mul_add(end.t, -incident_half_t),
        );

        let reference_feature = if let Some(positive) = end.reference_side {
            face.vertex(positive)
        } else {
            Feature::Face(face)
        };
        let incident_feature = if end.t == 0.0 || end.t == 1.0 {
            incident_face.vertex(end.t == 1.0)
        } else {
            Feature::Face(incident_face)
        };
        points[index] = Some(Point {
            a: reference.world_point(reference_local),
            b: incident.world_point(incident_local),
            separation,
            features: [reference_feature, incident_feature],
        });
    }
    match points {
        [Some(first), second] => Manifold::new(outward, first, second).map(Some),
        [None, Some(point)] => Manifold::new(outward, point, None).map(Some),
        [None, None] => Ok(None),
    }
}
