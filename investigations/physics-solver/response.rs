use crate::Error;
use crate::body::Body;
use crate::math::Vec2;

pub const BOUNCE_THRESHOLD: f64 = 1.0;

pub fn inverse_effective_mass(
    a: &Body,
    b: &Body,
    arms: [Vec2; 2],
    direction: Vec2,
) -> Result<Option<f64>, Error> {
    if a.inv_mass == 0.0 && b.inv_mass == 0.0 {
        return Ok(None);
    }
    let ra = arms[0].cross(direction);
    let rb = arms[1].cross(direction);
    let k = a.inv_mass + b.inv_mass + a.inv_inertia * ra * ra + b.inv_inertia * rb * rb;
    if !k.is_finite() || k <= 1e-12 {
        return Err(Error::Numerical("ill-conditioned effective mass"));
    }
    Ok(Some(k))
}

pub fn relative(a: &Body, b: &Body, arms: [Vec2; 2]) -> Vec2 {
    b.contact_velocity(arms[1]) - a.contact_velocity(arms[0])
}

pub fn apply(a: &mut Body, b: &mut Body, arms: [Vec2; 2], impulse: Vec2) -> f64 {
    // External work on the responding system is the opposite of the
    // impulse's work on its prescribed boundary.
    let mut prescribed_work = 0.0;
    for (body, arm, signed) in [(a, arms[0], -impulse), (b, arms[1], impulse)] {
        if body.inv_mass > 0.0 {
            body.velocity = body.velocity + signed * body.inv_mass;
            body.omega += body.inv_inertia * arm.cross(signed);
        } else {
            prescribed_work -= signed.dot(body.contact_velocity(arm));
        }
    }
    prescribed_work
}

