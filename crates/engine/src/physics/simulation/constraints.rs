use std::mem::size_of;

use super::execution::ActiveExecution;
use super::islands::{ParallelSolverStats2d, ParallelSolverTimings2d};
use super::{StepConfig2d, reserve};
use crate::physics::geometry::{self, Manifold, Vec2};
use crate::physics::storage::{Dense, LocalId};
use crate::physics::{
    Body, ColliderPair, ContactFeature, ContactKind, ContactManifold2d, Material2d, PhysicsError,
    PhysicsWorld2d, Pose2d, RestitutionCombine2d, Shape2d, Velocity2d,
};

pub(super) const MAX_ROWS: usize = 65_536;
pub(super) const RESTITUTION_THRESHOLD: f64 = 1.0;

#[derive(Clone, Copy)]
pub(super) struct Budget {
    pub rows: usize,
    pub operations: usize,
    pub geometry: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            rows: MAX_ROWS,
            operations: 2_000_000,
            geometry: 262_144,
        }
    }
}

pub(super) struct Work {
    pub velocity: usize,
}

impl Budget {
    fn check(self, pairs: usize, rows: usize, config: StepConfig2d) -> Result<Work, PhysicsError> {
        if rows > self.rows || pairs > self.rows {
            return Err(PhysicsError::SimulationLimit("prepared contact rows"));
        }
        let work = || PhysicsError::SimulationLimit("counted solver work");
        let velocity = rows
            .checked_mul(config.velocity_iterations)
            .ok_or_else(work)?;
        // Each refreshed pair can produce two position rows. Matching, warm
        // application and persistence each examine prepared points once.
        // Restitution classification can also examine each warm-started pair.
        let position = pairs
            .checked_mul(config.position_iterations * 2)
            .ok_or_else(work)?;
        let cache = rows
            .checked_mul(if config.warm_start { 3 } else { 0 })
            .and_then(|v| v.checked_add(if config.warm_start { pairs } else { 0 }))
            .ok_or_else(work)?;
        let work_count = velocity
            .checked_add(position)
            .and_then(|v| v.checked_add(cache))
            .ok_or_else(work)?;
        if work_count > self.operations {
            return Err(work());
        }
        let geometry = pairs
            .checked_mul(config.position_iterations + usize::from(config.warm_start))
            .ok_or(PhysicsError::SimulationLimit(
                "position and cache geometry work",
            ))?;
        if geometry > self.geometry {
            return Err(PhysicsError::SimulationLimit(
                "position and cache geometry work",
            ));
        }
        Ok(Work { velocity })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Impulse {
    pub normal: f64,
    pub tangent: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub(super) owner: LocalId,
    shape: u32,
    policy: u32,
    mass: u32,
    motion: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Inverse {
    pub mass: f64,
    pub inertia: f64,
}

impl Inverse {
    fn from_body(body: &Body) -> Self {
        match body.mass {
            Some(mass) => Self {
                mass: mass.mass.recip(),
                inertia: body.inertia.recip(),
            },
            None => Self::default(),
        }
    }
}

pub(super) struct Group {
    pub ids: [LocalId; 2],
    pub indices: [usize; 2],
    pub stamps: [Stamp; 2],
    pub shapes: [Shape2d; 2],
    pub normal: Vec2,
    pub friction: f64,
    pub inverse: [Inverse; 2],
    pub first: usize,
    pub len: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub features: [ContactFeature; 2],
    pub anchors: [Vec2; 2],
    pub arms: [Vec2; 2],
    effective: [f64; 2],
    pub target: f64,
    pub impulse: Impulse,
    pub matched: bool,
}

#[derive(Default)]
pub(super) struct Constraints {
    pub groups: Vec<Group>,
    pub rows: Vec<Row>,
}

impl Constraints {
    pub fn prepare(
        &mut self,
        world: &PhysicsWorld2d,
        config: StepConfig2d,
        restitution_combine: RestitutionCombine2d,
        budget: Budget,
    ) -> Result<Work, PhysicsError> {
        self.prepare_contacts(
            world,
            world.detection.contacts(),
            config,
            restitution_combine,
            budget,
            |_| true,
        )
    }

    pub(super) fn prepare_contacts(
        &mut self,
        world: &PhysicsWorld2d,
        contacts: &[ContactManifold2d],
        config: StepConfig2d,
        restitution_combine: RestitutionCombine2d,
        budget: Budget,
        restitution_allowed: impl Fn(ColliderPair) -> bool,
    ) -> Result<Work, PhysicsError> {
        self.groups.clear();
        self.rows.clear();
        let physical = || contacts.iter().filter(|m| m.kind == ContactKind::Physical);
        let mut rows = 0_usize;
        let pairs = physical().try_fold(0_usize, |count, m| {
            rows = rows
                .checked_add(m.points().len())
                .ok_or(PhysicsError::SimulationLimit("prepared contact rows"))?;
            Ok::<_, PhysicsError>(count + 1)
        })?;
        let work = budget.check(pairs, rows, config)?;
        reserve(
            &mut self.groups,
            pairs,
            budget.rows,
            "prepared contact pairs",
        )?;
        reserve(&mut self.rows, rows, budget.rows, "prepared contact rows")?;
        for m in physical() {
            let ids = [m.pair.a.local, m.pair.b.local];
            let a = world.colliders.get(world.collider_index(m.pair.a)?);
            let b = world.colliders.get(world.collider_index(m.pair.b)?);
            let owners = [a.body, b.body];
            let indices = [world.bodies.index(a.body)?, world.bodies.index(b.body)?];
            if indices[0] == indices[1] {
                return Err(PhysicsError::CollisionIntegrity("solver endpoints alias"));
            }
            let bodies = indices.map(|i| world.bodies.get(i));
            let inverse = bodies.map(Inverse::from_body);
            let normal = Vec2::from(m.normal);
            let (friction, restitution) =
                contact_coefficients(a.desc.material, b.desc.material, restitution_combine);
            let bounce = restitution_allowed(m.pair);
            let stamps = std::array::from_fn(|i| {
                let c = [a, b][i];
                let body = bodies[i];
                Stamp {
                    owner: owners[i],
                    shape: c.shape_revision,
                    policy: c.policy_revision,
                    mass: body.mass_revision,
                    motion: body.motion_revision,
                }
            });
            let first = self.rows.len();
            for point in m.points() {
                let witnesses = [point.witness_a.into(), point.witness_b.into()];
                let common = witnesses[0] + (witnesses[1] - witnesses[0]) * 0.5;
                let arms = bodies.map(|b| common - Vec2::from(b.pose.position));
                let anchors = std::array::from_fn(|i| local_point(bodies[i].pose, witnesses[i]));
                let kn = effective_inverse_mass(inverse, arms, normal)?;
                let kt = effective_inverse_mass(inverse, arms, normal.perp())?;
                let closing = closing_speed(bodies, arms, normal);
                let target = if bounce && closing > RESTITUTION_THRESHOLD {
                    closing * restitution
                } else {
                    0.0
                };
                if !closing.is_finite() || !target.is_finite() {
                    return Err(PhysicsError::SimulationNumerical("restitution target"));
                }
                self.rows.push(Row {
                    features: point.features,
                    anchors,
                    arms,
                    effective: [kn.recip(), kt.recip()],
                    target,
                    impulse: Impulse::default(),
                    matched: false,
                });
            }
            self.groups.push(Group {
                ids,
                indices,
                stamps,
                shapes: [a.desc.shape, b.desc.shape],
                normal,
                friction,
                inverse,
                first,
                len: m.points().len(),
            });
        }
        Ok(work)
    }

    pub fn sweep(&mut self, bodies: &mut Dense<Body>) -> Result<(), PhysicsError> {
        for group in &self.groups {
            let [a, b] = endpoints(bodies, group.indices)?;
            group.velocity_kernel().solve(
                [&mut a.velocity, &mut b.velocity],
                &mut self.rows[group.first..group.first + group.len],
            )?;
        }
        Ok(())
    }

    pub(super) fn solve_velocity(
        &mut self,
        world: &mut PhysicsWorld2d,
        iterations: usize,
        execution: Option<&mut ActiveExecution<'_>>,
        profile: bool,
        diagnostics: (&mut ParallelSolverStats2d, &mut ParallelSolverTimings2d),
    ) -> Result<(), PhysicsError> {
        if let Some((pool, enabled)) = execution.and_then(ActiveExecution::solver)
            && pool.solve(world, self, iterations, profile, enabled, diagnostics)?
        {
            return Ok(());
        }
        for _ in 0..iterations {
            self.sweep(&mut world.bodies)?;
        }
        Ok(())
    }

    pub fn bytes(&self) -> (usize, usize) {
        (
            self.groups.len() * size_of::<Group>() + self.rows.len() * size_of::<Row>(),
            self.reserved_bytes(),
        )
    }

    pub fn reserved_bytes(&self) -> usize {
        self.groups.capacity() * size_of::<Group>() + self.rows.capacity() * size_of::<Row>()
    }
}

impl Group {
    pub(super) fn velocity_kernel(&self) -> VelocityKernel {
        VelocityKernel {
            normal: self.normal,
            inverse: self.inverse,
            friction: self.friction,
        }
    }

    pub(super) fn manifold(&self, poses: [Pose2d; 2]) -> Result<Option<Manifold>, PhysicsError> {
        let [sa, sb] = [
            geometry::shape(poses[0], self.shapes[0])?,
            geometry::shape(poses[1], self.shapes[1])?,
        ];
        Ok(geometry::contact(self.ids[0], sa, self.ids[1], sb)?)
    }
}

#[derive(Clone, Copy)]
pub(super) struct VelocityKernel {
    normal: Vec2,
    inverse: [Inverse; 2],
    friction: f64,
}

impl VelocityKernel {
    #[inline]
    pub(super) fn solve(
        self,
        [a, b]: [&mut Velocity2d; 2],
        rows: &mut [Row],
    ) -> Result<(), PhysicsError> {
        let n = self.normal;
        let t = n.perp();
        for row in rows {
            let vn = relative_velocity([*a, *b], row.arms).dot(n);
            let accumulated = row.impulse.normal + (row.target - vn) * row.effective[0];
            if !accumulated.is_finite() {
                return Err(PhysicsError::SimulationNumerical("normal impulse"));
            }
            let normal = accumulated.max(0.0);
            apply_velocity(
                [a, b],
                self.inverse,
                row.arms,
                n * (normal - row.impulse.normal),
            );

            let vt = relative_velocity([*a, *b], row.arms).dot(t);
            let accumulated = row.impulse.tangent - vt * row.effective[1];
            let bound = self.friction * normal;
            if !accumulated.is_finite() || !bound.is_finite() {
                return Err(PhysicsError::SimulationNumerical("tangent impulse"));
            }
            let tangent = accumulated.clamp(-bound, bound);
            apply_velocity(
                [a, b],
                self.inverse,
                row.arms,
                t * (tangent - row.impulse.tangent),
            );
            row.impulse = Impulse { normal, tangent };
        }
        Ok(())
    }
}

pub(super) fn effective_inverse_mass(
    inverse: [Inverse; 2],
    arms: [Vec2; 2],
    direction: Vec2,
) -> Result<f64, PhysicsError> {
    let [a, b] = arms.map(|arm| arm.cross(direction));
    let k =
        inverse[0].mass + inverse[1].mass + inverse[0].inertia * a * a + inverse[1].inertia * b * b;
    if k.is_finite() && k > 1e-12 {
        Ok(k)
    } else {
        Err(PhysicsError::SimulationNumerical("effective inverse mass"))
    }
}

pub(super) fn relative([a, b]: [&Body; 2], arms: [Vec2; 2]) -> Vec2 {
    relative_velocity([a.velocity, b.velocity], arms)
}

fn relative_velocity([a, b]: [Velocity2d; 2], arms: [Vec2; 2]) -> Vec2 {
    Vec2::from(b.linear) + arms[1].perp() * b.angular
        - (Vec2::from(a.linear) + arms[0].perp() * a.angular)
}

pub(super) fn contact_coefficients(
    a: Material2d,
    b: Material2d,
    rule: RestitutionCombine2d,
) -> (f64, f64) {
    (
        (a.friction * b.friction).sqrt(),
        rule.combine(a.restitution, b.restitution),
    )
}

pub(super) fn closing_speed(bodies: [&Body; 2], arms: [Vec2; 2], normal: Vec2) -> f64 {
    -relative(bodies, arms).dot(normal)
}

pub(super) fn endpoints(
    bodies: &mut Dense<Body>,
    indices: [usize; 2],
) -> Result<[&mut Body; 2], PhysicsError> {
    bodies
        .pair_mut(indices)
        .ok_or(PhysicsError::CollisionIntegrity(
            "invalid prepared body pair",
        ))
}

pub(super) fn apply([a, b]: [&mut Body; 2], inverse: [Inverse; 2], arms: [Vec2; 2], impulse: Vec2) {
    apply_velocity([&mut a.velocity, &mut b.velocity], inverse, arms, impulse);
}

fn apply_velocity(
    velocities: [&mut Velocity2d; 2],
    inverse: [Inverse; 2],
    arms: [Vec2; 2],
    impulse: Vec2,
) {
    for (i, velocity) in velocities.into_iter().enumerate() {
        let mass = inverse[i];
        if mass.mass > 0.0 {
            let signed = if i == 0 { -impulse } else { impulse };
            velocity.linear = (Vec2::from(velocity.linear) + signed * mass.mass).into();
            velocity.angular += mass.inertia * arms[i].cross(signed);
        }
    }
}

pub(super) fn local_point(pose: Pose2d, point: Vec2) -> Vec2 {
    let v = point - Vec2::from(pose.position);
    let (sin, cos) = pose.angle.sin_cos();
    Vec2::new(cos * v.x + sin * v.y, -sin * v.x + cos * v.y)
}
