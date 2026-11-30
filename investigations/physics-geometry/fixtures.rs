use crate::math::Vec2;
use crate::shapes::{Box2, Circle, Shape};

pub const SEED: u64 = 0x78c1_457a_e29d_301f;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Circle(f64),
    Box { half: Vec2, angle: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub center: Vec2,
    pub kind: Kind,
}

impl Spec {
    pub fn shape(self) -> Shape {
        match self.kind {
            Kind::Circle(radius) => Shape::Circle(Circle::new(self.center, radius).unwrap()),
            Kind::Box { half, angle } => Shape::Box(Box2::new(self.center, half, angle).unwrap()),
        }
    }

    pub fn size(self) -> f64 {
        match self.kind {
            Kind::Circle(radius) => radius,
            Kind::Box { half, .. } => half.max_abs(),
        }
    }

    pub fn shifted(self, offset: Vec2) -> Self {
        Self {
            center: self.center + offset,
            ..self
        }
    }

    pub fn rotated(self, angle: f64) -> Self {
        let kind = match self.kind {
            Kind::Box { half, angle: old } => Kind::Box {
                half,
                angle: (old + angle) % std::f64::consts::TAU,
            },
            circle => circle,
        };
        Self {
            center: rotate(self.center, angle),
            kind,
        }
    }
}

pub fn rotate(p: Vec2, angle: f64) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(p.x * c - p.y * s, p.x * s + p.y * c)
}

#[derive(Clone, Copy, Debug)]
pub struct Pair(pub Spec, pub Spec);

pub const COMBINATIONS: [&str; 4] = ["circle-circle", "circle-box", "box-circle", "box-box"];
pub const DISTRIBUTIONS: [&str; 10] = [
    "separated",
    "overlapping",
    "exact-axis-touch",
    "near-boundary",
    "contained",
    "near-parallel",
    "aspect-ratio",
    "size-ratio",
    "coordinate-scales",
    "coherent",
];
pub const PER_DISTRIBUTION: usize = 2500;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    // SplitMix64. Draw the upper 53 bits to form a uniform f64 fraction.
    pub fn sample(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / ((1_u64 << 53) as f64)
    }

    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        (high - low).mul_add(self.sample(), low)
    }
}

pub fn pair(combo: usize, distribution: usize, index: usize, rng: &mut Rng) -> Pair {
    let mut center = Vec2::new(rng.range(-4.0, 4.0), rng.range(-4.0, 4.0));
    let mut offset = Vec2::new(rng.range(-2.0, 2.0), rng.range(-2.0, 2.0));
    let mut a = Vec2::new(rng.range(0.5, 3.0), rng.range(0.5, 3.0));
    let mut b = Vec2::new(rng.range(0.5, 3.0), rng.range(0.5, 3.0));
    let mut angles = [rng.range(-3.0, 3.0), rng.range(-3.0, 3.0)];

    match distribution {
        0 => offset = Vec2::new(rng.range(10.0, 20.0), rng.range(-2.0, 2.0)),
        1 => offset = offset * 0.5,
        2 => {
            // Dyadic sizes, centers and axis-aligned offsets preserve exact tangency.
            center = Vec2::new((center.x * 4.0).round(), (center.y * 4.0).round()) * 0.25;
            a = Vec2::new((a.x * 4.0).round(), (a.y * 4.0).round()) * 0.25;
            b = Vec2::new((b.x * 4.0).round(), (b.y * 4.0).round()) * 0.25;
            angles = [0.0; 2];
            offset = Vec2::new(a.x + b.x, 0.0);
            if index % 2 == 1 {
                offset = -offset;
            }
        }
        3 => {
            // Same rotated face along +local X, with a signed perturbation of
            // 2^-40, around 1 ULP, or zero, sampled at ordinary and large origins.
            angles[1] = angles[0];
            let gap = match index % 5 {
                0 => -2.0_f64.powi(-40),
                1 => -f64::EPSILON,
                2 => 0.0,
                3 => f64::EPSILON,
                _ => 2.0_f64.powi(-40),
            };
            offset = rotate(Vec2::new(a.x + b.x + gap, 0.0), angles[0]);
            if index % 2 == 1 {
                center = center * 1e5;
            }
        }
        4 => {
            a = a * 100.0;
            offset = offset * 0.1;
        }
        5 => angles[1] = angles[0] + rng.range(-1e-9, 1e-9),
        6 => {
            a.y = rng.range(0.0001, 0.002);
            b.y = rng.range(0.0001, 0.002);
            a.x *= 100.0;
            offset = rotate(
                Vec2::new(rng.range(-a.x, a.x), rng.range(-2.0, 2.0)),
                angles[0],
            );
        }
        7 => {
            a = a * 1000.0;
            b = b * 0.0002;
            offset = rotate(Vec2::new(a.x + rng.range(-0.001, 0.001), 0.0), angles[0]);
        }
        8 => {
            let scale = [0.0002, 1.0, 1000.0][index % 3];
            a = a * scale;
            b = b * scale;
            offset = offset * scale;
            center = center * [1.0, 1e3, 1e5][(index / 3) % 3];
        }
        9 => {
            // 50 samples per trace, then repeat without evolving mutable state.
            let time = (index % 50) as f64 / 49.0;
            center = Vec2::ZERO;
            angles = [0.0; 2];
            a = Vec2::new(2.0, 2.0);
            b = Vec2::new(1.0, 1.0);
            offset = Vec2::new(2.5, time * 4.0 - 2.0);
        }
        _ => unreachable!(),
    }

    let make = |is_box, center, half: Vec2, angle| Spec {
        center,
        kind: if is_box {
            Kind::Box { half, angle }
        } else {
            Kind::Circle(half.x)
        },
    };
    Pair(
        make(combo >= 2, center, a, angles[0]),
        make(combo % 2 == 1, center + offset, b, angles[1]),
    )
}
