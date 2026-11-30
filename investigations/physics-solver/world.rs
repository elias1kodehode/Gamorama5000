use std::mem::size_of;
use std::time::{Duration, Instant};

use crate::body::{Body, Pose, validate_dt};
use crate::cache::{Cache, CacheStats};
use crate::contract::{BodyId, BodyKind, ColliderId, Deadline, Output, Policy, Proxy};
use crate::math::Vec2;
use crate::position::{self, Penetration};
use crate::shapes::Shape;
use crate::solver::{self, Input, Preparation, Residual, Row};
use crate::{
    Error, MAX_BODIES, MAX_MANIFOLDS, MAX_POSITION_SWEEPS, MAX_TICKS, MAX_VELOCITY_SWEEPS,
    MAX_WORK, reserve,
};

const INTEGRATED_BODIES: usize = 96;
pub const MAX_WALL: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub dt: f64,
    pub gravity: Vec2,
    pub velocity: usize,
    pub position: usize,
    pub warm: bool,
    pub one_point: bool,
    pub reverse: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dt: 1.0 / 60.0,
            gravity: Vec2::new(0.0, -9.81),
            velocity: 8,
            position: 3,
            warm: true,
            one_point: false,
            reverse: false,
        }
    }
}

impl Config {
    fn validate(self) -> Result<(), Error> {
        validate_dt(self.dt)?;
        if !self.gravity.finite()
            || self.gravity.max_abs() > 1e4
            || !(1..=MAX_VELOCITY_SWEEPS).contains(&self.velocity)
            || self.position > MAX_POSITION_SWEEPS
        {
            return Err(Error::Invalid("solver settings"));
        }
        Ok(())
    }
}

pub enum Command {
    Add(Body),
    Remove(ColliderId),
    Replace(Body),
    Teleport(ColliderId, Pose),
}

#[derive(Clone, Copy, Default)]
pub struct Stages {
    pub forces: u128,
    pub broad: u128,
    pub geometry: u128,
    pub order: u128,
    pub resolve: u128,
    pub prepare: u128,
    pub matching: u128,
    pub warm: u128,
    pub velocity: u128,
    pub integrate: u128,
    pub position: u128,
    pub update: u128,
    pub total: u128,
    pub audit: u128,
}

pub const STAGES: [&str; 14] = [
    "forces",
    "broad",
    "geometry",
    "order",
    "resolve",
    "prepare",
    "matching",
    "warm",
    "velocity",
    "integrate",
    "position",
    "update",
    "total",
    "audit",
];

impl Stages {
    pub fn values(self) -> [u128; STAGES.len()] {
        [
            self.forces,
            self.broad,
            self.geometry,
            self.order,
            self.resolve,
            self.prepare,
            self.matching,
            self.warm,
            self.velocity,
            self.integrate,
            self.position,
            self.update,
            self.total,
            self.audit,
        ]
    }
}

#[derive(Clone, Copy, Default)]
pub struct Report {
    pub manifolds: usize,
    pub points: usize,
    pub candidates: usize,
    pub max_restitution_target: f64,
    pub initial_depth: f64,
    pub before: Penetration,
    pub after: Penetration,
    pub residuals: [Residual; MAX_VELOCITY_SWEEPS + 1],
    pub kinetic: f64,
    pub potential: f64,
    pub correction_potential: f64,
    pub correction_linear: f64,
    pub correction_angular: f64,
    pub force_work: f64,
    pub prescribed_work: f64,
    pub momentum: Vec2,
    pub angular_momentum: f64,
    pub cache: CacheStats,
    pub times: Stages,
}

pub const MEMORY_KEYS: [&str; 8] = [
    "body_live",
    "body_reserved",
    "row_live",
    "row_reserved",
    "cache_live",
    "cache_reserved",
    "temp_live",
    "temp_reserved",
];

pub struct World {
    pub bodies: Vec<Body>,
    config: Config,
    known: Vec<[usize; 2]>,
    shapes: Vec<Shape>,
    proxies: Vec<Proxy>,
    candidates: Output,
    inputs: Vec<Input>,
    generations: Vec<Option<u32>>,
    prep: Preparation,
    cache: Cache,
    removed: usize,
    tick: usize,
    work: usize,
    started: Instant,
    deadline: Deadline,
    failed: bool,
}

