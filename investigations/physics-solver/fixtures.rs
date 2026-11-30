use crate::Error;
use crate::body::{Body, Material, Pose, ShapeSpec};
use crate::contract::{BodyKind, ColliderId};
use crate::math::Vec2;
use crate::world::{Command, World};

pub const NAMES: &[&str] = &[
    "circle-floor",
    "flat-box",
    "rotated-box",
    "slide",
    "incline-stick",
    "incline-slip",
    "bounce",
    "stack2",
    "stack5",
    "stack10",
    "stack20",
    "pyramid",
    "heavy-on-light",
    "light-on-heavy",
    "ratio10",
    "ratio100",
    "ratio500k",
    "platform",
    "churn",
    "features",
    "overlap-circles",
    "overlap-boxes",
    "network",
    "tunnel",
    "tiny",
    "large",
    "thin",
    "near-center",
    "large-coordinate",
    "mixed-holdout",
    "stagger-holdout",
];

const BOX: ShapeSpec = ShapeSpec::Box {
    half_x: 0.5,
    half_y: 0.5,
};
const BALL: ShapeSpec = ShapeSpec::Circle(0.5);

pub struct Fixture {
    pub bodies: Vec<Body>,
    pub scale: f64,
    pub layer_height: Option<f64>,
    pub gravity: Vec2,
}

fn body(slot: u32, kind: BodyKind, pose: Pose, shape: ShapeSpec, mass: f64) -> Result<Body, Error> {
    Body::new(
        ColliderId {
            slot,
            generation: 1,
        },
        kind,
        pose,
        shape,
        mass,
        Material::DEFAULT,
    )
}

fn ground(half_x: f64, kind: BodyKind) -> Result<Body, Error> {
    body(
        0,
        kind,
        Pose::at(0.0, -0.5),
        ShapeSpec::Box {
            half_x,
            half_y: 0.5,
        },
        1.0,
    )
}

fn dynamic(slot: u32, x: f64, y: f64, shape: ShapeSpec, mass: f64) -> Result<Body, Error> {
    body(slot, BodyKind::Dynamic, Pose::at(x, y), shape, mass)
}

fn sample(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (f64::from((*seed >> 32) as u32) / f64::from(u32::MAX)) * 2.0 - 1.0
}

