use std::fmt;
use std::mem::size_of;
use std::time::{Duration, Instant};

use crate::contract::{
    Candidate, Counts, Deadline, Error, MAX_EXAMINATIONS, MAX_EXPECTED_PAIRS, Output, Pair,
    unordered_pairs,
};
use crate::reference::{self, Reference};
use crate::state::State;
use crate::timing::{STAGES, aggregate, measure_tick};
use crate::trace::{Density, Family, Recipe, Trace};
use crate::verify::{Faults, compare, pair_digest};

const DEFAULT_SEED: u64 = 12345;
const MAX_REPEATS: usize = 12;
const WARMUP_PASSES: usize = 1;
const WALL_SECONDS: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Inspect,
    Verify(Option<usize>),
    Observe(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub recipe: Recipe,
    pub mode: Mode,
}

pub const USAGE: &str = "broadphase [inspect|verify|observe] [WORKLOAD COUNT TICKS SEED [fixed|expanding [CONTROL]]]\n\
    Default: verify sparse-still 100 4 12345 expanding\n\
    verify CONTROL selects one tick (0 is the initial state); default verifies all.\n\
    observe CONTROL sets measurement passes (1-12, default 3) after one warm-up.\n\
    inspect replays state without enumerating pairs and accepts no CONTROL.";

impl Config {
    pub fn parse(args: &[String]) -> Result<Self, Error> {
        let invalid = Error::BadConfig("invalid command or argument count");
        let defaults = Recipe {
            family: Family::SparseStill,
            count: 100,
            ticks: 4,
            seed: DEFAULT_SEED,
            density: Density::Expanding,
        };
        let (mode, recipe, control) = match args {
            [] => ("verify", defaults, None),
            [mode] => (mode.as_str(), defaults, None),
            [mode, name, count, ticks, seed, rest @ ..] if rest.len() <= 2 => {
                let family = Family::ALL
                    .into_iter()
                    .find(|f| f.name() == name)
                    .ok_or(Error::BadConfig("unknown workload"))?;
                let recipe = Recipe {
                    family,
                    count: count
                        .parse()
                        .map_err(|_| Error::BadConfig("invalid population"))?,
                    ticks: ticks
                        .parse()
                        .map_err(|_| Error::BadConfig("invalid ticks"))?,
                    seed: seed
                        .parse()
                        .map_err(|_| Error::BadConfig("seed must be a decimal u64"))?,
                    density: match rest.first().map(String::as_str) {
                        Some("fixed") => Density::Fixed,
                        None | Some("expanding") => Density::Expanding,
                        _ => return Err(Error::BadConfig("density must be fixed or expanding")),
                    },
                };
                let control = rest
                    .get(1)
                    .map(|v| v.parse().map_err(|_| Error::BadConfig("invalid CONTROL")))
                    .transpose()?;
                (mode.as_str(), recipe, control)
            }
            _ => return Err(invalid),
        };
        recipe.validate()?;
        let mode = match (mode, control) {
            ("inspect", None) => Mode::Inspect,
            ("verify", selected) if selected.is_none_or(|tick| tick <= recipe.ticks) => {
                Mode::Verify(selected)
            }
            ("observe", repeats) if repeats.is_none_or(|n| (1..=MAX_REPEATS).contains(&n)) => {
                Mode::Observe(repeats.unwrap_or(3))
            }
            _ => return Err(invalid),
        };
        Ok(Self { recipe, mode })
    }
}

#[derive(Debug)]
pub enum Failure {
    Contract(Error),
    AtTick(usize, Error),
    State(usize),
    Pairs(usize, Box<Faults>),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Contract(error)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Contract(error) => write!(f, "{error:?}"),
            Self::AtTick(tick, error) => write!(f, "tick {tick}: {error:?}"),
            Self::State(tick) => write!(f, "tick {tick}: authoritative state replay diverged"),
            Self::Pairs(tick, faults) => write!(f, "tick {tick}: {faults:?}"),
        }
    }
}

impl Failure {
    pub fn tick(&self) -> Option<usize> {
        match self {
            Self::AtTick(tick, _) | Self::State(tick) | Self::Pairs(tick, _) => Some(*tick),
            Self::Contract(_) => None,
        }
    }
}

