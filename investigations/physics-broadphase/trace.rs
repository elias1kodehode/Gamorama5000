use std::f64::consts::TAU;
use std::mem::size_of;

use crate::contract::{
    BodyId, BodyKind, Change, ColliderId, Deadline, Error, MAX_DENSE, MAX_LIVE, MAX_OPERATIONS,
    MAX_TICKS, Policy, Proxy,
};
use crate::math::Vec2;
use crate::shapes::{Box2, Circle, MAX_CENTER, Shape};
use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    SparseStill,
    SparseMoving,
    Clusters,
    Mixed,
    StaticHeavy,
    Coherent,
    Teleports,
    ChurnStable,
    ChurnPulse,
    Horizontal,
    Vertical,
    Boundaries,
    Dense,
    Realistic,
    LongChurn,
    Extremes,
    Crowded,
    AxisTransition,
}

impl Family {
    pub const ALL: [Self; 18] = [
        Self::SparseStill,
        Self::SparseMoving,
        Self::Clusters,
        Self::Mixed,
        Self::StaticHeavy,
        Self::Coherent,
        Self::Teleports,
        Self::ChurnStable,
        Self::ChurnPulse,
        Self::Horizontal,
        Self::Vertical,
        Self::Boundaries,
        Self::Dense,
        Self::Realistic,
        Self::LongChurn,
        Self::Extremes,
        Self::Crowded,
        Self::AxisTransition,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SparseStill => "sparse-still",
            Self::SparseMoving => "sparse-moving",
            Self::Clusters => "clusters",
            Self::Mixed => "mixed",
            Self::StaticHeavy => "static-heavy",
            Self::Coherent => "coherent",
            Self::Teleports => "teleports",
            Self::ChurnStable => "churn-stable",
            Self::ChurnPulse => "churn-pulse",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::Boundaries => "boundaries",
            Self::Dense => "dense",
            Self::Realistic => "realistic",
            Self::LongChurn => "long-churn",
            Self::Extremes => "extremes",
            Self::Crowded => "crowded",
            Self::AxisTransition => "axis-transition",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Fixed,
    Expanding,
}

impl Density {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Expanding => "expanding",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Recipe {
    pub family: Family,
    pub count: usize,
    pub ticks: usize,
    pub seed: u64,
    pub density: Density,
}

impl Recipe {
    pub fn validate(self) -> Result<(), Error> {
        if self.count > MAX_LIVE || self.family == Family::Dense && self.count > MAX_DENSE {
            return Err(Error::Limit("recipe population"));
        }
        if (self.family == Family::Extremes && self.count > 256)
            || (self.family == Family::Crowded && self.count > 1024)
        {
            return Err(Error::Limit("supplemental population"));
        }
        if !(1..=MAX_TICKS).contains(&self.ticks) {
            return Err(Error::BadConfig("ticks must be between 1 and 120"));
        }
        Ok(())
    }

    fn world_half(self) -> f64 {
        let scale = match self.density {
            Density::Fixed => 1000,
            Density::Expanding => self.count.max(1),
        };
        (scale as f64).sqrt() * 4.0
    }