impl World {
    pub fn new(config: Config, bodies: Vec<Body>) -> Result<Self, Error> {
        config.validate()?;
        if bodies.len() > INTEGRATED_BODIES {
            return Err(Error::Limit("quadratic integrated population"));
        }
        let mut world = Self {
            config,
            bodies: Vec::new(),
            known: Vec::new(),
            shapes: Vec::new(),
            proxies: Vec::new(),
            candidates: Output::default(),
            inputs: Vec::new(),
            generations: Vec::new(),
            prep: Preparation::default(),
            cache: Cache::default(),
            removed: 0,
            tick: 0,
            work: 0,
            started: Instant::now(),
            deadline: Deadline::new(MAX_WALL),
            failed: false,
        };
        reserve(&mut world.bodies, bodies.len())?;
        for body in bodies {
            world.command(Command::Add(body))?;
        }
        Ok(world)
    }

    pub fn tick(&self) -> usize {
        self.tick
    }

    fn lookup(&self, id: ColliderId) -> Result<usize, Error> {
        self.bodies
            .iter()
            .position(|b| b.id == id)
            .ok_or(Error::Invalid("stale command collider"))
    }

    pub fn command(&mut self, command: Command) -> Result<(), Error> {
        if self.failed {
            return Err(Error::Invalid("failed experimental world"));
        }
        match command {
            Command::Add(body) => {
                validate_descriptor(body)?;
                let slot = body.id.slot as usize;
                if self.bodies.len() == INTEGRATED_BODIES || slot >= MAX_BODIES {
                    return Err(Error::Limit("live bodies or identity range"));
                }
                if self.bodies.iter().any(|b| b.id.slot == body.id.slot)
                    || self
                        .generations
                        .get(slot)
                        .and_then(|g| *g)
                        .is_some_and(|g| g >= body.id.generation)
                {
                    return Err(Error::Invalid("live or retired identity"));
                }
                let count = self.bodies.len() + 1;
                reserve(&mut self.bodies, count)?;
                if slot >= self.generations.len() {
                    reserve(&mut self.generations, slot + 1)?;
                    self.generations.resize(slot + 1, None);
                }
                self.generations[slot] = Some(body.id.generation);
                self.bodies.push(body);
            }
            Command::Remove(id) => {
                let index = self.lookup(id)?;
                self.bodies.swap_remove(index);
                self.removed += self.cache.remove(id);
            }
            Command::Replace(mut body) => {
                validate_descriptor(body)?;
                let index = self.lookup(body.id)?;
                let old = &mut self.bodies[index];
                let next = |revision: u32, changed| {
                    revision
                        .checked_add(u32::from(changed))
                        .ok_or(Error::Limit("revision exhausted"))
                };
                body.shape_revision = next(old.shape_revision, body.dimensions != old.dimensions)?;
                body.motion_revision = next(
                    old.motion_revision,
                    body.pose != old.pose || body.sensor != old.sensor,
                )?;
                *old = body;
            }
            Command::Teleport(id, pose) => {
                let index = self.lookup(id)?;
                let mut body = self.bodies[index];
                body.pose = pose;
                body.previous = pose;
                body.validate_motion()?;
                body.motion_revision = body
                    .motion_revision
                    .checked_add(1)
                    .ok_or(Error::Limit("revision exhausted"))?;
                self.bodies[index] = body;
            }
        }
        Ok(())
    }

    pub fn memory(&self) -> [usize; MEMORY_KEYS.len()] {
        let (cache_live, cache_reserved) = self.cache.bytes();
        let (mut temp_live, mut temp_reserved) = self.prep.temporary_bytes();
        let mut add = |len, cap, unit| {
            temp_live += len * unit;
            temp_reserved += cap * unit;
        };
        add(
            self.known.len(),
            self.known.capacity(),
            size_of::<[usize; 2]>(),
        );
        add(
            self.shapes.len(),
            self.shapes.capacity(),
            size_of::<Shape>(),
        );
        add(
            self.proxies.len(),
            self.proxies.capacity(),
            size_of::<Proxy>(),
        );
        add(
            self.inputs.len(),
            self.inputs.capacity(),
            size_of::<Input>(),
        );
        add(
            self.generations.len(),
            self.generations.capacity(),
            size_of::<Option<u32>>(),
        );
        temp_live += std::mem::size_of_val(self.candidates.as_slice());
        temp_reserved += self.candidates.reserved_bytes();
        [
            self.bodies.len() * size_of::<Body>(),
            self.bodies.capacity() * size_of::<Body>(),
            self.prep.rows.len() * size_of::<Row>(),
            self.prep.rows.capacity() * size_of::<Row>(),
            cache_live,
            cache_reserved,
            temp_live,
            temp_reserved,
        ]
    }