pub fn run(config: Config) -> Result<(), Failure> {
    let start = Instant::now();
    let deadline = Deadline::new(Duration::from_secs(WALL_SECONDS));
    let trace = Trace::generate(config.recipe, &deadline)?;
    let planned = reference_work(
        config.mode,
        std::iter::once(trace.initial.len()).chain(trace.ticks.iter().map(|tick| tick.live)),
    )?;
    let recipe = config.recipe;
    let span = recipe.nominal_span();
    println!(
        "config,mode={:?},workload={},population={},ticks={},seed={},density={},nominal_center_span_x_m={:.6},nominal_center_span_y_m={:.6},operations={},planned_reference_examinations={},deadline_s={WALL_SECONDS},proxy_size_bytes={},pair_size_bytes={}",
        config.mode,
        recipe.family.name(),
        recipe.count,
        recipe.ticks,
        recipe.seed,
        recipe.density.name(),
        span.x,
        span.y,
        trace.operations,
        planned,
        size_of::<crate::contract::Proxy>(),
        size_of::<Pair>(),
    );
    println!(
        "snapshot_columns,tick,live,static,kinematic,dynamic,sensors,aabb_world_span_x_m,aabb_world_span_y_m,max_extent_min_m,max_extent_mean_m,max_extent_max_m,remove_ops,insert_ops,bounds_ops,policy_ops,state_digest,authoritative_reserved_bytes,trace_reserved_bytes"
    );
    match config.mode {
        Mode::Inspect => inspect(&trace, &deadline)?,
        Mode::Verify(selected) => verify::<Reference>(&trace, selected, &deadline)?,
        Mode::Observe(repeats) => observe::<Reference>(&trace, repeats, &deadline)?,
    }
    deadline.check()?;
    println!("complete,wall_ns={}", start.elapsed().as_nanos());
    Ok(())
}

// Includes every reference enumeration under this reference-only CLI. The
// observe mode plans one untimed oracle plus one warm-up and all timed passes.
pub fn reference_work(mode: Mode, populations: impl Iterator<Item = usize>) -> Result<u64, Error> {
    let repeats = match mode {
        Mode::Inspect => return Ok(0),
        Mode::Verify(_) => 2,
        Mode::Observe(repeats) => repeats as u64 + WARMUP_PASSES as u64 + 1,
    };
    let mut total = 0_u64;
    for (i, n) in populations.enumerate() {
        let selected = match mode {
            Mode::Verify(pick) => pick.is_none_or(|tick| tick == i),
            Mode::Observe(_) => i != 0,
            Mode::Inspect => unreachable!(),
        };
        if selected {
            let work = unordered_pairs(n as u64).and_then(|count| count.checked_mul(repeats));
            total = work
                .and_then(|count| total.checked_add(count))
                .filter(|&count| count <= MAX_EXAMINATIONS)
                .ok_or(Error::Limit("reference examinations for complete run"))?;
        }
    }
    Ok(total)
}

fn initial(trace: &Trace) -> Result<State, Failure> {
    let state = State::from_initial(&trace.initial)?;
    if state.digest() != trace.initial_digest {
        return Err(Failure::State(0));
    }
    Ok(state)
}

fn apply_state(
    trace: &Trace,
    state: &mut State,
    index: usize,
    deadline: &Deadline,
) -> Result<(), Failure> {
    deadline.check().map_err(|e| Failure::AtTick(index, e))?;
    if index != 0 {
        let tick = &trace.ticks[index - 1];
        for &op in &tick.ops {
            state.apply(op).map_err(|e| Failure::AtTick(index, e))?;
        }
        if state.len() != tick.live || state.digest() != tick.digest {
            return Err(Failure::State(index));
        }
    }
    Ok(())
}

fn inspect(trace: &Trace, deadline: &Deadline) -> Result<(), Failure> {
    let mut state = initial(trace)?;
    for index in 0..=trace.ticks.len() {
        apply_state(trace, &mut state, index, deadline)?;
        snapshot(&state, trace, index);
    }
    Ok(())
}

