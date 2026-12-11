use super::super::storage::LocalId;
use super::math::Vec2;
use super::shapes::{Error, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Face {
    NegX,
    PosX,
    NegY,
    PosY,
}

impl Face {
    pub(super) fn new(axis: usize, positive: bool) -> Self {
        match (axis, positive) {
            (0, false) => Self::NegX,
            (0, true) => Self::PosX,
            (1, false) => Self::NegY,
            (1, true) => Self::PosY,
            _ => unreachable!("box axis must be 0 or 1"),
        }
    }

    pub(super) fn axis(self) -> usize {
        usize::from(matches!(self, Self::NegY | Self::PosY))
    }

    fn positive(self) -> bool {
        matches!(self, Self::PosX | Self::PosY)
    }

    pub(super) fn sign(self) -> f64 {
        if self.positive() { 1.0 } else { -1.0 }
    }

    pub(super) fn vertex(self, tangent_positive: bool) -> Feature {
        let (x, y) = if self.axis() == 0 {
            (self.positive(), tangent_positive)
        } else {
            (tangent_positive, self.positive())
        };
        Feature::Vertex { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    #[default]
    Circle,
    Face(Face),
    Vertex {
        x: bool,
        y: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub a: Vec2,
    pub b: Vec2,
    pub separation: f64,
    pub features: [Feature; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manifold {
    pub normal: Vec2,
    points: [Point; 2],
    len: usize,
}

impl Manifold {
    pub fn new(normal: Vec2, first: Point, second: Option<Point>) -> Result<Self, Error> {
        let valid = |p: Point| {
            p.a.finite() && p.b.finite() && p.separation.is_finite() && p.separation <= 0.0
        };
        let len = if second.is_some() { 2 } else { 1 };
        let points = [first, second.unwrap_or_default()];
        if !normal.finite()
            || (normal.length() - 1.0).abs() > 8.0 * f64::EPSILON
            || !points[..len].iter().copied().all(valid)
        {
            return Err(Error::Nonrepresentable);
        }
        if len == 2 && points[0].features == points[1].features {
            return Err(Error::UnusableManifold);
        }
        Ok(Self {
            normal,
            points,
            len,
        })
    }

    pub fn points(&self) -> &[Point] {
        &self.points[..self.len]
    }

    fn sorted(mut self) -> Self {
        if self.len == 2 && self.points[0].features > self.points[1].features {
            self.points.swap(0, 1);
        }
        self
    }

    pub fn reversed(mut self) -> Self {
        self.normal = -self.normal;
        for point in &mut self.points[..self.len] {
            std::mem::swap(&mut point.a, &mut point.b);
            point.features.swap(0, 1);
        }
        self
    }
}

pub(in crate::physics) fn contact(
    a_id: LocalId,
    a: Shape,
    b_id: LocalId,
    b: Shape,
) -> Result<Option<Manifold>, Error> {
    use std::cmp::Ordering;
    match a_id.cmp(&b_id) {
        Ordering::Less => ordered(a, b).map(|m| m.map(Manifold::sorted)),
        Ordering::Greater => ordered(b, a).map(|m| m.map(|m| m.sorted().reversed())),
        Ordering::Equal => Err(Error::SameId),
    }
}

fn ordered(a: Shape, b: Shape) -> Result<Option<Manifold>, Error> {
    match (a, b) {
        (Shape::Circle(a), Shape::Circle(b)) => super::circles::contact(a, b),
        (Shape::Circle(a), Shape::Box(b)) => super::circle_box::contact(a, b),
        (Shape::Box(a), Shape::Circle(b)) => {
            super::circle_box::contact(b, a).map(|m| m.map(Manifold::reversed))
        }
        (Shape::Box(a), Shape::Box(b)) => super::box_box::contact(a, b),
    }
}

pub(in crate::physics) fn query_contact(a: Shape, b: Shape) -> Option<Manifold> {
    ordered(a, b).ok().flatten()
}
