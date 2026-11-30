use std::mem::size_of;

use crate::body::{Body, Material, disjoint};
use crate::contract::{BodyKind, ColliderId, Pair};
use crate::manifold::{Feature, Manifold, Point};
use crate::math::Vec2;
use crate::response::{apply, inverse_effective_mass, relative, restitution_target};
use crate::{Error, MAX_BODIES, MAX_MANIFOLDS, MAX_POINTS, MAX_VELOCITY_SWEEPS, reserve};

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub pair: Pair,
    pub normal: Vec2,
    pub points: [Point; 2],
    pub count: usize,
}

impl Input {
    pub fn new(a: ColliderId, b: ColliderId, manifold: Manifold) -> Self {
        let manifold = if a <= b {
            manifold
        } else {
            manifold.reversed()
        };
        let mut points = [Point::default(); 2];
        let count = manifold.points().len();
        points[..count].copy_from_slice(manifold.points());
        Self {
            pair: Pair::canonical(a, b),
            normal: manifold.normal,
            points,
            count,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub pair: Pair,
    pub features: [Feature; 2],
    pub revisions: [u32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Endpoint {
    pub motion_revision: u32,
    pub kind: BodyKind,
    pub material: Material,
    pub inv_mass: f64,
    pub inv_inertia: f64,
}

impl From<&Body> for Endpoint {
    fn from(body: &Body) -> Self {
        Self {
            motion_revision: body.motion_revision,
            kind: body.kind,
            material: body.material,
            inv_mass: body.inv_mass,
            inv_inertia: body.inv_inertia,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Impulses {
    pub normal: f64,
    pub tangent: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub key: Key,
    pub indices: [usize; 2],
    pub normal: Vec2,
    pub witness: Point,
    pub anchors: [Vec2; 2],
    pub arms: [Vec2; 2],
    pub endpoints: [Endpoint; 2],
    effective_mass: [f64; 2],
    pub target: f64,
    pub friction: f64,
    pub impulse: Impulses,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Residual {
    pub closing: f64,
    pub normal_negative: f64,
    pub complementarity: f64,
    pub cone: f64,
    pub sticking: f64,
}

impl Residual {
    fn include(&mut self, row: &Row, a: &Body, b: &Body) {
        let velocity = relative(a, b, row.arms);
        let gap = velocity.dot(row.normal) - row.target;
        let bound = row.friction * row.impulse.normal;
        self.closing = self.closing.max(-gap);
        self.normal_negative = self.normal_negative.max(-row.impulse.normal);
        self.complementarity = self.complementarity.max((row.impulse.normal * gap).abs());
        self.cone = self.cone.max(row.impulse.tangent.abs() - bound);
        if row.impulse.tangent.abs() < bound - 1e-12 {
            self.sticking = self.sticking.max(velocity.dot(row.normal.perp()).abs());
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Seed {
    pair: Pair,
    normal: Vec2,
    point: Point,
    indices: [usize; 2],
}

#[derive(Default)]
pub struct Preparation {
    index: Vec<(ColliderId, usize)>,
    seeds: Vec<Seed>,
    pub rows: Vec<Row>,
}

impl Preparation {
    pub fn order(&mut self, inputs: &[Input], one_point: bool, reverse: bool) -> Result<(), Error> {
        if inputs.len() > MAX_MANIFOLDS {
            return Err(Error::Limit("manifolds"));
        }
        self.seeds.clear();
        reserve(
            &mut self.seeds,
            inputs.len() * if one_point { 1 } else { 2 },
        )?;
        for input in inputs {
            if input.pair.0 >= input.pair.1 || !matches!(input.count, 1 | 2) {
                return Err(Error::Invalid("contact identity or count"));
            }
            let points = &input.points[..input.count];
            let one = points.iter().min_by_key(|p| p.features).unwrap();
            let selected = if one_point {
                std::slice::from_ref(one)
            } else {
                points
            };
            for &point in selected {
                self.seeds.push(Seed {
                    pair: input.pair,
                    normal: input.normal,
                    point,
                    indices: [0; 2],
                });
            }
        }
        self.seeds
            .sort_unstable_by_key(|s| (s.pair, s.point.features));
        if self
            .seeds
            .windows(2)
            .any(|p| p[0].pair == p[1].pair && p[0].point.features == p[1].point.features)
        {
            return Err(Error::Invalid("duplicate contact point"));
        }
        if reverse {
            self.seeds.reverse();
        }
        Ok(())
    }

    pub fn resolve(&mut self, bodies: &[Body]) -> Result<(), Error> {
        self.index_bodies(bodies)?;
        self.resolve_seeds()
    }

    pub fn index_bodies(&mut self, bodies: &[Body]) -> Result<(), Error> {
        if bodies.len() > MAX_BODIES {
            return Err(Error::Limit("bodies"));
        }
        self.index.clear();
        reserve(&mut self.index, bodies.len())?;
        self.index
            .extend(bodies.iter().enumerate().map(|(i, b)| (b.id, i)));
        self.index.sort_unstable_by_key(|entry| entry.0);
        if self.index.windows(2).any(|p| p[0].0.slot == p[1].0.slot) {
            return Err(Error::Invalid("duplicate live collider slot"));
        }
        Ok(())
    }

    pub fn resolve_seeds(&mut self) -> Result<(), Error> {
        for seed in &mut self.seeds {
            seed.indices = [
                lookup(&self.index, seed.pair.0)?,
                lookup(&self.index, seed.pair.1)?,
            ];
        }
        Ok(())
    }

    pub fn prepare(&mut self, bodies: &[Body]) -> Result<(), Error> {
        self.rows.clear();
        if self.seeds.len() > MAX_POINTS {
            return Err(Error::Limit("prepared points"));
        }
        reserve(&mut self.rows, self.seeds.len())?;
        for seed in &self.seeds {
            let [a, b] = seed.indices.map(|index| &bodies[index]);
            let point = seed.point;
            let n = seed.normal;
            let t = n.perp();
            // A midpoint expressed as a plus half the short displacement
            // preserves local detail at large admitted world coordinates.
            let application = point.a + (point.b - point.a) * 0.5;
            let arms = [application - a.pose.center, application - b.pose.center];
            let Some(kn) = inverse_effective_mass(a, b, arms, n)? else {
                continue;
            };
            let kt = inverse_effective_mass(a, b, arms, t)?
                .ok_or(Error::Numerical("missing tangent effective mass"))?;
            let surface = a.material.combine(b.material);
            let target = restitution_target(relative(a, b, arms).dot(n), surface.restitution);
            if !target.is_finite() {
                return Err(Error::Numerical("nonfinite restitution target"));
            }
            self.rows.push(Row {
                key: Key {
                    pair: seed.pair,
                    features: point.features,
                    revisions: [a.shape_revision, b.shape_revision],
                },
                indices: seed.indices,
                normal: n,
                witness: point,
                anchors: [a.pose.local(point.a), b.pose.local(point.b)],
                arms,
                endpoints: [a.into(), b.into()],
                effective_mass: [kn.recip(), kt.recip()],
                target,
                friction: surface.friction,
                impulse: Impulses::default(),
            });
        }
        Ok(())
    }

    pub fn indices(&self, pair: Pair) -> Result<[usize; 2], Error> {
        Ok([lookup(&self.index, pair.0)?, lookup(&self.index, pair.1)?])
    }

    pub fn temporary_bytes(&self) -> (usize, usize) {
        (
            self.index.len() * size_of::<(ColliderId, usize)>()
                + self.seeds.len() * size_of::<Seed>(),
            self.index.capacity() * size_of::<(ColliderId, usize)>()
                + self.seeds.capacity() * size_of::<Seed>(),
        )
    }
}

fn lookup(index: &[(ColliderId, usize)], id: ColliderId) -> Result<usize, Error> {
    let location = index
        .binary_search_by_key(&id, |e| e.0)
        .map_err(|_| Error::Invalid("stale collider in prepared contact"))?;
    Ok(index[location].1)
}

pub fn residual(rows: &[Row], bodies: &[Body]) -> Residual {
    let mut out = Residual::default();
    for row in rows {
        let [a, b] = row.indices.map(|i| &bodies[i]);
        out.include(row, a, b);
    }
    out
}

pub fn sweep(rows: &mut [Row], bodies: &mut [Body]) -> Result<f64, Error> {
    let mut work = 0.0;
    for row in rows {
        let [a, b] = disjoint(bodies, row.indices)?;
        let vn = relative(a, b, row.arms).dot(row.normal);
        let normal = row.impulse.normal + (row.target - vn) * row.effective_mass[0];
        if !normal.is_finite() {
            return Err(Error::Numerical("normal accumulation"));
        }
        let normal = normal.max(0.0);
        work += apply(a, b, row.arms, row.normal * (normal - row.impulse.normal));
        let t = row.normal.perp();
        let vt = relative(a, b, row.arms).dot(t);
        let tangent = row.impulse.tangent - vt * row.effective_mass[1];
        let bound = row.friction * normal;
        if !tangent.is_finite() || !bound.is_finite() {
            return Err(Error::Numerical("tangent accumulation"));
        }
        let tangent = tangent.clamp(-bound, bound);
        work += apply(a, b, row.arms, t * (tangent - row.impulse.tangent));
        row.impulse = Impulses { normal, tangent };
    }
    Ok(work)
}

pub fn solve(rows: &mut [Row], bodies: &mut [Body], sweeps: usize) -> Result<f64, Error> {
    if !(1..=MAX_VELOCITY_SWEEPS).contains(&sweeps) {
        return Err(Error::Invalid("velocity sweep count"));
    }
    let mut work = 0.0;
    for _ in 0..sweeps {
        work += sweep(rows, bodies)?;
    }
    for &body in bodies.iter() {
        body.validate_motion()?;
    }
    Ok(work)
}

pub fn geometry(a: &Body, b: &Body) -> Result<Option<Manifold>, Error> {
    Ok(crate::manifold::contact(
        a.id.slot,
        a.shape()?,
        b.id.slot,
        b.shape()?,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::{Pose, ShapeSpec};
    use crate::response::tests::{disk, near};

    fn rect(slot: u32, kind: BodyKind, y: f64) -> Body {
        Body::new(
            ColliderId {
                slot,
                generation: 1,
            },
            kind,
            Pose::at(0.0, y),
            ShapeSpec::Box {
                half_x: 1.0,
                half_y: 0.5,
            },
            1.0,
            Material::DEFAULT,
        )
        .unwrap()
    }

    fn input(a: &Body, b: &Body) -> Input {
        Input::new(a.id, b.id, geometry(a, b).unwrap().unwrap())
    }

    fn prepare(bodies: &[Body], inputs: &[Input], reverse: bool) -> Preparation {
        let mut prep = Preparation::default();
        prep.order(inputs, false, reverse).unwrap();
        prep.resolve(bodies).unwrap();
        prep.prepare(bodies).unwrap();
        prep
    }

    #[test]
    fn checked_geometry_supplies_disk_box_and_one_and_two_point_manifolds() {
        let a = disk(0, BodyKind::Dynamic, 0.0, 1.0);
        let b = disk(1, BodyKind::Dynamic, 0.9, 1.0);
        let disk_pair = input(&a, &b);
        assert_eq!(disk_pair.count, 1);
        near(disk_pair.points[0].separation, -0.1);
        let floor = rect(2, BodyKind::Static, -1.0);
        let patch = input(&floor, &a);
        assert_eq!(patch.count, 1);
        near(patch.points[0].separation, 0.0);
        let box_a = rect(3, BodyKind::Dynamic, 0.0);
        assert_eq!(input(&floor, &box_a).count, 2);
        let mut box_b = rect(4, BodyKind::Dynamic, 0.0);
        box_b.pose.angle = 0.5;
        box_b.pose.center.y = 0.35;
        assert_eq!(input(&floor, &box_b).count, 1);
        assert!(geometry(&a, &a).is_err());
    }

    #[test]
    fn symmetric_stack_is_independent_of_enumeration_but_exposes_order_sensitivity() {
        let floor = rect(2, BodyKind::Static, -1.0);
        let mut a = rect(5, BodyKind::Dynamic, -0.001);
        let mut b = rect(8, BodyKind::Dynamic, 0.998);
        a.velocity.y = -0.4;
        b.velocity.y = -0.6;
        let inputs = [input(&floor, &a), input(&a, &b)];
        let mut ordered = [floor, a, b];
        let mut permuted = [b, floor, a];
        let mut reverse = ordered;
        let mut reversed = [input(&b, &a), input(&a, &floor)];
        for p in &mut reversed {
            p.points.swap(0, 1);
        }
        let mut p = prepare(&ordered, &inputs, false);
        let mut q = prepare(&permuted, &reversed, false);
        let mut r = prepare(&reverse, &inputs, true);
        solve(&mut p.rows, &mut ordered, 4).unwrap();
        solve(&mut q.rows, &mut permuted, 4).unwrap();
        solve(&mut r.rows, &mut reverse, 4).unwrap();
        permuted.sort_unstable_by_key(|b| b.id);
        assert_eq!(ordered, permuted);
        assert_ne!(ordered, reverse);
        assert_eq!(ordered[0], floor);
        let measure = residual(&p.rows, &ordered);
        assert_eq!(measure.cone, 0.0);
        assert_eq!(measure.normal_negative, 0.0);
        let mut stale = [floor, a, b];
        stale[2].id.generation += 1;
        assert!(p.resolve(&stale).is_err());
    }

    #[test]
    fn friction_clamps_accumulated_value_and_can_reverse_after_normal_reduction() {
        let mut floor = rect(0, BodyKind::Static, -1.0);
        let mut disk = disk(1, BodyKind::Dynamic, 0.0, 1.0);
        floor.material.friction = 0.5;
        disk.material.friction = 0.5;
        disk.velocity = Vec2::new(5.0, -2.0);
        let report = input(&floor, &disk);
        let mut bodies = [floor, disk];
        let mut p = prepare(&bodies, &[report], false);
        let energy = bodies[1].energy();
        solve(&mut p.rows, &mut bodies, 1).unwrap();
        near(p.rows[0].impulse.normal, 2.0);
        near(p.rows[0].impulse.tangent, 1.0);
        near(bodies[1].velocity.x, 4.0);
        near(bodies[1].omega, -4.0);
        assert!(bodies[1].energy() < energy);
        // Emulate another row increasing the separating speed and
        // reversing the slip before this row is revisited.
        bodies[1].velocity = Vec2::new(-5.0, 1.5);
        solve(&mut p.rows, &mut bodies, 1).unwrap();
        near(p.rows[0].impulse.normal, 0.5);
        near(p.rows[0].impulse.tangent, -0.25);
        assert_eq!(residual(&p.rows, &bodies).cone, 0.0);

        floor.material.friction = 0.0;
        let mut zero = [floor, disk];
        let mut q = prepare(&zero, &[report], false);
        solve(&mut q.rows, &mut zero, 8).unwrap();
        near(zero[1].velocity.x, 5.0);
        near(zero[1].omega, 0.0);
    }
}