fn verify<C: Candidate>(
    trace: &Trace,
    selected: Option<usize>,
    deadline: &Deadline,
) -> Result<(), Failure> {
    let mut state = initial(trace)?;
    let mut reference = C::build(&trace.initial)?;
    let (mut expected, mut actual) = (Output::default(), Output::default());
    for index in 0..=trace.ticks.len() {
        apply_state(trace, &mut state, index, deadline)?;
        if index != 0 {
            for &op in &trace.ticks[index - 1].ops {
                reference.apply(op).map_err(|e| Failure::AtTick(index, e))?;
            }
        }
        if selected.is_none_or(|tick| tick == index) {
            let oracle = expected_pairs(&state, &mut expected, deadline, index)?;
            actual.clear();
            let counts = reference
                .enumerate(&mut actual, deadline)
                .map_err(|e| Failure::AtTick(index, e))?;
            require_exact(&state, expected.as_slice(), &actual, counts, index)?;
            snapshot(&state, trace, index);
            println!(
                "verified,tick={index},considered={},ineligible={},disjoint={},raw={},accepted={},pair_digest={:#018x}",
                field(oracle.considered),
                field(oracle.ineligible),
                field(oracle.disjoint),
                counts.raw,
                counts.accepted,
                pair_digest(expected.as_slice())
            );
        }
    }
    Ok(())
}

struct Expected {
    pairs: Vec<Pair>,
    digest: u64,
}

fn prepare(trace: &Trace, deadline: &Deadline) -> Result<Vec<Expected>, Failure> {
    let mut state = initial(trace)?;
    let mut expected = Vec::with_capacity(trace.ticks.len());
    let mut output = Output::default();
    let mut kept = 0;
    snapshot(&state, trace, 0);
    for index in 1..=trace.ticks.len() {
        apply_state(trace, &mut state, index, deadline)?;
        expected_pairs(&state, &mut output, deadline, index)?;
        kept += output.as_slice().len();
        if kept > MAX_EXPECTED_PAIRS {
            return Err(Failure::AtTick(
                index,
                Error::Limit("retained oracle pairs"),
            ));
        }
        expected.push(Expected {
            pairs: output.as_slice().to_vec(),
            digest: pair_digest(output.as_slice()),
        });
        snapshot(&state, trace, index);
    }
    println!(
        "oracle_storage,exact_pairs_retained={kept},pair_bytes={}",
        kept * size_of::<Pair>()
    );
    Ok(expected)
}

fn observe<C: Candidate>(
    trace: &Trace,
    repeats: usize,
    deadline: &Deadline,
) -> Result<(), Failure> {
    let expected = prepare(trace, deadline)?;
    println!(
        "sample_columns,pass,tick,live,remove_ops,insert_ops,bounds_ops,policy_ops,remove_ns,insert_ns,bounds_ns,policy_ns,pairs_ns,tick_ns,considered,ineligible,disjoint,raw,accepted,raw_density,accepted_density,proxy_live_bytes,proxy_reserved_bytes,index_reserved_bytes,scratch_reserved_bytes,output_live_bytes,output_reserved_bytes,trace_reserved_bytes,state_digest,pair_digest"
    );
    let mut samples: [Vec<u128>; 6] =
        std::array::from_fn(|_| Vec::with_capacity(repeats * trace.ticks.len()));
    let mut builds = Vec::with_capacity(repeats);
    for pass in 0..repeats + WARMUP_PASSES {
        deadline.check()?;
        let mut state = initial(trace)?;
        let start = Instant::now();
        let mut candidate = C::build(&trace.initial)?;
        let build = start.elapsed().as_nanos();
        let measuring = pass >= WARMUP_PASSES;
        let mut output = Output::default();
        if measuring {
            builds.push(build);
            println!("build,pass={},ns={build}", pass + 1 - WARMUP_PASSES);
        }
        for (i, (tick, oracle)) in trace.ticks.iter().zip(&expected).enumerate() {
            let index = i + 1;
            apply_state(trace, &mut state, index, deadline)?;
            let (elapsed, counts) = measure_tick(&mut candidate, tick, &mut output, deadline)
                .map_err(|e| Failure::AtTick(index, e))?;
            require_exact(&state, &oracle.pairs, &output, counts, index)?;
            if measuring {
                for (samples, elapsed) in samples.iter_mut().zip(elapsed) {
                    samples.push(elapsed);
                }
                let pass = pass + 1 - WARMUP_PASSES;
                let memory = candidate.memory();
                let [remove, insert, bounds, policy] = tick.groups;
                let [t0, t1, t2, t3, t4, t5] = elapsed;
                let total = unordered_pairs(tick.live as u64).unwrap();
                let density = |count| {
                    if total == 0 {
                        0.0
                    } else {
                        count as f64 / total as f64
                    }
                };
                println!(
                    "sample,{pass},{index},{},{remove},{insert},{bounds},{policy},{t0},{t1},{t2},{t3},{t4},{t5},{},{},{},{},{},{:.9},{:.9},{},{},{},{},{},{},{},{:#018x},{:#018x}",
                    tick.live,
                    field(counts.considered),
                    field(counts.ineligible),
                    field(counts.disjoint),
                    counts.raw,
                    counts.accepted,
                    density(counts.raw),
                    density(counts.accepted as u64),
                    memory.live_proxy_bytes,
                    memory.reserved_proxy_bytes,
                    memory.index_bytes,
                    memory.scratch_bytes,
                    size_of_val(output.as_slice()),
                    output.reserved_bytes(),
                    trace.reserved_bytes(),
                    tick.digest,
                    oracle.digest,
                );
                for (name, count) in candidate.diagnostics() {
                    println!("diagnostic,{pass},{index},{name},{count}");
                }
            }
        }
    }
    println!("stats_columns,phase,samples,min_ns,max_ns,mean_ns,median_ns,p95_ns,p99_ns");
    report_stats("build", &mut builds);
    for (stage, data) in STAGES.into_iter().zip(&mut samples) {
        report_stats(stage, data);
    }
    Ok(())
}

