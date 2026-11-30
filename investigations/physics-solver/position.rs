use crate::Error;
use crate::body::{Body, disjoint, wrap_angle};
use crate::manifold::Manifold;
use crate::response::inverse_effective_mass;
use crate::solver::geometry;

pub const SLOP: f64 = 0.002;
const STRENGTH: f64 = 0.25;
const MAX_LINEAR: f64 = 0.10;
const MAX_ANGULAR: f64 = 0.10;

#[derive(Clone, Copy, Debug, Default)]
pub struct Penetration {
    pub count: usize,
    pub max: f64,
    pub squares: f64,
    pub max_beyond: f64,
    pub sum_beyond: f64,
}

impl Penetration {
    pub fn include(&mut self, m: Manifold) {
        for p in m.points() {
            let depth = -p.separation;
            let beyond = (depth - SLOP).max(0.0);
            self.count += 1;
            self.max = self.max.max(depth);
            self.squares += depth * depth;
            self.max_beyond = self.max_beyond.max(beyond);
            self.sum_beyond += beyond;
        }
    }
}

pub fn sweep(bodies: &mut [Body], pairs: &[[usize; 2]], one: bool) -> Result<(), Error> {
    for &indices in pairs {
        let [a, b] = disjoint(bodies, indices)?;
        let Some(m) = geometry(a, b)? else {
            continue;
        };
        let n = m.normal;
        let (initial_a, initial_b) = (a.pose, b.pose);
        // geometry(a,b) is canonical for the ordered endpoint indices.
        let points = &m.points()[..if one { 1 } else { m.points().len() }];
        for point in points {
            let ra = a.pose.rotate(initial_a.local(point.a));
            let rb = b.pose.rotate(initial_b.local(point.b));
            // Subtract centers first so large common offsets cancel.
            let s = ((b.pose.center - a.pose.center) + (rb - ra)).dot(n);
            let distance = (STRENGTH * (-s - SLOP).max(0.0)).min(MAX_LINEAR);
            if distance == 0.0 {
                continue;
            }
            let Some(k) = inverse_effective_mass(a, b, [ra, rb], n)? else {
                continue;
            };
            let a_angular_per_impulse = a.inv_inertia * ra.cross(n);
            let b_angular_per_impulse = b.inv_inertia * rb.cross(n);
            let largest = a_angular_per_impulse.abs().max(b_angular_per_impulse.abs());
            let mut impulse = distance / k;
            if largest > 0.0 {
                impulse = impulse.min(MAX_ANGULAR / largest);
            }
            if a.inv_mass > 0.0 {
                a.pose.center = a.pose.center - n * (impulse * a.inv_mass);
                a.pose.angle = wrap_angle(a.pose.angle - impulse * a_angular_per_impulse);
            }
            if b.inv_mass > 0.0 {
                b.pose.center = b.pose.center + n * (impulse * b.inv_mass);
                b.pose.angle = wrap_angle(b.pose.angle + impulse * b_angular_per_impulse);
            }
            a.validate_motion()?;
            b.validate_motion()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::BodyKind;
    use crate::response::tests::{disk, near};

    #[test]
    fn correction_recomputes_separation_and_leaves_velocities_untouched() {
        let mut a = disk(1, BodyKind::Dynamic, 0.0, 1.0);
        let b = disk(2, BodyKind::Static, 0.8, 1.0);
        a.velocity.y = 0.5;
        a.omega = 0.2;
        let mut bodies = [a, b];
        let [pair] = [[0, 1]];
        sweep(&mut bodies, &[pair], false).unwrap();
        near(bodies[0].pose.center.x, -0.0495);
        sweep(&mut bodies, &[pair], false).unwrap();
        near(bodies[0].pose.center.x, -0.086625);
        assert_eq!(bodies[0].velocity, a.velocity);
        assert_eq!(bodies[0].omega, a.omega);
        assert_eq!(bodies[1], b);
    }
}
