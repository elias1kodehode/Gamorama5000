use super::constraints::{Constraints, relative};
use super::{Body, BodyKind, PhysicsWorld2d};
use crate::physics::ContactFeature;
use crate::physics::geometry::Vec2;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::io::Write;

type Features = (u32, u32, [ContactFeature; 2]);

#[derive(Default, Clone)]
pub(super) struct Counts {
    pub points: u64,
    pub pairs: u64,
    pub targets: u64,
    pub persistent: u64,
    pub feature_changes: u64,
    pub eligible: u64,
    pub two: u64,
    pub suppressed: u64,
    pub warm_eligible: u64,
    pub warm_hits: u64,
    pub cache_misses: u64,
    pub cache_rejected: u64,
    pub cache_invalidated: u64,
    pub active: [u64; 4],
    pub fallback: [u64; 2],
    pub max_local_residual: f64,
    pub max_global_residual: f64,
    pub global_residual_sum_sq: f64,
    pub max_complementarity_product: f64,
    pub min_normal: f64,
    pub max_normal: f64,
    pub max_tangent: f64,
    pub depth_sq: f64,
    pub depth_max: f64,
    pub energy: [f64; 6],
    pub external: [f64; 3],
    pub max_energy_closure: f64,
}

#[derive(Default)]
struct Trace {
    report: Counts,
    committed: Counts,
    tick: u64,
    prior: BTreeSet<Features>,
    next: BTreeSet<Features>,
    before: [f64; 2],
    stage: [f64; 3],
    output: Option<Box<dyn Write>>,
    gravity: [f64; 2],
}

thread_local! {
    static TRACE: RefCell<Trace> = RefCell::new(Trace::default());
}

pub(super) fn start(output: Option<Box<dyn Write>>, gravity: [f64; 2]) {
    TRACE.with_borrow_mut(|state| {
        *state = Trace {
            output,
            gravity,
            ..Trace::default()
        }
    });
}

pub(super) fn finish() -> Counts {
    TRACE.with_borrow_mut(|state| {
        if let Some(mut output) = state.output.take() {
            output.flush().unwrap();
        }
        std::mem::take(&mut state.committed)
    })
}

pub(super) fn kinetic(body: &Body) -> f64 {
    body.mass.map_or(0.0, |m| {
        let [x, y] = body.velocity.linear;
        0.5 * m.mass * (x * x + y * y) + 0.5 * body.inertia * body.velocity.angular.powi(2)
    })
}

pub(super) fn kinematic_work(bodies: [&Body; 2], arms: [Vec2; 2], impulse: Vec2) -> f64 {
    bodies
        .into_iter()
        .enumerate()
        .map(|(i, body)| {
            if body.kind == BodyKind::Kinematic {
                let velocity =
                    Vec2::from(body.velocity.linear) + arms[i].perp() * body.velocity.angular;
                velocity.dot(if i == 0 { impulse } else { -impulse })
            } else {
                0.0
            }
        })
        .sum()
}

pub(super) fn impulse(stage: usize, delta_k: f64, external: f64) {
    TRACE.with_borrow_mut(|state| {
        state.report.energy[stage + 2] += delta_k;
        state.report.external[stage] += external;
        state.stage[stage] += delta_k;
    });
}

pub(super) fn fallback(reason: usize) {
    TRACE.with_borrow_mut(|state| state.report.fallback[reason] += 1);
}

pub(super) fn suppressed() {
    TRACE.with_borrow_mut(|state| state.report.suppressed += 1);
}

pub(super) fn block(solution: super::experiment_block::Solution) {
    TRACE.with_borrow_mut(|state| {
        state.report.active[solution.active] += 1;
        for i in 0..2 {
            let w = solution.residual[i];
            let residual = if solution.impulses[i] > 0.0 {
                w.abs()
            } else {
                (-w).max(0.0)
            };
            state.report.max_local_residual = state.report.max_local_residual.max(residual);
        }
    });
}

pub(super) fn phase(world: &PhysicsWorld2d, tick: u64, stage: usize) {
    TRACE.with_borrow_mut(|state| {
        let mut energy = [0.0; 2];
        for (_, body) in world.bodies.iter() {
            if let Some(mass) = body.mass {
                energy[0] += kinetic(body);
                let [x, y] = body.pose.position;
                energy[1] -= mass.mass * (x * state.gravity[0] + y * state.gravity[1]);
            }
        }
        let change = [energy[0] - state.before[0], energy[1] - state.before[1]];
        match stage {
            0 => {
                state.tick = tick;
                state.stage = [0.0; 3];
            }
            1 => state.report.energy[0] += change[0],
            2 => {
                let closure = (change[0] - state.stage.into_iter().sum::<f64>()).abs();
                state.report.max_energy_closure = state.report.max_energy_closure.max(closure);
            }
            3 => state.report.energy[1] += change[1],
            4 => state.report.energy[5] += change[1],
            _ => unreachable!(),
        }
        state.before = energy;
        // A bounded raw prefix includes phase values and contact rows at each attempt.
        if tick <= 1200
            && let Some(out) = &mut state.output
        {
            for (local, body) in world.bodies.iter() {
                if let Some(mass) = body.mass {
                    writeln!(
                        out,
                        "{tick}|state|{stage}|{}|{:?}|{:?}|{}|{}",
                        local.slot(),
                        body.pose,
                        body.velocity,
                        mass.mass,
                        body.inertia
                    )
                    .unwrap();
                }
            }
            writeln!(out, "{tick}|energy|{stage}|{}|{}", energy[0], energy[1]).unwrap();
        }
    });
}