fn expected_pairs(
    state: &State,
    output: &mut Output,
    deadline: &Deadline,
    tick: usize,
) -> Result<Counts, Failure> {
    let live = state.iter().collect::<Vec<_>>();
    output.clear();
    reference::enumerate(&live, output, deadline).map_err(|e| Failure::AtTick(tick, e))
}

fn require_exact(
    state: &State,
    expected: &[Pair],
    actual: &Output,
    counts: Counts,
    tick: usize,
) -> Result<(), Failure> {
    let faults = compare(state, expected, actual.as_slice(), counts);
    if faults.clean() {
        Ok(())
    } else {
        Err(Failure::Pairs(tick, Box::new(faults)))
    }
}

fn field<T: fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |v| v.to_string())
}

fn report_stats(stage: &str, data: &mut [u128]) {
    if let Some(s) = aggregate(data) {
        println!(
            "stats,{stage},{},{},{},{:.1},{:.1},{},{}",
            s.n,
            s.min,
            s.max,
            s.mean,
            s.median,
            field(s.p95),
            field(s.p99)
        );
    }
}

fn snapshot(state: &State, trace: &Trace, tick: usize) {
    let mut counts = [0; 3];
    let (mut sensors, mut sum) = (0, 0.0);
    let (mut min_extent, mut max_extent) = (f64::INFINITY, 0.0_f64);
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for proxy in state.iter() {
        counts[proxy.policy.kind as usize] += 1;
        sensors += usize::from(proxy.policy.sensor);
        let (low, high) = (proxy.bounds.min(), proxy.bounds.max());
        let extent = (high - low).max_abs();
        min_extent = min_extent.min(extent);
        max_extent = max_extent.max(extent);
        sum += extent;
        for axis in 0..2 {
            min[axis] = min[axis].min(low.component(axis));
            max[axis] = max[axis].max(high.component(axis));
        }
    }
    let n = state.len();
    let (x, y, mean) = if n > 0 {
        (max[0] - min[0], max[1] - min[1], sum / n as f64)
    } else {
        min_extent = 0.0;
        (0.0, 0.0, 0.0)
    };
    let [s, k, d] = counts;
    let (groups, digest) = if tick == 0 {
        ([0; 4], trace.initial_digest)
    } else {
        let entry = &trace.ticks[tick - 1];
        (entry.groups, entry.digest)
    };
    let [remove, insert, bounds, policy] = groups;
    println!(
        "snapshot,{tick},{n},{s},{k},{d},{sensors},{x:.8},{y:.8},{min_extent:.8},{mean:.8},{max_extent:.8},{remove},{insert},{bounds},{policy},{digest:#018x},{},{}",
        state.reserved_bytes(),
        trace.reserved_bytes()
    );
}