    fn charge(&mut self, count: usize) -> Result<(), Error> {
        self.work = self
            .work
            .checked_add(count)
            .filter(|&n| n <= MAX_WORK)
            .ok_or(Error::Limit("total point sweep and candidate work"))?;
        Ok(())
    }

    fn discover(&mut self) -> Result<(), Error> {
        let n = self.bodies.len();
        self.charge(
            n.checked_mul(n.saturating_sub(1))
                .ok_or(Error::Limit("pair arithmetic"))?
                / 2,
        )?;
        reserve(&mut self.proxies, n)?;
        reserve(&mut self.shapes, n)?;
        self.proxies.clear();
        self.shapes.clear();
        self.candidates.clear();
        for &body in &self.bodies {
            let shape = body.shape()?;
            let policy = Policy {
                kind: body.kind,
                category: 1,
                mask: 1,
                sensor: body.sensor,
            };
            self.proxies
                .push(Proxy::new(body.id, BodyId(body.id.slot), policy, shape));
            self.shapes.push(shape);
        }
        crate::reference::enumerate(&self.proxies, &mut self.candidates, &self.deadline)?;
        Ok(())
    }

    fn contacts(&mut self) -> Result<(), Error> {
        self.inputs.clear();
        self.charge(self.candidates.as_slice().len())?;
        reserve(
            &mut self.inputs,
            self.candidates.as_slice().len().min(MAX_MANIFOLDS),
        )?;
        for &pair in self.candidates.as_slice() {
            let [a, b] = self.prep.indices(pair)?;
            if self.bodies[a].sensor || self.bodies[b].sensor {
                continue;
            }
            if let Some(m) =
                crate::manifold::contact(pair.0.slot, self.shapes[a], pair.1.slot, self.shapes[b])?
            {
                if self.inputs.len() == MAX_MANIFOLDS {
                    return Err(Error::Limit("manifold count"));
                }
                self.inputs.push(Input::new(pair.0, pair.1, m));
            }
        }
        Ok(())
    }

    fn current_penetration(&mut self) -> Result<Penetration, Error> {
        self.discover()?;
        self.charge(self.candidates.as_slice().len())?;
        let mut out = Penetration::default();
        for &pair in self.candidates.as_slice() {
            let [a, b] = self.prep.indices(pair)?;
            if self.bodies[a].sensor || self.bodies[b].sensor {
                continue;
            }
            if let Some(m) =
                crate::manifold::contact(pair.0.slot, self.shapes[a], pair.1.slot, self.shapes[b])?
            {
                out.include(m);
            }
        }
        Ok(out)
    }

    pub fn step(&mut self, audit: bool) -> Result<Report, Error> {
        if self.failed {
            return Err(Error::Invalid("failed experimental world"));
        }
        if self.started.elapsed() > MAX_WALL {
            return Err(Error::Timeout);
        }
        if self.tick == MAX_TICKS {
            return Err(Error::Limit("simulation ticks"));
        }
        self.failed = true;
        let report = self.step_inner(audit)?;
        self.tick += 1;
        self.failed = false;
        Ok(report)
    }

