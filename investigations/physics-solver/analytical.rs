use std::io::Write;

use crate::Error;
use crate::body::{Body, Material, Pose, ShapeSpec};
use crate::contract::{BodyKind, ColliderId};
use crate::math::Vec2;
use crate::response::{apply, inverse_effective_mass, relative};
use crate::solver::{Input, Preparation, geometry, residual, solve};

fn new(
    slot: u32,
    x: f64,
    y: f64,
    kind: BodyKind,
    mass: f64,
    shape: ShapeSpec,
) -> Result<Body, Error> {
    Body::new(
        ColliderId {
            slot,
            generation: 1,
        },
        kind,
        Pose::at(x, y),
        shape,
        mass,
        Material::DEFAULT,
    )
}

fn measure(
    out: &mut impl Write,
    case: &str,
    metric: &str,
    units: &str,
    observed: f64,
    expected: f64,
) -> Result<(), Error> {
    let tol = 2e-10 * expected.abs().max(1.0);
    let ok = observed.is_finite() && (observed - expected).abs() <= tol;
    writeln!(
        out,
        "analytical,{case},{metric},{units},{observed},{expected},{tol},{}",
        u8::from(ok)
    )?;
    if !ok {
        return Err(Error::Numerical("analytical tolerance"));
    }
    Ok(())
}

fn solve_pair(bodies: &mut [Body; 2]) -> Result<Preparation, Error> {
    let [a, b] = *bodies;
    let m = geometry(&a, &b)?.ok_or(Error::Invalid("analytical contact"))?;
    let mut prep = Preparation::default();
    prep.order(&[Input::new(a.id, b.id, m)], false, false)?;
    prep.resolve(bodies)?;
    prep.prepare(bodies)?;
    solve(&mut prep.rows, bodies, 1)?;
    Ok(prep)
}

