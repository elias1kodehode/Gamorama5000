use std::f64::consts::TAU;

use crate::Error;
use crate::contract::{BodyKind, ColliderId};
use crate::math::Vec2;
use crate::shapes::{Box2, Circle, Shape};

pub const MIN_DT: f64 = 1.0 / 240.0;
pub const MAX_DT: f64 = 1.0 / 30.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub center: Vec2,
    pub angle: f64,
}

impl Pose {
    pub const fn at(x: f64, y: f64) -> Self {
        Self {
            center: Vec2::new(x, y),
            angle: 0.0,
        }
    }

    pub fn rotate(self, v: Vec2) -> Vec2 {
        let (sin, cos) = self.angle.sin_cos();
        Vec2::new(cos * v.x - sin * v.y, sin * v.x + cos * v.y)
    }

    pub fn local(self, world: Vec2) -> Vec2 {
        let (sin, cos) = self.angle.sin_cos();
        let v = world - self.center;
        Vec2::new(cos * v.x + sin * v.y, -sin * v.x + cos * v.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeSpec {
    Circle(f64),
    Box { half_x: f64, half_y: f64 },
}

impl ShapeSpec {
    fn validate(self) -> Result<(), Error> {
        let valid = |size| (0.005..=100.0).contains(&size);
        let supported = match self {
            Self::Circle(radius) => valid(radius),
            Self::Box { half_x, half_y } => valid(half_x) && valid(half_y),
        };
        if !supported {
            return Err(Error::Invalid("shape dimensions"));
        }
        Ok(())
    }

    pub fn inertia(self, mass: f64) -> f64 {
        match self {
            Self::Circle(radius) => 0.5 * mass * radius * radius,
            Self::Box { half_x, half_y } => mass * (half_x * half_x + half_y * half_y) / 3.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub restitution: f64,
    pub friction: f64,
}

impl Material {
    pub const DEFAULT: Self = Self {
        restitution: 0.0,
        friction: 0.6,
    };

    pub fn validate(self) -> Result<(), Error> {
        if !(0.0..=1.0).contains(&self.restitution) || !(0.0..=4.0).contains(&self.friction) {
            return Err(Error::Invalid("material"));
        }
        Ok(())
    }

    pub fn combine(self, other: Self) -> Self {
        Self {
            restitution: self.restitution.max(other.restitution),
            friction: (self.friction * other.friction).sqrt(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub id: ColliderId,
    pub kind: BodyKind,
    pub pose: Pose,
    pub previous: Pose,
    pub velocity: Vec2,
    pub omega: f64,
    pub force: Vec2,
    pub torque: f64,
    pub dimensions: ShapeSpec,
    pub material: Material,
    pub inv_mass: f64,
    pub inv_inertia: f64,
    pub shape_revision: u32,
    pub motion_revision: u32,
    pub sensor: bool,
}

impl Body {
    pub fn new(
        id: ColliderId,
        kind: BodyKind,
        pose: Pose,
        dimensions: ShapeSpec,
        mass: f64,
        material: Material,
    ) -> Result<Self, Error> {
        dimensions.validate()?;
        material.validate()?;
        let inertia = dimensions.inertia(mass);
        if !(0.01..=10_000.0).contains(&mass) || !(1e-7..=1e8).contains(&inertia) {
            return Err(Error::Invalid("mass or inertia"));
        }
        let responds = kind == BodyKind::Dynamic;
        let body = Self {
            id,
            kind,
            pose,
            previous: pose,
            velocity: Vec2::ZERO,
            omega: 0.0,
            force: Vec2::ZERO,
            torque: 0.0,
            dimensions,
            material,
            inv_mass: if responds { mass.recip() } else { 0.0 },
            inv_inertia: if responds { inertia.recip() } else { 0.0 },
            shape_revision: 0,
            motion_revision: 0,
            sensor: false,
        };
        body.validate_motion().map_err(|_| Error::Invalid("pose"))?;
        Ok(body)
    }

    pub fn shape(self) -> Result<Shape, Error> {
        Ok(match self.dimensions {
            ShapeSpec::Circle(radius) => Shape::Circle(Circle::new(self.pose.center, radius)?),
            ShapeSpec::Box { half_x, half_y } => Shape::Box(Box2::new(
                self.pose.center,
                Vec2::new(half_x, half_y),
                self.pose.angle,
            )?),
        })
    }

    pub fn validate_motion(self) -> Result<(), Error> {
        let valid = |v: Vec2, limit| v.finite() && v.max_abs() <= limit;
        if !valid(self.pose.center, 100_000.0)
            || !(-TAU..=TAU).contains(&self.pose.angle)
            || !valid(self.velocity, 10_000.0)
            || !(-10_000.0..=10_000.0).contains(&self.omega)
            || !valid(self.force, 1e8)
            || !(-1e8..=1e8).contains(&self.torque)
            || (self.kind == BodyKind::Static && (self.velocity != Vec2::ZERO || self.omega != 0.0))
        {
            return Err(Error::Numerical("motion outside the admitted domain"));
        }
        Ok(())
    }

    pub fn force_step(&mut self, gravity: Vec2, dt: f64) -> Result<(), Error> {
        self.previous = self.pose;
        if self.kind == BodyKind::Dynamic {
            self.velocity = self.velocity + (gravity + self.force * self.inv_mass) * dt;
            self.omega += self.torque * self.inv_inertia * dt;
        }
        self.validate_motion()
    }

    pub fn advance(&mut self, dt: f64) -> Result<(), Error> {
        if self.kind != BodyKind::Static {
            self.pose.center = self.pose.center + self.velocity * dt;
            self.pose.angle = wrap_angle(self.pose.angle + self.omega * dt);
        }
        self.validate_motion()
    }

    pub fn energy(self) -> f64 {
        if self.kind != BodyKind::Dynamic {
            return 0.0;
        }
        0.5 * (self.velocity.dot(self.velocity) / self.inv_mass
            + self.omega * self.omega / self.inv_inertia)
    }

    pub fn potential(self, gravity: Vec2) -> f64 {
        if self.kind != BodyKind::Dynamic {
            return 0.0;
        }
        -gravity.dot(self.pose.center) / self.inv_mass
    }

    pub fn contact_velocity(self, arm: Vec2) -> Vec2 {
        self.velocity + arm.perp() * self.omega
    }
}

pub fn wrap_angle(angle: f64) -> f64 {
    // Leave small and zero rotations intact rather than introducing a
    // rounding error through add-π, modular arithmetic and subtract-π.
    if angle.abs() > TAU {
        angle % TAU
    } else {
        angle
    }
}

pub fn validate_dt(dt: f64) -> Result<(), Error> {
    if !(MIN_DT..=MAX_DT).contains(&dt) {
        return Err(Error::Invalid("fixed timestep"));
    }
    Ok(())
}

pub fn disjoint(bodies: &mut [Body], indices: [usize; 2]) -> Result<[&mut Body; 2], Error> {
    bodies
        .get_disjoint_mut(indices)
        .map_err(|_| Error::Invalid("solver endpoints"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytic_disk_and_rectangle_inertias() {
        assert_eq!(ShapeSpec::Circle(2.0).inertia(3.0), 6.0);
        assert_eq!(
            ShapeSpec::Box {
                half_x: 1.0,
                half_y: 2.0
            }
            .inertia(3.0),
            5.0
        );
        let pose = Pose {
            center: Vec2::new(1.0, 2.0),
            angle: 0.7,
        };
        let local = Vec2::new(0.25, -0.75);
        assert!((pose.local(pose.center + pose.rotate(local)) - local).length() < 2e-10);
    }

    #[test]
    fn invalid_numeric_input_and_endpoint_alias_are_rejected() {
        let create = |mass, pose, size, friction| {
            Body::new(
                ColliderId {
                    slot: 0,
                    generation: 1,
                },
                BodyKind::Dynamic,
                pose,
                ShapeSpec::Circle(size),
                mass,
                Material {
                    restitution: 0.0,
                    friction,
                },
            )
        };
        assert!(create(0.0, Pose::default(), 1.0, 0.0).is_err());
        assert!(create(1.0, Pose::at(f64::NAN, 0.0), 1.0, 0.0).is_err());
        assert!(create(1.0, Pose::default(), f64::INFINITY, 0.0).is_err());
        assert!(create(1.0, Pose::default(), 1.0, -0.1).is_err());
        assert!(validate_dt(f64::NAN).is_err());
        assert!(validate_dt(1.0 / 29.0).is_err());
        assert!(validate_dt(1.0 / 60.0).is_ok());
        let mut bodies = [create(1.0, Pose::default(), 1.0, 0.0).unwrap(); 2];
        assert!(disjoint(&mut bodies, [0, 0]).is_err());
    }
}
