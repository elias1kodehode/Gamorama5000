use crate::manifold::{Face, Feature, Manifold, Point};
use crate::math::Vec2;
use crate::shapes::{Box2, Circle, Error};

pub fn contact(circle: Circle, rect: Box2) -> Result<Option<Manifold>, Error> {
    let center = rect.local_point(circle.center());
    let half = rect.half();
    let closest = Vec2::new(
        center.x.clamp(-half.x, half.x),
        center.y.clamp(-half.y, half.y),
    );
    let towards_box = closest - center;

    let (local_normal, box_point, feature, separation) = if let Some(normal) = towards_box.unit() {
        let separation = towards_box.length() - circle.radius();
        if separation > 0.0 {
            return Ok(None);
        }
        let feature = if closest.x.abs() == half.x && closest.y.abs() == half.y {
            Feature::Vertex {
                x: closest.x > 0.0,
                y: closest.y > 0.0,
            }
        } else {
            let axis = usize::from(towards_box.x == 0.0);
            Feature::Face(Face::new(axis, closest.component(axis) > 0.0))
        };
        (normal, closest, feature, separation)
    } else {
        // Include the boundary. Equal exit distances prefer +X, +Y, -X, -Y.
        let mut exit = Face::new(0, true);
        let mut distance = half.x - center.x;
        for face in [Face::new(1, true), Face::new(0, false), Face::new(1, false)] {
            let candidate =
                half.component(face.axis()) - face.sign() * center.component(face.axis());
            if candidate < distance {
                exit = face;
                distance = candidate;
            }
        }
        let outward = Vec2::ZERO.with_component(exit.axis(), exit.sign());
        (
            -outward,
            center.with_component(exit.axis(), exit.sign() * half.component(exit.axis())),
            Feature::Face(exit),
            -(distance + circle.radius()),
        )
    };

    let normal = rect.world_direction(local_normal);
    let point = Point {
        a: circle.center() + normal * circle.radius(),
        b: rect.world_point(box_point),
        separation,
        features: [Feature::Circle, feature],
    };
    Manifold::new(normal, point, None).map(Some)
}