    fn step_inner(&mut self, audit: bool) -> Result<Report, Error> {
        let started = Instant::now();
        let mut r = Report::default();
        let Config {
            dt,
            gravity,
            velocity,
            position,
            warm,
            one_point,
            reverse,
        } = self.config;
        let before_forces = if audit {
            self.bodies.iter().map(|b| b.energy()).sum()
        } else {
            0.0
        };
        let t = Instant::now();
        for body in &mut self.bodies {
            body.force_step(gravity, dt)?;
        }
        r.times.forces = t.elapsed().as_nanos();
        if audit {
            r.force_work = self.bodies.iter().map(|b| b.energy()).sum::<f64>() - before_forces;
        }

        let t = Instant::now();
        self.prep.index_bodies(&self.bodies)?;
        r.times.resolve = t.elapsed().as_nanos();
        let t = Instant::now();
        self.discover()?;
        r.candidates = self.candidates.as_slice().len();
        r.times.broad = t.elapsed().as_nanos();
        let t = Instant::now();
        self.contacts()?;
        r.manifolds = self.inputs.len();
        r.times.geometry = t.elapsed().as_nanos();
        let t = Instant::now();
        self.prep.order(&self.inputs, one_point, reverse)?;
        r.times.order = t.elapsed().as_nanos();
        let t = Instant::now();
        self.prep.resolve_seeds()?;
        r.times.resolve += t.elapsed().as_nanos();
        let t = Instant::now();
        self.prep.prepare(&self.bodies)?;
        let rows = &self.prep.rows;
        self.known.clear();
        reserve(&mut self.known, self.inputs.len())?;
        self.known.extend(
            rows.chunk_by(|a, b| a.key.pair == b.key.pair)
                .map(|group| group[0].indices),
        );
        if reverse {
            self.known.reverse();
        }
        r.points = rows.len();
        if audit {
            r.max_restitution_target = rows.iter().map(|r| r.target).fold(0.0, f64::max);
            r.initial_depth = rows
                .iter()
                .map(|r| -r.witness.separation)
                .fold(0.0, f64::max);
        }
        r.times.prepare = t.elapsed().as_nanos();

        let row_passes = velocity
            .checked_add(position)
            .and_then(|v| v.checked_add(if warm { 2 } else { 0 }))
            .and_then(|v| v.checked_add(if audit { velocity + 1 } else { 0 }))
            .and_then(|v| v.checked_mul(r.points))
            .and_then(|v| v.checked_add(self.known.len() * (position + usize::from(warm))))
            .ok_or(Error::Limit("row visits"))?;
        self.charge(row_passes)?;
        if warm {
            let t = Instant::now();
            r.cache = self.cache.recover(&mut self.prep.rows);
            r.times.matching = t.elapsed().as_nanos();
            let t = Instant::now();
            r.prescribed_work += Cache::apply(&self.prep.rows, &mut self.bodies)?;
            r.times.warm = t.elapsed().as_nanos();
        }
        if audit {
            let t = Instant::now();
            r.residuals[0] = solver::residual(&self.prep.rows, &self.bodies);
            r.times.audit += t.elapsed().as_nanos();
            for i in 1..=velocity {
                let t = Instant::now();
                r.prescribed_work += solver::sweep(&mut self.prep.rows, &mut self.bodies)?;
                r.times.velocity += t.elapsed().as_nanos();
                let t = Instant::now();
                r.residuals[i] = solver::residual(&self.prep.rows, &self.bodies);
                r.times.audit += t.elapsed().as_nanos();
            }
        } else {
            let t = Instant::now();
            r.prescribed_work += solver::solve(&mut self.prep.rows, &mut self.bodies, velocity)?;
            r.times.velocity = t.elapsed().as_nanos();
        }

        let t = Instant::now();
        for b in &mut self.bodies {
            b.advance(dt)?;
        }
        r.times.integrate = t.elapsed().as_nanos();
        let mut before_poses = [Pose::default(); INTEGRATED_BODIES];
        let mut before_potential = 0.0;
        if audit {
            let t = Instant::now();
            r.before = self.current_penetration()?;
            for (i, b) in self.bodies.iter().enumerate() {
                before_poses[i] = b.pose;
                before_potential += b.potential(gravity);
            }
            r.times.audit += t.elapsed().as_nanos();
        }

        let t = Instant::now();
        for _ in 0..position {
            position::sweep(&mut self.bodies, &self.known, one_point)?;
        }
        r.times.position = t.elapsed().as_nanos();

        let t = Instant::now();
        if warm {
            self.cache.begin_update(r.points)?;
            for rows in self.prep.rows.chunk_by(|a, b| a.key.pair == b.key.pair) {
                let [a, b] = rows[0].indices.map(|i| &self.bodies[i]);
                if let Some(manifold) = solver::geometry(a, b)? {
                    self.cache
                        .keep_manifold(rows, rows[0].key.pair, a, b, manifold);
                }
            }
            r.cache.invalidated = self.cache.finish_update() + std::mem::take(&mut self.removed);
        }
        r.times.update = t.elapsed().as_nanos();
        if audit {
            let t = Instant::now();
            r.after = self.current_penetration()?;
            for (b, before) in self.bodies.iter().zip(before_poses) {
                r.kinetic += b.energy();
                r.potential += b.potential(gravity);
                r.correction_linear = r
                    .correction_linear
                    .max((b.pose.center - before.center).length());
                let angle = (b.pose.angle - before.angle).abs();
                r.correction_angular = r
                    .correction_angular
                    .max(angle.min((angle - std::f64::consts::TAU).abs()));
                if b.kind == BodyKind::Dynamic {
                    r.momentum = r.momentum + b.velocity * b.inv_mass.recip();
                    r.angular_momentum +=
                        b.pose.center.cross(b.velocity) / b.inv_mass + b.omega / b.inv_inertia;
                }
            }
            r.correction_potential = r.potential - before_potential;
            r.times.audit += t.elapsed().as_nanos();
        }
        r.times.total = started.elapsed().as_nanos().saturating_sub(r.times.audit);
        Ok(r)
    }
}

