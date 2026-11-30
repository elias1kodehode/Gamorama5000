use crate::manifold::{Feature, Manifold, Point};
use crate::math::Vec2;
use crate::shapes::{Circle, Error};

pub fn contact(a: Circle, b: Circle) -> Result<Option<Manifold>, Error> {
    let displacement = b.center() - a.center();
    let separation = displacement.length() - (a.radius() + b.radius());
    if separation > 0.0 {
        return Ok(None);
    }
    // The lower-ID circle fixes the canonical frame when the centers coincide.
    let normal = displacement.unit().unwrap_or(Vec2::X);
    let point = Point {
        a: a.center() + normal * a.radius(),
        b: b.center() - normal * b.radius(),
        separation,
        features: [Feature::Circle; 2],
    };
    Manifold::new(normal, point, None).map(Some)
}
