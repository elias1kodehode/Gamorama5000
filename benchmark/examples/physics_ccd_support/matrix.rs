use super::*;

fn sample(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    f64::from((*seed >> 32) as u32) / f64::from(u32::MAX)
}

#[derive(Clone, Copy)]
struct Case {
    rate: u32,
    shapes: [Shape2d; 2],
    initial: [f64; 2],
    target_x: f64,
    velocity: f64,
    target_velocity: f64,
    mass: f64,
    restitution: f64,
}

impl Case {
    fn run(
        self,
        ccd: bool,
    ) -> Result<(PhysicsWorld2d, BodyId, Option<f64>, usize, usize), PhysicsError> {
        let mut w = world(self.rate)?;
        let id = add(
            &mut w,
            pose(self.initial),
            self.shapes[0],
            dynamic(self.mass, [self.velocity, 0.0]),
            self.restitution,
        )?;
        let target = if self.target_velocity == 0.0 {
            BodyMode2d::Static
        } else {
            BodyMode2d::Kinematic {
                velocity: velocity([self.target_velocity, 0.0]),
            }
        };
        add(
            &mut w,
            pose([self.target_x, 0.0]),
            self.shapes[1],
            target,
            self.restitution,
        )?;
        if ccd {
            w.set_body_ccd(id, true)?;
        }
        let stats = w.step()?;
        let time = w
            .ccd_impact_batches()
            .next()
            .and_then(|batch| batch.impacts.first().map(|hit| hit.fraction));
        Ok((w, id, time, stats.ccd.advances, stats.ccd.candidates))
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(io::stdout().lock());
    writeln!(
        out,
        "hz,case,shape,base,half_a,half_b,initial_y,velocity,target_velocity,mass,restitution,expected,detected,false_hit,tunnel_discrete,expected_fraction,measured_fraction,fraction_error,position_error,velocity_error,energy_change,advances,candidates,status"
    )?;
    let mut seed = 0x59823a1;
    for hz in [30, 60, 120, 240] {
        for i in 0..96 {
            let radii = if i % 13 == 0 {
                [0.005; 2]
            } else {
                [
                    0.02 + sample(&mut seed) * 0.39,
                    0.005 + sample(&mut seed) * 0.18,
                ]
            };
            let [a, b] = radii;
            let sum = a + b;
            let shapes = match i % 4 {
                0 => [disk(a), disk(b)],
                1 => [disk(a), rect(b, b + 0.35)],
                2 => [rect(a, a + 0.2), disk(b)],
                _ => [rect(a, a + 0.2), rect(b, b + 0.35)],
            };
            let tag = ["circle-circle", "circle-box", "box-circle", "box-box"][i % 4];
            let offset = if i % 4 == 0 {
                sum * [0.0, 0.55, 0.985, 1.0, 1.004, 1.12][(i / 4) % 6]
            } else {
                0.0
            };
            let base = if i % 11 == 0 { 99_000.0 } else { 0.0 };
            let travel = 2.8 + sample(&mut seed) * 7.0;
            let speed = if i % 13 == 0 {
                10_000.0
            } else {
                travel * f64::from(hz)
            };
            let eject = if i % 3 == 0 { -0.06 * speed } else { 0.0 };
            let dt = 1.0 / f64::from(hz);
            let initial_x = base - (0.5 * travel + sum);
            let mass = 0.1 + sample(&mut seed) * 8.0;
            let e = [0.0, 0.25, 0.45, 0.7][(i / 4) % 4];
            let settings = Case {
                rate: hz,
                shapes,
                initial: [initial_x, offset],
                target_x: base,
                velocity: speed,
                target_velocity: eject,
                mass,
                restitution: e,
            };
            let normal_x = if offset == 0.0 {
                1.0
            } else {
                ((sum - offset) * (sum + offset)).max(0.0).sqrt() / sum
            };
            let anticipated = offset < sum;
            let expected_t = (base - initial_x - sum * normal_x) / (speed - eject);
            let expected = anticipated && expected_t <= dt;
            let nx = normal_x;
            let ny = -offset / sum;
            let impulse_per_mass = if expected {
                (1.0 + e) * (speed - eject) * nx
            } else {
                0.0
            };
            let predicted_v = [speed - nx * impulse_per_mass, -ny * impulse_per_mass];
            let when = if expected { expected_t } else { dt };
            let predicted_pos = [
                initial_x + speed * when + predicted_v[0] * (dt - when),
                offset + predicted_v[1] * (dt - when),
            ];
            let (discrete, projectile, _, _, _) = settings.run(false)?;
            let old = discrete.body(projectile)?;
            let crossed = expected
                && old.pose.position[0] > base + eject * dt + sum
                && old.velocity.linear[0] == speed;
            let prefix = format!(
                "{hz},{i},{tag},{base},{a},{b},{offset},{speed},{eject},{mass},{e},{}",
                u8::from(expected)
            );
            match settings.run(true) {
                Ok((world, id, fraction, advances, candidates)) => {
                    let state = world.body(id)?;
                    let v = state.velocity.linear;
                    let p = state.pose.position;
                    let pos_error = (p[0] - predicted_pos[0]).hypot(p[1] - predicted_pos[1]);
                    let vel_error = (v[0] - predicted_v[0]).hypot(v[1] - predicted_v[1]);
                    let energy = 0.5 * mass * (v[0].powi(2) + v[1].powi(2) - speed * speed)
                        + 0.5 * state.inertia * state.velocity.angular.powi(2);
                    writeln!(
                        out,
                        "{prefix},{},{},{},{},{},{},{pos_error},{vel_error},{energy},{advances},{candidates},ok",
                        u8::from(fraction.is_some()),
                        u8::from(fraction.is_some() && !expected),
                        u8::from(crossed),
                        expected_t / dt,
                        fraction.unwrap_or(-1.0),
                        fraction.map_or(0.0, |f| (f - expected_t / dt).abs())
                    )?;
                }
                Err(error) => {
                    let error = error.to_string().replace(',', " ");
                    writeln!(
                        out,
                        "{prefix},0,0,{},{},-1,0,0,0,0,0,0,{error}",
                        u8::from(crossed),
                        expected_t / dt
                    )?;
                }
            }
        }
    }
    Ok(())
}