    pub fn nominal_span(self) -> Vec2 {
        let width = self.world_half() * 2.0;
        match self.family {
            Family::Horizontal => Vec2::new(3.0 * self.count as f64 + 2.0, 2.0),
            Family::Vertical => Vec2::new(2.0, 3.0 * self.count as f64 + 2.0),
            Family::AxisTransition => {
                Vec2::new(3.0 * self.count as f64 + 2.0, 3.0 * self.count as f64 + 2.0)
            }
            Family::Boundaries => Vec2::new(2.0 * MAX_CENTER, 2.0 * MAX_CENTER),
            Family::Dense => Vec2::new(0.2, 0.2),
            Family::Crowded => Vec2::new(56.2, 28.2),
            _ => Vec2::new(width, width),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Tick {
    pub ops: Vec<Change>,
    pub groups: [usize; 4],
    pub live: usize,
    pub digest: u64,
}

#[derive(Debug, PartialEq)]
pub struct Trace {
    pub initial: Vec<Proxy>,
    pub initial_digest: u64,
    pub ticks: Vec<Tick>,
    pub operations: usize,
}

impl Trace {
    pub fn reserved_bytes(&self) -> usize {
        self.initial.capacity() * size_of::<Proxy>()
            + self.ticks.capacity() * size_of::<Tick>()
            + self
                .ticks
                .iter()
                .map(|tick| tick.ops.capacity() * size_of::<Change>())
                .sum::<usize>()
    }

    pub fn generate(recipe: Recipe, deadline: &Deadline) -> Result<Self, Error> {
        recipe.validate()?;
        let mut builder = Builder {
            recipe,
            rng: Rng(recipe.seed),
            state: State::default(),
            objects: std::iter::repeat_with(|| None).take(recipe.count).collect(),
            operations: 0,
        };
        let mut initial = Vec::with_capacity(recipe.count);
        for index in 0..recipe.count {
            if index % 1024 == 0 {
                deadline.check()?;
            }
            initial.push(builder.spawn(index)?);
        }
        let initial_digest = builder.state.digest();
        let mut ticks = Vec::with_capacity(recipe.ticks);
        for tick in 1..=recipe.ticks {
            deadline.check()?;
            ticks.push(builder.tick(tick)?);
        }
        Ok(Self {
            initial,
            initial_digest,
            ticks,
            operations: builder.operations,
        })
    }
}

struct Object {
    id: ColliderId,
    policy: Policy,
    center: Vec2,
    anchor: Vec2,
    half: Vec2,
    angle: f64,
    round: bool,
}

impl Object {
    fn shape(&self) -> Result<Shape, Error> {
        Ok(if self.round {
            Shape::Circle(Circle::new(self.center, self.half.x)?)
        } else {
            Shape::Box(Box2::new(self.center, self.half, self.angle)?)
        })
    }
}

struct Builder {
    recipe: Recipe,
    rng: Rng,
    state: State,
    objects: Vec<Option<Object>>,
    operations: usize,
}

impl Builder {
    fn spawn(&mut self, index: usize) -> Result<Proxy, Error> {
        let family = self.recipe.family;
        let half = self.recipe.world_half();
        let mut center = self.rng.point(half);
        let mut size = Vec2::new(self.rng.range(0.45, 0.85), self.rng.range(0.45, 0.85));
        let mut round = index.is_multiple_of(2);
        let mut angle = self.rng.range(-3.0, 3.0);
        match family {
            Family::Clusters => {
                let group = index % 8;
                let signed_x = (group % 4) as f64 - 1.5;
                let signed_y = (group / 4) as f64 - 0.5;
                center = Vec2::new(signed_x * half * 0.48, signed_y * half)
                    + self.rng.point(half * 0.075);
            }
            Family::Mixed => {
                let (low, high) = match index % 64 {
                    0 => (24.0, 55.0),
                    1..=15 => (1.0, 3.0),
                    _ => (0.12, 0.35),
                };
                size = Vec2::new(self.rng.range(low, high), self.rng.range(low, high));
            }
            Family::Horizontal | Family::Vertical | Family::AxisTransition => {
                let lane = 3.0 * (index as f64 - (self.recipe.count as f64 - 1.0) * 0.5);
                center = if family != Family::Vertical {
                    Vec2::new(lane, 0.0)
                } else {
                    Vec2::new(0.0, lane)
                };
            }
            Family::Boundaries => {
                let row = 6.0 * (index / 6) as f64;
                let step = index % 6;
                center = match step {
                    0 => Vec2::new(-2.0_f64.next_up(), -row),
                    1 => Vec2::new(-1.0, -row),
                    2 => Vec2::new(-32.5, -row),
                    3 => Vec2::new(-31.5, -row),
                    4 => Vec2::new(-MAX_CENTER, MAX_CENTER - row),
                    _ => Vec2::new(-MAX_CENTER + 2.0_f64.powi(-11), MAX_CENTER - row),
                };
                let radius = if step < 4 { 0.5 } else { 2.0_f64.powi(-12) };
                size = Vec2::new(radius, radius);
                round = true;
                angle = 0.0;
            }
            Family::Dense => center = self.rng.point(0.1),
            Family::Extremes => {
                if index < 2 {
                    center = Vec2::ZERO;
                    size = Vec2::new(1e4, if round { 1e4 } else { 1e-4 });
                    angle = 0.0;
                } else {
                    let radius = self.rng.range(1e-4, 1e-3);
                    size = Vec2::new(radius, radius);
                }
            }
            Family::Crowded => {
                let group = index / 32;
                center = Vec2::new((group % 8) as f64 * 8.0, (group / 8) as f64 * 8.0)
                    + self.rng.point(0.1);
            }
            _ => {}
        }

        let body_index = if !matches!(
            family,
            Family::Dense | Family::Boundaries | Family::Extremes
        ) && index % 97 == 1
        {
            index - 1
        } else {
            index
        };
        let kind = match family {
            Family::StaticHeavy => match body_index % 20 {
                0 => BodyKind::Dynamic,
                1 => BodyKind::Kinematic,
                _ => BodyKind::Static,
            },
            Family::Dense | Family::Boundaries => BodyKind::Dynamic,
            Family::Extremes if index < 2 => BodyKind::Dynamic,
            _ => match body_index % 20 {
                0..=2 => BodyKind::Static,
                3..=4 => BodyKind::Kinematic,
                _ => BodyKind::Dynamic,
            },
        };
        let category = 1 << (index % 3);
        let unfiltered = matches!(family, Family::Dense | Family::Boundaries);
        let policy = Policy {
            kind,
            category,
            mask: if !unfiltered && index.is_multiple_of(11) {
                category
            } else {
                7
            },
            sensor: !unfiltered && index.is_multiple_of(17),
        };
        let mut object = Object {
            id: ColliderId {
                slot: 0,
                generation: 0,
            },
            policy,
            center,
            anchor: center,
            half: size,
            angle,
            round,
        };
        let proxy = self
            .state
            .spawn(BodyId(body_index as u32), policy, object.shape()?)?;
        object.id = proxy.id;
        self.objects[index] = Some(object);
        Ok(proxy)
    }

    fn tick(&mut self, tick: usize) -> Result<Tick, Error> {
        let family = self.recipe.family;
        let n = self.objects.len();
        let mut ops = Vec::new();
        let mut groups = [0; 4];
        if n > 0 && !tick.is_multiple_of(8) {
            let turnover = if family == Family::ChurnStable {
                (n / 32).max(1)
            } else {
                0
            };
            let pulse = if matches!(family, Family::ChurnPulse | Family::LongChurn) {
                (n / 4).max(1)
            } else {
                0
            };
            let removal = if tick % 8 == 2 {
                turnover.max(pulse)
            } else {
                turnover
            };
            let insertion = if tick % 8 == 5 {
                turnover.max(pulse)
            } else {
                turnover
            };
            let slot = |offset| {
                if turnover > 0 {
                    (tick * 17 + offset) % n
                } else {
                    offset
                }
            };
            for offset in 0..removal {
                self.reserve_op()?;
                let object = self.objects[slot(offset)]
                    .take()
                    .expect("scheduled removal is live");
                let change = Change::Remove(object.id);
                self.state.apply(change)?;
                ops.push(change);
                groups[0] += 1;
            }
            for offset in 0..insertion {
                self.reserve_op()?;
                ops.push(Change::Insert(self.spawn(slot(offset))?));
                groups[1] += 1;
            }
            let half = self.recipe.world_half();
            for (index, object) in self.objects.iter_mut().enumerate() {
                let Some(object) = object else { continue };
                if advance(family, object, index, tick, half, &mut self.rng) {
                    take_op(&mut self.operations)?;
                    let change = Change::Bounds(object.id, object.shape()?.aabb());
                    self.state.apply(change)?;
                    ops.push(change);
                    groups[2] += 1;
                }
            }
            if tick % 4 == 3 && is_moving(family) {
                for (index, object) in self.objects.iter_mut().enumerate() {
                    let Some(object) = object else { continue };
                    if index % 37 == tick % 37 {
                        take_op(&mut self.operations)?;
                        object.policy.sensor = !object.policy.sensor;
                        object.policy.mask ^= 1;
                        if index % 97 >= 2
                            && !matches!(family, Family::StaticHeavy | Family::Realistic)
                            && index % 3 == 0
                        {
                            object.policy.kind = if object.policy.kind == BodyKind::Dynamic {
                                BodyKind::Kinematic
                            } else {
                                BodyKind::Dynamic
                            };
                        }
                        let change = Change::Policy(object.id, object.policy);
                        self.state.apply(change)?;
                        ops.push(change);
                        groups[3] += 1;
                    }
                }
            }
        }
        Ok(Tick {
            ops,
            groups,
            live: self.state.len(),
            digest: self.state.digest(),
        })
    }

    fn reserve_op(&mut self) -> Result<(), Error> {
        take_op(&mut self.operations)
    }
}

pub fn take_op(count: &mut usize) -> Result<(), Error> {
    if *count >= MAX_OPERATIONS {
        return Err(Error::Limit("trace operations"));
    }
    *count += 1;
    Ok(())
}

fn is_moving(family: Family) -> bool {
    !matches!(
        family,
        Family::SparseStill
            | Family::Horizontal
            | Family::Vertical
            | Family::Boundaries
            | Family::Dense
            | Family::Extremes
            | Family::Crowded
    )
}

fn advance(
    family: Family,
    object: &mut Object,
    index: usize,
    tick: usize,
    half: f64,
    rng: &mut Rng,
) -> bool {
    if !is_moving(family)
        || matches!(family, Family::StaticHeavy | Family::Realistic)
            && object.policy.kind == BodyKind::Static
    {
        return false;
    }
    if family == Family::AxisTransition {
        let phase = (tick % 16) as i32;
        let t = f64::from((phase.min(16 - phase) - 4).clamp(0, 4)) * 0.25;
        let target = Vec2::new(object.anchor.x * (1.0 - t), object.anchor.x * t);
        if target == object.center {
            return false;
        }
        object.center = target;
    } else if family == Family::Clusters && index.is_multiple_of(31) {
        let travel = (tick % 8).min(8 - tick % 8) as f64 * 0.5;
        object.center = object.anchor * (1.0 - travel);
    } else if family == Family::Teleports && tick % 4 == 2 && (index + tick).is_multiple_of(7) {
        object.center = rng.point(half);
    } else if tick % 4 == 1 || (index + tick).is_multiple_of(4) {
        let speed = if matches!(family, Family::Coherent | Family::Realistic) {
            0.013
        } else {
            0.06
        };
        let step = Vec2::new(
            (index % 3) as f64 - 1.0,
            if index.is_multiple_of(2) { 0.35 } else { -0.35 },
        ) * speed;
        object.center = object.center + step;
        object.center.x = object.center.x.clamp(-half, half);
        object.center.y = object.center.y.clamp(-half, half);
    } else {
        return false;
    }
    if !object.round {
        object.angle = (object.angle + 0.008) % TAU;
    }
    true
}

struct Rng(u64);

impl Rng {
    fn range(&mut self, low: f64, high: f64) -> f64 {
        // SplitMix64. A fraction derived from the upper 53 bits maps to [0, 1).
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let u = ((bits ^ (bits >> 31)) >> 11) as f64 / (1_u64 << 53) as f64;
        (high - low).mul_add(u, low)
    }

    fn point(&mut self, half: f64) -> Vec2 {
        Vec2::new(self.range(-half, half), self.range(-half, half))
    }
}
