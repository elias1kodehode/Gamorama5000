use std::f64::consts::TAU;

use super::{BodyId, ColliderId, PhysicsError};

pub(super) const MAX_CENTER: f64 = 100_000.0;
pub(super) const MIN_SIZE: f64 = 0.005;
pub(super) const MAX_SIZE: f64 = 100.0;

/// Center-of-mass position in meters and counterclockwise angle in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose2d {
    pub position: [f64; 2],
    pub angle: f64,
}

impl Pose2d {
    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        bounded(self.position, MAX_CENTER, "position")?;
        bounded([self.angle], TAU, "angle")
    }
}

/// Linear velocity in m/s and angular velocity in rad/s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity2d {
    pub linear: [f64; 2],
    pub angular: f64,
}

impl Velocity2d {
    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        bounded(self.linear, 10_000.0, "linear velocity")?;
        bounded([self.angular], 10_000.0, "angular velocity")
    }
}

/// Persistent applied force in newtons and torque in newton-meters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Force2d {
    pub linear: [f64; 2],
    pub torque: f64,
}

impl Force2d {
    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        bounded(self.linear, 1e8, "force")?;
        bounded([self.torque], 1e8, "torque")
    }
}

/// Mass in kilograms and inertia in kg·m² when no collider is attached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassProperties2d {
    pub mass: f64,
    pub bare_inertia: f64,
}

impl MassProperties2d {
    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        range(self.mass, 0.01, 10_000.0, "mass")?;
        validate_inertia(self.bare_inertia)
    }
}

/// Type-specific construction settings for a rigid body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BodyMode2d {
    Static,
    Kinematic {
        velocity: Velocity2d,
    },
    Dynamic {
        velocity: Velocity2d,
        mass: MassProperties2d,
    },
}

/// Motion policy fixed when the body is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Static,
    Kinematic,
    Dynamic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyDesc2d {
    pub pose: Pose2d,
    pub mode: BodyMode2d,
}

/// A [`BodyDesc2d`] paired with an optional application-owned `u64` tag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaggedBodyDesc2d {
    pub desc: BodyDesc2d,
    pub user_data: u64,
}

impl BodyDesc2d {
    /// Construct a body descriptor with default `user_data` (`0`).
    pub fn new(pose: Pose2d, mode: BodyMode2d) -> Self {
        Self { pose, mode }
    }

    /// Pair this body descriptor with an application-owned `u64` tag.
    pub fn with_user_data(self, user_data: u64) -> TaggedBodyDesc2d {
        TaggedBodyDesc2d {
            desc: self,
            user_data,
        }
    }
}

impl From<BodyDesc2d> for TaggedBodyDesc2d {
    fn from(desc: BodyDesc2d) -> Self {
        Self { desc, user_data: 0 }
    }
}

/// A copy of the current body state. Editing the copy has no effect on the world.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BodyState2d {
    pub kind: BodyKind,
    pub pose: Pose2d,
    pub velocity: Velocity2d,
    pub force: Force2d,
    pub collider: Option<ColliderId>,
    /// Present only on dynamic bodies.
    pub mass: Option<MassProperties2d>,
    /// Centered inertia for a dynamic body. Immovable bodies report zero.
    pub inertia: f64,
    /// Optional application-owned tag (defaults to `0`).
    pub user_data: u64,
}

impl BodyState2d {
    pub fn inverse_mass(self) -> f64 {
        self.mass.map_or(0.0, |mass| mass.mass.recip())
    }
    pub fn inverse_inertia(self) -> f64 {
        if self.mass.is_some() {
            self.inertia.recip()
        } else {
            0.0
        }
    }
}

/// A centered shape. The box orientation follows the owning body's angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape2d {
    Circle { radius: f64 },
    Box { half_extents: [f64; 2] },
}

impl Shape2d {
    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        match self {
            Self::Circle { radius } => range(radius, MIN_SIZE, MAX_SIZE, "circle radius"),
            Self::Box { half_extents } => {
                for extent in half_extents {
                    range(extent, MIN_SIZE, MAX_SIZE, "box half extent")?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn inertia(self, mass: f64) -> Result<f64, PhysicsError> {
        let inertia = match self {
            Self::Circle { radius } => 0.5 * mass * radius * radius,
            Self::Box {
                half_extents: [x, y],
            } => mass * (x * x + y * y) / 3.0,
        };
        validate_inertia(inertia)?;
        Ok(inertia)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material2d {
    pub friction: f64,
    pub restitution: f64,
}

/// World-wide rule for mixing two validated restitution coefficients in `0..=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum RestitutionCombine2d {
    /// Use the larger coefficient.
    #[default]
    Maximum,
    /// Use the smaller coefficient.
    Minimum,
    /// Use the arithmetic mean.
    Average,
    /// Use the product.
    Multiply,
}

impl RestitutionCombine2d {
    pub(super) fn combine(self, a: f64, b: f64) -> f64 {
        match self {
            Self::Maximum => a.max(b),
            Self::Minimum => a.min(b),
            Self::Average => (a + b) * 0.5,
            Self::Multiply => a * b,
        }
    }
}

impl Default for Material2d {
    fn default() -> Self {
        Self {
            friction: 0.6,
            restitution: 0.0,
        }
    }
}

impl Material2d {
    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        range(self.friction, 0.0, 4.0, "friction")?;
        range(self.restitution, 0.0, 1.0, "restitution")
    }
}

/// Collision membership and accepted categories. An empty bit set is valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollisionFilter2d {
    pub category: u16,
    pub mask: u16,
}

impl Default for CollisionFilter2d {
    fn default() -> Self {
        Self {
            category: 1,
            mask: u16::MAX,
        }
    }
}

impl CollisionFilter2d {
    pub(super) fn allows_pair(self, other: Self) -> bool {
        self.category & other.mask != 0 && other.category & self.mask != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColliderDesc2d {
    pub shape: Shape2d,
    pub material: Material2d,
    pub sensor: bool,
    pub filter: CollisionFilter2d,
    /// Optional application-owned tag (defaults to `0`).
    pub user_data: u64,
}

impl ColliderDesc2d {
    /// Construct a descriptor with default material, filtering, and `user_data` (`0`).
    pub fn new(shape: Shape2d) -> Self {
        Self {
            shape,
            material: Material2d::default(),
            sensor: false,
            filter: CollisionFilter2d::default(),
            user_data: 0,
        }
    }

    /// Set the optional application-owned `u64` tag on this collider descriptor.
    pub fn with_user_data(mut self, user_data: u64) -> Self {
        self.user_data = user_data;
        self
    }

    pub(super) fn validate(self) -> Result<(), PhysicsError> {
        self.shape.validate()?;
        self.material.validate()
    }
}

/// A copy of the collider's current properties and its owning body.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ColliderState2d {
    pub body: BodyId,
    pub desc: ColliderDesc2d,
    /// Optional application-owned tag (matches `desc.user_data`, defaults to `0`).
    pub user_data: u64,
}

pub(super) fn bounded<const N: usize>(
    values: [f64; N],
    abs: f64,
    field: &'static str,
) -> Result<(), PhysicsError> {
    for value in values {
        range(value, -abs, abs, field)?;
    }
    Ok(())
}

fn range(value: f64, min: f64, max: f64, field: &'static str) -> Result<(), PhysicsError> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(PhysicsError::InvalidNumber(field))
    }
}

fn validate_inertia(value: f64) -> Result<(), PhysicsError> {
    range(value, 1e-7, 1e8, "inertia")
}
