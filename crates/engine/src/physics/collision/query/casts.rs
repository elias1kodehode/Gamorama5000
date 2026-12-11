use super::{QueryImpact2d, Ray, bounds_overlap, slab};
use crate::physics::geometry::{Box2, Shape, Vec2, projected_radius, shape};
use crate::physics::{PhysicsError, Pose2d, Shape2d};

fn box_axes(a: Box2, b: Box2) -> impl Iterator<Item = (Vec2, f64)> {
    [(a, b), (b, a)].into_iter().flat_map(|(reference, other)| {
        (0..2).map(move |i| {
            let axis = reference.axis(i);
            (
                axis,
                reference.half().component(i) + projected_radius(other, axis),
            )
        })
    })
}

pub(in crate::physics) fn shapes_overlap(a: Shape, b: Shape) -> bool {
    match (a, b) {
        (Shape::Circle(a), Shape::Circle(b)) => {
            (b.center() - a.center()).length() <= a.radius() + b.radius()
        }
        (Shape::Circle(circle), Shape::Box(rect)) | (Shape::Box(rect), Shape::Circle(circle)) => {
            let center = rect.local_point(circle.center());
            (center - rect.clamp_local(center)).length() <= circle.radius()
        }
        (Shape::Box(a), Shape::Box(b)) => {
            let offset = a.center() - b.center();
            box_axes(a, b).all(|(axis, radius)| offset.dot(axis).abs() <= radius)
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cast {
    start: Shape,
    ray: Ray,
    min: Vec2,
    max: Vec2,
}

impl Cast {
    pub(super) fn new(
        pose: Pose2d,
        dimensions: Shape2d,
        translation: [f64; 2],
    ) -> Result<Self, PhysicsError> {
        pose.validate()?;
        dimensions.validate()?;
        let delta = Vec2::from(translation);
        let direction = delta
            .unit()
            .ok_or(PhysicsError::InvalidNumber("cast translation"))?;
        let from = Vec2::from(pose.position);
        let end = Pose2d {
            position: (from + delta).into(),
            ..pose
        };
        end.validate()?;
        let start = shape(pose, dimensions)?;
        let start_bounds = start.aabb();
        let end_bounds = shape(end, dimensions)?.aabb();
        Ok(Self {
            start,
            ray: Ray {
                from,
                direction,
                length: delta.length(),
            },
            min: Vec2::new(
                start_bounds.min().x.min(end_bounds.min().x),
                start_bounds.min().y.min(end_bounds.min().y),
            ),
            max: Vec2::new(
                start_bounds.max().x.max(end_bounds.max().x),
                start_bounds.max().y.max(end_bounds.max().y),
            ),
        })
    }

    pub(super) fn intersects_bounds(self, min: Vec2, max: Vec2) -> bool {
        bounds_overlap(self.min, self.max, min, max)
    }

    pub(super) fn hit(self, target: Shape) -> Option<QueryImpact2d> {
        let initial_overlap = shapes_overlap(self.start, target);
        let (distance, normal) = if initial_overlap {
            (0.0, None)
        } else {
            let (distance, normal, _) = entry(self.ray, self.start, target)?;
            (distance, normal)
        };
        if !(0.0..=self.ray.length).contains(&distance) {
            return None;
        }
        let position = self.ray.from + self.ray.direction * distance;
        let witness = normal.and_then(|n| match (self.start, target) {
            (Shape::Circle(circle), _) => Some(position - n * circle.radius()),
            (_, Shape::Circle(circle)) => Some(circle.center() + n * circle.radius()),
            _ => None,
        });
        Some(QueryImpact2d {
            position: position.into(),
            distance,
            fraction: distance / self.ray.length,
            normal: normal.map(Into::into),
            witness: witness.map(Into::into),
            initial_overlap,
        })
    }
}

/// Entry for an initially separated pair with fixed orientations. A tangential
/// box sweep with no interior intersection has no physical TOI.
pub(in crate::physics) fn translation_entry(
    start: Shape,
    target: Shape,
    displacement: Vec2,
) -> Option<(f64, Option<Vec2>)> {
    let ray = Ray {
        from: start.center(),
        direction: displacement.unit()?,
        length: displacement.length(),
    };
    let (distance, normal, grazing) = entry(ray, start, target)?;
    (!grazing && (0.0..=ray.length).contains(&distance)).then_some((distance / ray.length, normal))
}

fn entry(ray: Ray, start: Shape, target: Shape) -> Option<(f64, Option<Vec2>, bool)> {
    let (distance, normal) = match (start, target) {
        (Shape::Circle(a), Shape::Circle(b)) => {
            ray.circle_entry(b.center(), a.radius() + b.radius())?
        }
        (Shape::Circle(circle), Shape::Box(rect)) => rounded_box(ray, rect, circle.radius())?,
        (Shape::Box(rect), Shape::Circle(circle)) => {
            // In the moving box frame the stationary circle travels in reverse.
            let local = Ray {
                from: circle.center(),
                direction: -ray.direction,
                ..ray
            };
            let (distance, normal) = rounded_box(local, rect, circle.radius())?;
            (distance, normal.map(|normal| -normal))
        }
        (Shape::Box(a), Shape::Box(b)) => return swept_boxes(ray, a, b),
    };
    Some((distance, normal, false))
}

// The rectangle expanded by a disk is exactly the union of two strips and
// four corner disks. Entry into any constituent is entry into the union
// if it is the smallest nonnegative distance.
fn rounded_box(ray: Ray, rect: Box2, radius: f64) -> Option<(f64, Option<Vec2>)> {
    let local = Ray {
        from: rect.local_point(ray.from),
        direction: rect.local_direction(ray.direction),
        ..ray
    };
    let half = rect.half();
    let strips = [
        Vec2::new(half.x + radius, half.y),
        Vec2::new(half.x, half.y + radius),
    ];
    let corners = [
        Vec2::new(-half.x, -half.y),
        Vec2::new(-half.x, half.y),
        Vec2::new(half.x, -half.y),
        Vec2::new(half.x, half.y),
    ];
    // A local dot product can move the direction a few ulps from unit length.
    // Use a normalized local direction for circle intersections and convert
    // their distances back into the original world parameter.
    let speed = local.direction.length();
    let unit_ray = Ray {
        direction: local.direction.unit()?,
        ..local
    };
    let distance = strips
        .into_iter()
        .filter_map(|h| slab(local, -h, h).map(|(distance, _)| distance))
        .chain(corners.into_iter().filter_map(|corner| {
            unit_ray
                .circle_entry(corner, radius)
                .map(|(distance, _)| distance / speed)
        }))
        .filter(|d| (0.0..=ray.length).contains(d))
        .min_by(f64::total_cmp)?;
    let center = local.from + local.direction * distance;
    let normal = (center - rect.clamp_local(center))
        .unit()
        .map(|n| rect.world_direction(n));
    Some((distance, normal))
}

// Translation fixes the four separating axes. Intersect their time intervals.
fn swept_boxes(ray: Ray, moving: Box2, target: Box2) -> Option<(f64, Option<Vec2>, bool)> {
    let offset = moving.center() - target.center();
    let mut near = 0.0;
    let mut far = f64::INFINITY;
    let mut normal: Option<Vec2> = None;
    let mut ambiguous = false;
    let mut along_boundary = false;
    for (axis, radius) in box_axes(moving, target) {
        let p = offset.dot(axis);
        let speed = ray.direction.dot(axis);
        if speed == 0.0 {
            if p.abs() > radius {
                return None;
            }
            along_boundary |= p.abs() == radius;
            continue;
        }
        let a = (-radius - p) / speed;
        let b = (radius - p) / speed;
        let enters = a.min(b);
        let direction = axis * -speed.signum();
        if enters > near {
            near = enters;
            normal = Some(direction);
            ambiguous = false;
        } else if enters == near
            && normal.is_some_and(|n| n.dot(direction) < 1.0 - 8.0 * f64::EPSILON)
        {
            ambiguous = true;
        }
        far = far.min(a.max(b));
        if near > far {
            return None;
        }
    }
    let grazing = along_boundary || near == far;
    Some((
        near,
        if ambiguous || grazing { None } else { normal },
        grazing,
    ))
}