pub(super) fn prepared(constraints: &Constraints, world: &PhysicsWorld2d) {
    TRACE.with_borrow_mut(|state| {
        let tick = state.tick;
        for (group, manifold) in constraints.groups.iter().zip(world.detection.contacts().iter()
            .filter(|m| m.kind == crate::physics::ContactKind::Physical)) {
            state.report.pairs += 1;
            state.report.two += u64::from(group.len == 2);
            state.report.eligible += u64::from(group.len == 2 && ELIGIBLE);
            let (a, b) = (group.ids[0].slot(), group.ids[1].slot());
            let pair_before = state.prior.range((a, b, [ContactFeature::default(); 2])..)
                .next().is_some_and(|key| key.0 == a && key.1 == b);
            for (row, point) in constraints.rows[group.first..group.first + group.len].iter()
                .zip(manifold.points()) {
                let key = (a, b, row.features);
                let continuous = state.prior.contains(&key);
                state.next.insert(key);
                let depth = -point.separation;
                state.report.points += 1;
                state.report.depth_sq += depth * depth;
                state.report.depth_max = state.report.depth_max.max(depth);
                state.report.targets += u64::from(row.target > 0.0);
                state.report.persistent += u64::from(pair_before && row.target > 0.0);
                state.report.feature_changes += u64::from(pair_before && !continuous);
                state.report.warm_eligible += u64::from(row.target == 0.0);
                if tick <= 1200 && let Some(out) = &mut state.output {
                    let bodies = group.indices.map(|i| world.bodies.get(i));
                    let closing = -relative(bodies, row.arms).dot(group.normal);
                    writeln!(out, "{tick}|prepared|{a}|{b}|{:?}|{:?}|{:?}|{depth}|{closing}|{}|{pair_before}|{continuous}",
                             row.features, point.witness_a, point.witness_b, row.target).unwrap();
                }
            }
        }
    });
}

pub(super) fn rows(constraints: &Constraints, world: &PhysicsWorld2d, after: bool) {
    TRACE.with_borrow_mut(|state| {
        let tick = state.tick;
        for group in &constraints.groups {
            let bodies = group.indices.map(|i| world.bodies.get(i));
            for row in &constraints.rows[group.first..group.first + group.len] {
                let w = relative(bodies, row.arms).dot(group.normal) - row.target;
                if after {
                    let x = row.impulse.normal;
                    let residual = if x > 0.0 { w.abs() } else { (-w).max(0.0) };
                    state.report.max_global_residual =
                        state.report.max_global_residual.max(residual);
                    state.report.global_residual_sum_sq += residual * residual;
                    state.report.max_complementarity_product =
                        state.report.max_complementarity_product.max((w * x).abs());
                    state.report.min_normal = state.report.min_normal.min(x);
                    state.report.max_normal = state.report.max_normal.max(x);
                    state.report.max_tangent =
                        state.report.max_tangent.max(row.impulse.tangent.abs());
                }
                if tick <= 1200
                    && let Some(out) = &mut state.output
                {
                    writeln!(
                        out,
                        "{tick}|{}|{}|{}|{:?}|{}|{}|{w}|{}",
                        if after { "solved" } else { "warm" },
                        group.ids[0].slot(),
                        group.ids[1].slot(),
                        row.features,
                        row.impulse.normal,
                        row.impulse.tangent,
                        row.matched
                    )
                    .unwrap();
                }
            }
        }
    });
}

pub(super) fn committed(report: &super::StepReport) {
    TRACE.with_borrow_mut(|state| {
        state.prior = std::mem::take(&mut state.next);
        state.report.warm_hits += report.cache_hits as u64;
        state.report.cache_misses += report.cache_misses as u64;
        state.report.cache_rejected += report.cache_rejected as u64;
        state.report.cache_invalidated += report.cache_invalidated as u64;
        state.committed = state.report.clone();
    });
}

pub(super) fn rollback(tick: u64, error: &crate::physics::PhysicsError) {
    TRACE.with_borrow_mut(|state| {
        if let Some(out) = &mut state.output {
            writeln!(out, "{tick}|rollback|{error:?}").unwrap();
        }
    });
}
