//! Port of 009A.1's checked geometry with production input bounds.

mod box_box;
mod circle_box;
mod circles;
mod manifold;
mod math;
mod shapes;

use super::{PhysicsError, Pose2d, Shape2d};
use shapes::Circle;

pub(super) use box_box::projected_radius;
pub(super) use manifold::query_contact;
pub use manifold::{Face, Feature};
pub(super) use manifold::{Manifold, contact};
pub(super) use math::Vec2;
pub(super) use shapes::Error as ShapeError;
pub(super) use shapes::{Aabb, Box2, Shape};

impl From<shapes::Error> for PhysicsError {
    fn from(error: shapes::Error) -> Self {
        use shapes::Error::*;
        Self::CollisionGeometry(match error {
            NonFinite => "nonfinite geometry",
            CenterOutOfRange => "center outside production domain",
            NonPositiveSize | SizeOutOfRange => "dimension outside production domain",
            AngleOutOfRange => "angle outside production domain",
            Nonrepresentable => "nonrepresentable geometry",
            SameId => "self-pair",
            UnusableManifold => "unusable manifold",
        })
    }
}

pub(super) fn shape(pose: Pose2d, dimensions: Shape2d) -> Result<Shape, PhysicsError> {
    let [x, y] = pose.position;
    let center = Vec2::new(x, y);
    Ok(match dimensions {
        Shape2d::Circle { radius } => {
            if !(-std::f64::consts::TAU..=std::f64::consts::TAU).contains(&pose.angle) {
                return Err(PhysicsError::CollisionGeometry("invalid circle pose angle"));
            }
            Shape::Circle(Circle::new(center, radius)?)
        }
        Shape2d::Box {
            half_extents: [hx, hy],
        } => Shape::Box(Box2::new(center, Vec2::new(hx, hy), pose.angle)?),
    })
}