fn validate_descriptor(body: Body) -> Result<(), Error> {
    let mass = if body.kind == BodyKind::Dynamic {
        body.inv_mass.recip()
    } else {
        1.0
    };
    let descriptor = Body::new(
        body.id,
        body.kind,
        body.pose,
        body.dimensions,
        mass,
        body.material,
    )?;
    if (descriptor.inv_mass - body.inv_mass).abs() > 1e-12 * descriptor.inv_mass
        || (descriptor.inv_inertia - body.inv_inertia).abs() > 1e-12 * descriptor.inv_inertia
        || !body.inv_mass.is_finite()
        || !body.inv_inertia.is_finite()
    {
        return Err(Error::Invalid("inconsistent mass properties"));
    }
    body.validate_motion()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::{Material, ShapeSpec};
    use crate::response::tests::{disk, near};

    fn rect(slot: u32, kind: BodyKind, y: f64, hx: f64, hy: f64, mu: f64) -> Body {
        Body::new(
            ColliderId {
                slot,
                generation: 1,
            },
            kind,
            Pose::at(0.0, y),
            ShapeSpec::Box {
                half_x: hx,
                half_y: hy,
            },
            1.0,
            Material {
                restitution: 0.0,
                friction: mu,
            },
        )
        .unwrap()
    }

    fn ground(kind: BodyKind) -> Body {
        rect(0, kind, -0.5, 10.0, 0.5, 0.5)
    }

    #[test]
    fn integrated_cache_tracks_commands_and_expires_after_contact_disappears() {
        let mut ball = disk(2, BodyKind::Dynamic, 0.0, 1.0);
        ball.pose.center.y = 0.499;
        let mut world =
            World::new(Config::default(), vec![ground(BodyKind::Static), ball]).unwrap();
        assert_eq!(world.step(true).unwrap().cache.miss, 1);
        assert_eq!(world.step(true).unwrap().cache.hit, 1);
        world
            .command(Command::Teleport(ball.id, ball.pose))
            .unwrap();
        assert_eq!(world.step(true).unwrap().cache.rejected, 1);

        let mut larger = Body::new(
            ball.id,
            BodyKind::Dynamic,
            Pose::at(0.0, 0.599),
            ShapeSpec::Circle(0.6),
            1.0,
            ball.material,
        )
        .unwrap();
        world.command(Command::Replace(larger)).unwrap();
        let report = world.step(true).unwrap();
        assert_eq!((report.cache.miss, report.cache.invalidated), (1, 1));
        larger.inv_mass *= 0.5;
        larger.inv_inertia *= 0.5;
        world.command(Command::Replace(larger)).unwrap();
        assert_eq!(world.step(true).unwrap().cache.rejected, 1);
        world
            .command(Command::Teleport(ball.id, Pose::at(0.0, 2.0)))
            .unwrap();
        let report = world.step(true).unwrap();
        assert_eq!((report.points, report.cache.invalidated), (0, 1));
        world
            .command(Command::Teleport(ball.id, larger.pose))
            .unwrap();
        assert_eq!(world.step(true).unwrap().cache.miss, 1);
        world.command(Command::Remove(ball.id)).unwrap();
        assert!(world.command(Command::Add(ball)).is_err());
        ball.id.generation += 1;
        world.command(Command::Add(ball)).unwrap();
        let report = world.step(true).unwrap();
        assert_eq!((report.cache.miss, report.cache.invalidated), (1, 1));
    }

    #[test]
    fn current_pose_discovery_defers_new_overlaps_and_permits_tunneling() {
        let cfg = Config {
            gravity: Vec2::ZERO,
            ..Config::default()
        };
        let mut ball = disk(1, BodyKind::Dynamic, 0.0, 1.0);
        ball.pose.center.y = 0.52;
        ball.velocity.y = -2.0;
        let mut world = World::new(cfg, vec![ground(BodyKind::Static), ball]).unwrap();
        let new_overlap = world.step(true).unwrap();
        assert_eq!(new_overlap.points, 0);
        assert!(new_overlap.after.max > 0.01);
        assert_eq!(new_overlap.correction_linear, 0.0);
        assert_eq!(world.step(true).unwrap().points, 1);
        ball.pose.center.y = 1.5;
        ball.velocity.y = -180.0;
        let mut fast = World::new(cfg, vec![ground(BodyKind::Static), ball]).unwrap();
        assert_eq!(fast.step(true).unwrap().points, 0);
        near(fast.bodies[1].pose.center.y, -1.5);
    }

    #[test]
    fn sensor_keeps_candidates_but_cannot_apply_impulses() {
        let mut floor = ground(BodyKind::Static);
        floor.sensor = true;
        let mut ball = disk(1, BodyKind::Dynamic, 0.0, 1.0);
        ball.pose.center.y = 0.495;
        let mut world = World::new(Config::default(), vec![floor, ball]).unwrap();
        let report = world.step(true).unwrap();
        assert_eq!((report.candidates, report.points), (1, 0));
        near(world.bodies[1].velocity.y, -9.81 / 60.0);
    }

    #[test]
    fn position_correction_changes_potential_without_velocity_bias() {
        let mut ball = disk(1, BodyKind::Dynamic, 0.0, 1.0);
        ball.pose.center.y = 0.4;
        let input = vec![ground(BodyKind::Static), ball];
        let mut a = World::new(
            Config {
                position: 0,
                ..Config::default()
            },
            input.clone(),
        )
        .unwrap();
        let mut b = World::new(Config::default(), input).unwrap();
        let unsupported_pose = a.step(true).unwrap();
        let corrected = b.step(true).unwrap();
        assert!(corrected.after.max < unsupported_pose.after.max);
        assert!(corrected.correction_potential > 0.0);
        assert_eq!(a.bodies[1].velocity, b.bodies[1].velocity);
        assert_eq!(a.bodies[1].omega, b.bodies[1].omega);
    }

    #[test]
    fn floor_slide_matches_coulomb_deceleration_and_kinematic_floor_adds_work() {
        let cfg = Config {
            velocity: 16,
            ..Config::default()
        };
        let mut cube = rect(1, BodyKind::Dynamic, 0.499, 0.5, 0.5, 0.5);
        cube.velocity.x = 4.0;
        let mut world = World::new(cfg, vec![ground(BodyKind::Static), cube]).unwrap();
        let initial_energy = cube.energy();
        let mut latest = Report::default();
        for _ in 0..12 {
            latest = world.step(true).unwrap();
        }
        assert!((world.bodies[1].velocity.x - (4.0 - 0.5 * 9.81 * 0.2)).abs() < 0.02);
        assert!(latest.kinetic < initial_energy);
        assert_eq!(latest.residuals[16].cone, 0.0);

        let mut moving = ground(BodyKind::Kinematic);
        moving.velocity.x = 0.8;
        cube.velocity.x = 0.0;
        let mut world = World::new(cfg, vec![moving, cube]).unwrap();
        let mut work = 0.0;
        for _ in 0..20 {
            work += world.step(true).unwrap().prescribed_work;
        }
        near(world.bodies[0].velocity.x, 0.8);
        near(world.bodies[0].pose.center.x, 0.8 * 20.0 / 60.0);
        assert!(work > 0.0);
        assert!(world.bodies[1].velocity.x > 0.7);
    }

    #[test]
    fn incline_sticks_below_friction_threshold_and_slides_above_it() {
        let measure = |mu| {
            let angle = 0.3_f64.atan();
            let mut slope = ground(BodyKind::Static);
            slope.material.friction = mu;
            slope.pose.angle = angle;
            let mut cube = rect(1, BodyKind::Dynamic, 0.0, 0.5, 0.5, mu);
            cube.pose.angle = angle;
            cube.pose.center = slope.pose.center + slope.pose.rotate(Vec2::Y) * 0.999;
            let mut w = World::new(
                Config {
                    velocity: 16,
                    ..Config::default()
                },
                vec![slope, cube],
            )
            .unwrap();
            for _ in 0..30 {
                w.step(true).unwrap();
            }
            w.bodies[1].velocity.dot(slope.pose.rotate(Vec2::X))
        };
        assert!(measure(0.6).abs() < 0.02);
        let predicted = -(9.81 / 2.0) * (0.3 - 0.1) / 1.09_f64.sqrt();
        assert!((measure(0.1) - predicted).abs() < 0.03);
    }
}
