use std::f64::consts::TAU;
use std::io::Write;

use crate::contract::BodyKind;
use crate::fixtures;
use crate::solver::Residual;
use crate::world::{Config, MEMORY_KEYS, World};
use crate::{Error, MAX_TICKS};

pub const VARIANTS: &[&str] = &[
    "warm4",
    "warm8",
    "warm8-pos0",
    "warm8-pos1",
    "cold8",
    "warm8-one",
    "warm16",
    "warm1",
    "reverse8",
    "permuted8",
];

pub fn settings(name: &str) -> Result<Config, Error> {
    let mut config = Config::default();
    match name {
        "warm4" => config.velocity = 4,
        "warm8" | "permuted8" => {}
        "warm8-pos0" => config.position = 0,
        "warm8-pos1" => config.position = 1,
        "cold8" => config.warm = false,
        "warm8-one" => config.one_point = true,
        "warm16" => config.velocity = 16,
        "warm1" => config.velocity = 1,
        "reverse8" => config.reverse = true,
        _ => return Err(Error::Invalid("experimental variant")),
    }
    Ok(config)
}

pub fn run(
    out: &mut impl Write,
    fixture: &str,
    variant: &str,
    hz: Option<usize>,
    seconds: Option<usize>,
    seed: Option<u64>,
) -> Result<(), Error> {
    let (Some(hz), Some(seconds), Some(seed)) = (hz, seconds, seed) else {
        return Err(Error::Invalid("rate, duration or seed"));
    };
    if !matches!(hz, 30 | 60 | 120) {
        return Err(Error::Invalid("observation rate"));
    }
    let ticks = hz
        .checked_mul(seconds)
        .filter(|&n| (1..=MAX_TICKS).contains(&n))
        .ok_or(Error::Limit("requested observation duration"))?;
    let mut set = fixtures::make(fixture, seed)?;
    let mut config = settings(variant)?;
    config.dt = 1.0 / hz as f64;
    config.gravity = set.gravity;
    let initial = set.bodies.clone();
    let focus = initial
        .iter()
        .find(|b| b.kind == BodyKind::Dynamic)
        .map(|b| b.id)
        .ok_or(Error::Invalid("no dynamic fixture body"))?;
    if variant == "permuted8" {
        set.bodies.reverse();
    }
    let mut world = World::new(config, set.bodies)?;
    writeln!(
        out,
        "meta,{fixture},{variant},{hz},{seconds},{seed},{},{},{},{},{}",
        config.velocity,
        config.position,
        u8::from(config.warm),
        u8::from(config.one_point),
        set.scale
    )?;
    writeln!(
        out,
        "step_columns,tick,bodies,dynamic,points,manifolds,candidates,pre_points,post_points,pre_max_m,post_max_m,post_depth_sq_m2,max_beyond_m,sum_beyond_m,lin_sq,ang_sq,max_v_mps,max_omega_radps,max_drift_m,max_angle_rad,lost_layers,kinetic_j,potential_j,correction_pe_j,correction_m,correction_rad,force_work_j,prescribed_work_j,px,p_y,angular_momentum,target_mps,initial_depth_m,hit,miss,rejected,invalidated,closing_mps,complementarity,cone_impulse,negative_impulse,stick_mps,focus_x_m,focus_y_m,focus_vx_mps,focus_vy_mps,focus_angle_rad,state_digest"
    )?;
    writeln!(
        out,
        "residual_columns,tick,sweep,closing_mps,complementarity,cone_impulse,negative_impulse,stick_mps"
    )?;
    writeln!(out, "memory_columns,tick,{}", MEMORY_KEYS.join(","))?;
    print_memory(out, 0, &world)?;
    let mut stable_ticks = 0;
    let mut settle = None;
    let mut canonical = Vec::new();
    for tick in 1..=ticks {
        let next =
            fixtures::commands(fixture, tick, hz, &mut world).and_then(|()| world.step(true));
        let r = match next {
            Ok(r) => r,
            Err(error) => {
                writeln!(
                    out,
                    "failure,last_completed={},attempted={tick},error={error:?}",
                    world.tick()
                )?;
                return Err(error);
            }
        };
        let last = r.residuals[config.velocity];
        if !r.residuals[..=config.velocity].iter().all(feasible) {
            writeln!(
                out,
                "failure,last_completed={},attempted={tick},error=residual",
                tick - 1
            )?;
            return Err(Error::Numerical("infeasible solved impulse"));
        }
        let mut stats = BodyStats::default();
        canonical.clear();
        canonical.extend(0..world.bodies.len());
        canonical.sort_unstable_by_key(|&i| world.bodies[i].id);
        for body in canonical.iter().map(|&i| &world.bodies[i]) {
            if body.kind == BodyKind::Dynamic {
                stats.dynamic += 1;
                let v2 = body.velocity.dot(body.velocity);
                stats.lin_sq += v2;
                stats.ang_sq += body.omega * body.omega;
                stats.max_speed = stats.max_speed.max(v2.sqrt());
                stats.max_omega = stats.max_omega.max(body.omega.abs());
                if let Some(before) = initial.iter().find(|b| b.id == body.id) {
                    let displacement = body.pose.center - before.pose.center;
                    stats.drift = stats.drift.max(displacement.length());
                    let angle = (body.pose.angle - before.pose.angle).rem_euclid(TAU);
                    stats.angle = stats.angle.max(angle.min(TAU - angle));
                    if set
                        .layer_height
                        .is_some_and(|layer| displacement.y < -0.5 * layer)
                    {
                        stats.layers += 1;
                    }
                }
            }
        }
        let focus = canonical
            .iter()
            .map(|&i| &world.bodies[i])
            .find(|b| b.id == focus)
            .ok_or(Error::Invalid("lost focus body"))?;
        let digest = digest(&world.bodies, &canonical);
        // The digest and all diagnostics are produced outside the timed stages.
        canonical.clear();
        if stats.max_speed <= 0.05 && stats.max_omega <= 0.08 {
            stable_ticks += 1;
            if stable_ticks == hz && settle.is_none() {
                settle = Some(tick + 1 - hz);
            }
        } else {
            stable_ticks = 0;
        }
        write!(
            out,
            "step,{tick},{},{},{},{},{},{},{},",
            world.bodies.len(),
            stats.dynamic,
            r.points,
            r.manifolds,
            r.candidates,
            r.before.count,
            r.after.count
        )?;
        for value in [
            r.before.max,
            r.after.max,
            r.after.squares,
            r.after.max_beyond,
            r.after.sum_beyond,
            stats.lin_sq,
            stats.ang_sq,
            stats.max_speed,
            stats.max_omega,
            stats.drift,
            stats.angle,
        ] {
            write!(out, "{value},")?;
        }
        write!(out, "{},", stats.layers)?;
        for value in [
            r.kinetic,
            r.potential,
            r.correction_potential,
            r.correction_linear,
            r.correction_angular,
            r.force_work,
            r.prescribed_work,
            r.momentum.x,
            r.momentum.y,
            r.angular_momentum,
            r.max_restitution_target,
            r.initial_depth,
        ] {
            write!(out, "{value},")?;
        }
        write!(
            out,
            "{},{},{},{},",
            r.cache.hit, r.cache.miss, r.cache.rejected, r.cache.invalidated
        )?;
        for value in [
            last.closing,
            last.complementarity,
            last.cone,
            last.normal_negative,
            last.sticking,
            focus.pose.center.x,
            focus.pose.center.y,
            focus.velocity.x,
            focus.velocity.y,
            focus.pose.angle,
        ] {
            write!(out, "{value},")?;
        }
        writeln!(out, "{digest:016x}")?;
        if tick <= 16 || tick.is_multiple_of(hz) || tick == ticks {
            for (i, residual) in r.residuals[..=config.velocity].iter().enumerate() {
                writeln!(
                    out,
                    "residual,{tick},{i},{},{},{},{},{}",
                    residual.closing,
                    residual.complementarity,
                    residual.cone,
                    residual.normal_negative,
                    residual.sticking
                )?;
            }
        }
        if tick == 1 || tick == ticks || tick.is_multiple_of(hz) {
            print_memory(out, tick, &world)?;
        }
    }
    let label = settle.map_or(String::from("unsettled"), |tick| tick.to_string());
    writeln!(out, "complete,{ticks},{label}")?;
    Ok(())
}