pub fn make(name: &str, mut seed: u64) -> Result<Fixture, Error> {
    let mut bodies = vec![ground(24.0, BodyKind::Static)?];
    let mut layer_height = None;
    let mut scale = 1.0;
    let mut gravity = Vec2::new(0.0, -9.81);
    match name {
        "circle-floor" => bodies.push(dynamic(1, 0.0, 0.499, BALL, 1.0)?),
        "flat-box" => bodies.push(dynamic(1, 0.0, 0.499, BOX, 1.0)?),
        "rotated-box" => {
            let mut rotated = dynamic(1, 0.0, 1.25, BOX, 1.0)?;
            rotated.pose.angle = 0.53;
            bodies.push(rotated);
        }
        "slide" => {
            let mut sliding = dynamic(1, 0.0, 0.499, BOX, 1.0)?;
            bodies[0].material.friction = 0.5;
            sliding.material.friction = 0.5;
            sliding.velocity.x = 4.0;
            bodies.push(sliding);
        }
        "incline-stick" | "incline-slip" => {
            let angle = 0.3_f64.atan();
            let surface = if name == "incline-stick" { 0.6 } else { 0.1 };
            bodies[0].pose.angle = angle;
            bodies[0].material.friction = surface;
            let mut b = dynamic(1, 0.0, 0.0, BOX, 1.0)?;
            b.pose.center = bodies[0].pose.center + bodies[0].pose.rotate(Vec2::Y) * 0.999;
            b.pose.angle = angle;
            b.material.friction = surface;
            bodies.push(b);
        }
        "bounce" => {
            let mut b = dynamic(1, 0.0, 3.0, BALL, 1.0)?;
            b.material.restitution = 0.8;
            bodies.push(b);
        }
        "stack2" | "stack5" | "stack10" | "stack20" | "heavy-on-light" | "light-on-heavy"
        | "ratio10" | "ratio100" | "ratio500k" | "stagger-holdout" => {
            let layers = match name {
                "stack5" => 5,
                "stack10" => 10,
                "stack20" => 20,
                "stagger-holdout" => 12,
                _ => 2,
            };
            layer_height = Some(1.0);
            for i in 0..layers {
                let mass = match name {
                    "heavy-on-light" if i == 1 => 10.0,
                    "ratio10" if i == 0 => 0.1,
                    "light-on-heavy" if i == 0 => 10.0,
                    "ratio100" if i == 1 => 100.0,
                    "ratio500k" if i == 0 => 0.02,
                    "ratio500k" => 10_000.0,
                    _ => 1.0,
                };
                let mut x = 0.0;
                if name == "stagger-holdout" {
                    x = if i % 2 == 0 { 0.07 } else { -0.07 };
                    x += sample(&mut seed) * 0.012;
                }
                let mut b = dynamic(i + 1, x, 0.499 + f64::from(i) * 0.999, BOX, mass)?;
                if name == "stagger-holdout" {
                    b.pose.angle = sample(&mut seed) * 0.01;
                }
                bodies.push(b);
            }
        }
        "pyramid" => {
            for level in 0..4 {
                for i in 0..(4 - level) {
                    let x = f64::from(i) * 1.005 - 0.5025 * f64::from(3 - level);
                    bodies.push(dynamic(
                        bodies.len() as u32,
                        x,
                        0.499 + f64::from(level) * 0.999,
                        BOX,
                        1.0,
                    )?);
                }
            }
        }
        "platform" => {
            bodies[0].kind = BodyKind::Kinematic;
            bodies[0].velocity.x = 0.7;
            bodies.push(dynamic(1, 0.0, 0.499, BOX, 1.0)?);
        }
        "churn" => bodies.push(dynamic(1, -1.0, 0.499, BALL, 1.0)?),
        "features" => {
            let mut b = dynamic(1, 0.0, 1.0, BOX, 1.0)?;
            b.pose.angle = 0.31;
            b.velocity.x = 1.0;
            b.omega = 2.4;
            bodies.push(b);
        }
        "overlap-circles" => {
            bodies.push(dynamic(1, -0.12, 0.3, BALL, 1.0)?);
            bodies.push(dynamic(2, 0.22, 0.47, BALL, 1.0)?);
        }
        "overlap-boxes" => {
            bodies.push(dynamic(1, -0.1, 0.38, BOX, 1.0)?);
            let mut b = dynamic(2, 0.42, 0.65, BOX, 1.0)?;
            b.pose.angle = 0.35;
            bodies.push(b);
        }
        "network" | "mixed-holdout" => {
            let mixed = name == "mixed-holdout";
            let side = if mixed { 5 } else { 6 };
            for y in 0..side {
                for x in 0..side {
                    let rectangle = mixed && (x + y) % 2 == 0;
                    let shape = if rectangle {
                        BOX
                    } else {
                        ShapeSpec::Circle(0.46)
                    };
                    let position = 0.85 * (f64::from(x) - f64::from(side - 1) / 2.0);
                    let mut b = dynamic(
                        bodies.len() as u32,
                        position,
                        0.448 + 0.85 * f64::from(y),
                        shape,
                        if mixed { 0.6 + 0.3 * f64::from(x) } else { 1.0 },
                    )?;
                    if mixed {
                        b.pose.center.x += sample(&mut seed) * 0.055;
                        b.velocity.x = sample(&mut seed) * 0.2;
                        if rectangle {
                            b.pose.angle = sample(&mut seed) * 0.12;
                        }
                    }
                    bodies.push(b);
                }
            }
        }
        "tunnel" => {
            gravity = Vec2::ZERO;
            let mut b = dynamic(1, 0.0, 1.5, BALL, 1.0)?;
            b.velocity.y = -180.0;
            bodies.push(b);
        }
        "tiny" => {
            scale = 0.01;
            bodies.push(dynamic(1, 0.0, 0.0049, ShapeSpec::Circle(0.005), 0.01)?);
        }
        "large" => {
            scale = 40.0;
            bodies[0] = ground(100.0, BodyKind::Static)?;
            bodies.push(dynamic(1, 0.0, 39.999, ShapeSpec::Circle(40.0), 10_000.0)?);
        }
        "thin" => {
            bodies.push(dynamic(
                1,
                0.0,
                0.00595,
                ShapeSpec::Box {
                    half_x: 5.0,
                    half_y: 0.006,
                },
                0.02,
            )?);
        }
        "near-center" => {
            gravity = Vec2::ZERO;
            bodies.clear();
            bodies.push(dynamic(1, 0.0, 0.0, BALL, 1.0)?);
            bodies.push(dynamic(2, 1e-7, 0.0, BALL, 1.0)?);
        }
        "large-coordinate" => {
            bodies.push(dynamic(1, 0.0, 0.499, BOX, 1.0)?);
            for b in &mut bodies {
                b.pose.center = b.pose.center + Vec2::new(90_000.0, -90_000.0);
            }
        }
        _ => return Err(Error::Invalid("fixture")),
    }
    Ok(Fixture {
        bodies,
        scale,
        layer_height,
        gravity,
    })
}

pub fn commands(name: &str, tick: usize, hz: usize, world: &mut World) -> Result<(), Error> {
    if name == "churn" {
        let generation = u32::try_from(tick / hz + 1).map_err(|_| Error::Limit("generation"))?;
        let id = ColliderId {
            slot: 2,
            generation,
        };
        match tick % hz {
            1 => {
                let mut b = dynamic(id.slot, 1.0, 0.49, BALL, 1.0)?;
                b.id = id;
                world.command(Command::Add(b))?;
            }
            t if t == hz / 2 => {
                let old = world
                    .bodies
                    .iter()
                    .find(|body| body.id == id)
                    .ok_or(Error::Invalid("missing churn collider"))?;
                let body = Body::new(
                    id,
                    old.kind,
                    old.pose,
                    ShapeSpec::Circle(0.505),
                    1.3,
                    old.material,
                )?;
                world.command(Command::Replace(body))?;
            }
            t if t == hz * 2 / 3 => world.command(Command::Remove(id))?,
            _ => {}
        }
        if tick > 0 && tick.is_multiple_of(3 * hz) {
            let id = ColliderId {
                slot: 1,
                generation: 1,
            };
            world.command(Command::Teleport(id, Pose::at(-1.0, 0.499)))?;
        }
    }
    Ok(())
}
