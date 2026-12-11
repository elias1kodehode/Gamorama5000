use std::f64::consts::TAU;

use super::math::Vec2;

use super::super::types::{MAX_CENTER, MAX_SIZE, MIN_SIZE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NonFinite,
    CenterOutOfRange,
    NonPositiveSize,
    SizeOutOfRange,
    AngleOutOfRange,
    Nonrepresentable,
    SameId,
    UnusableManifold,
}

fn validate(center: Vec2, smallest: f64, largest: f64) -> Result<(), Error> {
    if !center.finite() || !smallest.is_finite() || !largest.is_finite() {
        return Err(Error::NonFinite);
    }
    if center.max_abs() > MAX_CENTER {
        return Err(Error::CenterOutOfRange);
    }
    if smallest <= 0.0 {
        return Err(Error::NonPositiveSize);
    }
    if smallest < MIN_SIZE || largest > MAX_SIZE {
        return Err(Error::SizeOutOfRange);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    center: Vec2,
    radius: f64,
}

impl Circle {
    pub fn new(center: Vec2, radius: f64) -> Result<Self, Error> {
        validate(center, radius, radius)?;
        Ok(Self { center, radius })
    }

    pub fn radius(self) -> f64 {
        self.radius
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box2 {
    center: Vec2,
    half: Vec2,
    axes: [Vec2; 2],
}

impl Box2 {
    pub fn new(center: Vec2, half: Vec2, angle: f64) -> Result<Self, Error> {
        if !half.finite() || !angle.is_finite() {
            return Err(Error::NonFinite);
        }
        validate(center, half.x.min(half.y), half.x.max(half.y))?;
        if angle.abs() > TAU {
            return Err(Error::AngleOutOfRange);
        }
        Ok(Self {
            center,
            half,
            axes: box_axes(angle).ok_or(Error::Nonrepresentable)?,
        })
    }

    pub(in crate::physics) fn with_angle(self, angle: f64) -> Self {
        Self {
            axes: box_axes(angle).expect("finite CCD sample angle"),
            ..self
        }
    }

    pub fn half(self) -> Vec2 {
        self.half
    }

    pub fn axis(self, index: usize) -> Vec2 {
        self.axes[index]
    }

    pub fn world_direction(self, local: Vec2) -> Vec2 {
        self.axes[0] * local.x + self.axes[1] * local.y
    }

    pub fn local_direction(self, world: Vec2) -> Vec2 {
        Vec2::new(world.dot(self.axes[0]), world.dot(self.axes[1]))
    }

    pub fn world_point(self, local: Vec2) -> Vec2 {
        self.center + self.world_direction(local)
    }

    pub fn local_point(self, world: Vec2) -> Vec2 {
        self.local_direction(world - self.center)
    }

    pub fn clamp_local(self, point: Vec2) -> Vec2 {
        Vec2::new(
            point.x.clamp(-self.half.x, self.half.x),
            point.y.clamp(-self.half.y, self.half.y),
        )
    }
}

fn box_axes(angle: f64) -> Option<[Vec2; 2]> {
    let (sin, cos) = angle.sin_cos();
    let x = Vec2::new(cos, sin).unit()?;
    Some([x, x.perp()])
}

impl Circle {
    pub fn center(self) -> Vec2 {
        self.center
    }
}

impl Box2 {
    pub fn center(self) -> Vec2 {
        self.center
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Circle(Circle),
    Box(Box2),
}

impl Shape {
    pub fn center(self) -> Vec2 {
        match self {
            Self::Circle(circle) => circle.center(),
            Self::Box(rect) => rect.center(),
        }
    }

    pub(in crate::physics) fn translated(self, displacement: Vec2) -> Self {
        match self {
            Self::Circle(circle) => Self::Circle(Circle {
                center: circle.center + displacement,
                ..circle
            }),
            Self::Box(rect) => Self::Box(Box2 {
                center: rect.center + displacement,
                ..rect
            }),
        }
    }

    pub fn padded(self, margin: f64) -> Self {
        match self {
            Self::Circle(circle) => Self::Circle(Circle {
                radius: circle.radius + margin,
                ..circle
            }),
            Self::Box(rect) => Self::Box(Box2 {
                half: rect.half + Vec2::new(margin, margin),
                ..rect
            }),
        }
    }

    /// Intersect the disk envelope with the original bounds grown by the
    /// maximum point travel from rotation, then sweep along the center path.
    pub fn swept_aabb(self, translation: Vec2, turn: f64) -> Aabb {
        let mut start = self.aabb();
        if let Self::Box(rect) = self
            && turn != 0.0
        {
            let radius = rect.half().length().next_up();
            let disk = Aabb::from_extent(rect.center(), Vec2::new(radius, radius));
            let growth = (radius * (turn.abs().next_up() + 16.0 * f64::EPSILON)).next_up();
            start.min.x = (start.min.x - growth).next_down().max(disk.min.x);
            start.min.y = (start.min.y - growth).next_down().max(disk.min.y);
            start.max.x = (start.max.x + growth).next_up().min(disk.max.x);
            start.max.y = (start.max.y + growth).next_up().min(disk.max.y);
        }
        Aabb {
            min: Vec2::new(
                (start.min.x + translation.x.min(0.0)).next_down(),
                (start.min.y + translation.y.min(0.0)).next_down(),
            ),
            max: Vec2::new(
                (start.max.x + translation.x.max(0.0)).next_up(),
                (start.max.y + translation.y.max(0.0)).next_up(),
            ),
        }
    }

    pub fn aabb(self) -> Aabb {
        match self {
            Self::Circle(circle) => {
                Aabb::from_extent(circle.center, Vec2::new(circle.radius, circle.radius))
            }
            Self::Box(rect) => {
                let extent = |i| {
                    let a = (rect.axes[0].component(i).abs() * rect.half.x).next_up();
                    let b = (rect.axes[1].component(i).abs() * rect.half.y).next_up();
                    (a + b).next_up()
                };
                Aabb::from_extent(rect.center, Vec2::new(extent(0), extent(1)))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    min: Vec2,
    max: Vec2,
}

impl Aabb {
    fn from_extent(center: Vec2, extent: Vec2) -> Self {
        Self {
            min: Vec2::new(
                (center.x - extent.x).next_down(),
                (center.y - extent.y).next_down(),
            ),
            max: Vec2::new(
                (center.x + extent.x).next_up(),
                (center.y + extent.y).next_up(),
            ),
        }
    }

    pub fn min(self) -> Vec2 {
        self.min
    }

    pub fn max(self) -> Vec2 {
        self.max
    }

    #[cfg(test)]
    pub fn contains(self, point: Vec2) -> bool {
        self.min.x <= point.x
            && point.x <= self.max.x
            && self.min.y <= point.y
            && point.y <= self.max.y
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }
}