#[derive(Default)]
struct BodyStats {
    dynamic: usize,
    lin_sq: f64,
    ang_sq: f64,
    max_speed: f64,
    max_omega: f64,
    drift: f64,
    angle: f64,
    layers: usize,
}

fn feasible(r: &Residual) -> bool {
    r.closing.is_finite()
        && r.complementarity.is_finite()
        && r.sticking.is_finite()
        && r.cone < 1e-10
        && r.normal_negative == 0.0
}

fn print_memory(out: &mut impl Write, tick: usize, world: &World) -> Result<(), Error> {
    write!(out, "memory,{tick}")?;
    for bytes in world.memory() {
        write!(out, ",{bytes}")?;
    }
    writeln!(out)?;
    Ok(())
}

fn digest(bodies: &[crate::body::Body], canonical: &[usize]) -> u64 {
    let mut value = 0xcbf29ce484222325_u64;
    for b in canonical.iter().map(|&i| &bodies[i]) {
        for word in [
            (u64::from(b.id.slot) << 32) | u64::from(b.id.generation),
            b.pose.center.x.to_bits(),
            b.pose.center.y.to_bits(),
            b.pose.angle.to_bits(),
            b.velocity.x.to_bits(),
            b.velocity.y.to_bits(),
            b.omega.to_bits(),
        ] {
            value = (value ^ word).wrapping_mul(0x100000001b3);
        }
    }
    value
}