pub fn run(out: &mut impl Write) -> Result<(), Error> {
    let disk = ShapeSpec::Circle(0.5);
    writeln!(
        out,
        "analytical_columns,case,metric,unit,observed,expected,tolerance,pass"
    )?;
    for mass in [1.0, 3.0] {
        for e in [0.0, 0.5, 1.0] {
            let label = format!("head-on-m{mass}-e{e}");
            let mut a = new(0, -0.5, 0.0, BodyKind::Dynamic, 1.0, disk)?;
            let mut b = new(1, 0.5, 0.0, BodyKind::Dynamic, mass, disk)?;
            a.velocity.x = 2.0;
            b.velocity.x = -1.0;
            a.material.restitution = e;
            let initial_energy = a.energy() + b.energy();
            let mut bodies = [a, b];
            solve_pair(&mut bodies)?;
            let [a, b] = bodies;
            let u = (2.0 - mass) / (1.0 + mass);
            let reduced = mass / (1.0 + mass);
            for (metric, unit, observed, expected) in [
                ("v_a", "m/s", a.velocity.x, u - reduced * 3.0 * e),
                ("v_b", "m/s", b.velocity.x, u + 3.0 * e / (1.0 + mass)),
                (
                    "normal_relative",
                    "m/s",
                    b.velocity.x - a.velocity.x,
                    3.0 * e,
                ),
                (
                    "momentum",
                    "kg*m/s",
                    a.velocity.x + mass * b.velocity.x,
                    2.0 - mass,
                ),
                (
                    "energy_loss",
                    "J",
                    initial_energy - a.energy() - b.energy(),
                    0.5 * reduced * 9.0 * (1.0 - e * e),
                ),
                ("spin", "rad/s", a.omega.abs() + b.omega.abs(), 0.0),
            ] {
                measure(out, &label, metric, unit, observed, expected)?;
            }
        }
    }
    let floor = ShapeSpec::Box {
        half_x: 4.0,
        half_y: 0.5,
    };
    let mut a = new(0, 0.0, -0.5, BodyKind::Static, 1.0, floor)?;
    let mut b = new(1, 0.0, 0.5, BodyKind::Dynamic, 1.0, disk)?;
    a.material.friction = 0.5;
    b.material.friction = 0.5;
    b.velocity = Vec2::new(5.0, -2.0);
    let mut bodies = [a, b];
    let prep = solve_pair(&mut bodies)?;
    for (metric, unit, observed, expected) in [
        ("normal", "kg*m/s", prep.rows[0].impulse.normal, 2.0),
        ("tangent", "kg*m/s", prep.rows[0].impulse.tangent, 1.0),
        ("v_x", "m/s", bodies[1].velocity.x, 4.0),
        ("spin", "rad/s", bodies[1].omega, -4.0),
        (
            "cone_violation",
            "kg*m/s",
            residual(&prep.rows, &bodies).cone,
            0.0,
        ),
        ("kinetic_after", "J", bodies[1].energy(), 9.0),
    ] {
        measure(out, "glancing-friction", metric, unit, observed, expected)?;
    }

    b.material.restitution = 1.0;
    b.material.friction = 0.0;
    b.velocity.x = 0.0;
    for incoming in [-2.0, 0.0, 0.99, 1.0, 1.01] {
        b.velocity.y = -incoming;
        let mut bodies = [a, b];
        solve_pair(&mut bodies)?;
        let expected = if incoming <= 0.0 {
            -incoming
        } else if incoming <= 1.0 {
            0.0
        } else {
            incoming
        };
        measure(
            out,
            &format!("wall-{incoming}"),
            "v_y",
            "m/s",
            bodies[1].velocity.y,
            expected,
        )?;
    }

    let mut a = new(0, -0.5, 0.0, BodyKind::Dynamic, 2.0, disk)?;
    let mut b = new(1, 0.5, 0.0, BodyKind::Dynamic, 1.0, disk)?;
    a.velocity = Vec2::new(3.0, 1.5);
    let arms = [Vec2::new(0.5, 0.25), Vec2::new(-0.5, 0.25)];
    let k = inverse_effective_mass(&a, &b, arms, Vec2::X)?
        .ok_or(Error::Invalid("analytical effective mass"))?;
    let energy = a.energy() + b.energy();
    measure(out, "off-center", "k_n", "1/kg", k, 2.25)?;
    apply(&mut a, &mut b, arms, Vec2::X * (6.0 / k));
    measure(out, "off-center", "omega_a", "rad/s", a.omega, 8.0 / 3.0)?;
    measure(out, "off-center", "omega_b", "rad/s", b.omega, -16.0 / 3.0)?;
    measure(
        out,
        "off-center",
        "v_relative",
        "m/s",
        relative(&a, &b, arms).x,
        3.0,
    )?;
    let angular = a.pose.center.cross(a.velocity) * 2.0
        + b.pose.center.cross(b.velocity)
        + a.omega * 0.25
        + b.omega * 0.125;
    measure(
        out,
        "off-center",
        "angular_momentum",
        "kg*m2/s",
        angular,
        -1.5,
    )?;
    measure(
        out,
        "off-center",
        "kinetic",
        "J",
        a.energy() + b.energy(),
        energy,
    )?;

    let mut moving = new(1, 0.5, 0.0, BodyKind::Kinematic, 1.0, disk)?;
    moving.velocity.x = -2.0;
    let a = new(0, -0.5, 0.0, BodyKind::Dynamic, 1.0, disk)?;
    let mut bodies = [a, moving];
    solve_pair(&mut bodies)?;
    measure(
        out,
        "prescribed-boundary",
        "v_dynamic",
        "m/s",
        bodies[0].velocity.x,
        -2.0,
    )?;
    measure(
        out,
        "prescribed-boundary",
        "v_kinematic",
        "m/s",
        bodies[1].velocity.x,
        -2.0,
    )?;
    writeln!(out, "analytical_complete")?;
    Ok(())
}