pub fn restitution_target(pre_solve_velocity: f64, restitution: f64) -> f64 {
    if pre_solve_velocity < -BOUNCE_THRESHOLD {
        -restitution * pre_solve_velocity
    } else {
        0.0
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::body::{Material, Pose, ShapeSpec};
    use crate::contract::{BodyKind, ColliderId};

    pub fn near(value: f64, expected: f64) {
        assert!(
            (value - expected).abs() <= 2e-10 * expected.abs().max(1.0),
            "{value} != {expected}"
        );
    }

    pub fn disk(slot: u32, kind: BodyKind, x: f64, mass: f64) -> Body {
        Body::new(
            ColliderId {
                slot,
                generation: 1,
            },
            kind,
            Pose::at(x, 0.0),
            ShapeSpec::Circle(0.5),
            mass,
            Material::DEFAULT,
        )
        .unwrap()
    }

    fn movement(a: &Body, b: &Body) -> (Vec2, f64, f64) {
        let linear = a.velocity * a.inv_mass.recip() + b.velocity * b.inv_mass.recip();
        let angular = a.pose.center.cross(a.velocity) / a.inv_mass
            + b.pose.center.cross(b.velocity) / b.inv_mass
            + a.omega / a.inv_inertia
            + b.omega / b.inv_inertia;
        (linear, angular, a.energy() + b.energy())
    }

    fn single(a: &mut Body, b: &mut Body, arms: [Vec2; 2], normal: Vec2, e: f64) -> f64 {
        let incoming = relative(a, b, arms).dot(normal);
        let target = restitution_target(incoming, e);
        let k = inverse_effective_mass(a, b, arms, normal).unwrap().unwrap();
        apply(a, b, arms, normal * ((target - incoming) / k).max(0.0))
    }

    #[test]
    fn head_on_matches_independent_momentum_and_energy_equations() {
        for mass in [1.0, 3.0] {
            for e in [0.0, 0.5, 1.0] {
                let mut a = disk(0, BodyKind::Dynamic, -0.5, 1.0);
                let mut b = disk(1, BodyKind::Dynamic, 0.5, mass);
                a.velocity.x = 2.0;
                b.velocity.x = -1.0;
                let u = (2.0 - mass) / (1.0 + mass);
                let (p, l, energy) = movement(&a, &b);
                single(&mut a, &mut b, [Vec2::X * 0.5, Vec2::X * -0.5], Vec2::X, e);
                near(a.velocity.x, u - mass * 3.0 * e / (1.0 + mass));
                near(b.velocity.x, u + 3.0 * e / (1.0 + mass));
                near(b.velocity.x - a.velocity.x, 3.0 * e);
                near(a.omega, 0.0);
                near(b.omega, 0.0);
                let (p_after, l_after, energy_after) = movement(&a, &b);
                near((p_after - p).length(), 0.0);
                near(l_after, l);
                near(
                    energy - energy_after,
                    0.5 * mass / (1.0 + mass) * 9.0 * (1.0 - e * e),
                );
            }
        }
    }

    #[test]
    fn off_center_elastic_glance_conserves_momenta_and_energy() {
        let mut a = disk(0, BodyKind::Dynamic, -0.5, 2.0);
        let mut b = disk(1, BodyKind::Dynamic, 0.5, 1.0);
        a.velocity = Vec2::new(3.0, 1.5);
        let arms = [Vec2::new(0.5, 0.25), Vec2::new(-0.5, 0.25)];
        let (p, l, energy) = movement(&a, &b);
        // K = 0.5 + 1 + 0.25² (4+8) = 2.25, so J = 6/2.25.
        near(
            inverse_effective_mass(&a, &b, arms, Vec2::X)
                .unwrap()
                .unwrap(),
            2.25,
        );
        single(&mut a, &mut b, arms, Vec2::X, 1.0);
        near(a.omega, 8.0 / 3.0);
        near(b.omega, -16.0 / 3.0);
        near(a.velocity.y, 1.5);
        near(b.velocity.y, 0.0);
        let (p_after, l_after, energy_after) = movement(&a, &b);
        near((p_after - p).length(), 0.0);
        near(l_after, l);
        near(energy_after, energy);
    }

    #[test]
    fn wall_separation_stationary_restitution_threshold_and_kinematic_work() {
        let mut a = disk(0, BodyKind::Dynamic, -0.5, 1.0);
        let mut b = disk(1, BodyKind::Static, 0.5, 1.0);
        let arms = [Vec2::X * 0.5, Vec2::X * -0.5];
        for v in [-2.0, 0.0, 0.99, 1.0, 1.01, 3.0] {
            a.velocity.x = v;
            let wall = b;
            assert_eq!(single(&mut a, &mut b, arms, Vec2::X, 1.0), 0.0);
            near(
                a.velocity.x,
                if v < 0.0 {
                    v
                } else if v <= 1.0 {
                    0.0
                } else {
                    -v
                },
            );
            assert_eq!(wall, b);
        }
        let mut kinematic = disk(2, BodyKind::Kinematic, 0.5, 1.0);
        kinematic.velocity.x = -2.0;
        a.velocity.x = 0.0;
        let prescribed = kinematic;
        near(single(&mut a, &mut kinematic, arms, Vec2::X, 0.0), 4.0);
        near(a.velocity.x, -2.0);
        assert_eq!(kinematic, prescribed);
        assert_eq!(
            inverse_effective_mass(&b, &kinematic, arms, Vec2::X).unwrap(),
            None
        );
        a.inv_mass = 1e-14;
        assert!(inverse_effective_mass(&a, &kinematic, arms, Vec2::X).is_err());
    }

    #[test]
    fn symmetric_common_point_impulses_cancel_angular_effects() {
        let mut a = disk(0, BodyKind::Dynamic, -0.5, 1.0);
        let mut b = disk(1, BodyKind::Dynamic, 0.5, 1.0);
        for y in [-0.25, 0.25] {
            apply(
                &mut a,
                &mut b,
                [Vec2::new(0.5, y), Vec2::new(-0.5, y)],
                Vec2::X * 3.0,
            );
        }
        near(a.omega, 0.0);
        near(b.omega, 0.0);
        near(a.velocity.x, -6.0);
        near(b.velocity.x, 6.0);
    }
}
