use std::fmt;
use std::mem::size_of;
use std::time::{Duration, Instant};

use crate::contract::{
    Candidate, Change, Counts, Deadline, Error, MAX_EXAMINATIONS, MAX_EXPECTED_PAIRS, Output, Pair,
    unordered_pairs,
};
use crate::grid::{Grid, GridSettings};
use crate::reference::{self, Reference};
use crate::state::{Digest, State};
use crate::sweep::{AxisPolicy, Sweep, SweepSettings};
use crate::timing::{STAGES, aggregate, measure_tick};
use crate::trace::{Density, Family, Recipe, Trace};
use crate::tree::{BuildPolicy, Tree, TreeSettings};
use crate::verify::{self, Faults, MAX_NEIGHBOR_CHECKS, MAX_SAMPLED, compare, pair_digest};

const DEFAULT_SEED: u64 = 12345;
const MAX_REPEATS: usize = 12;
const WARMUP_PASSES: usize = 1;
const WALL_SECONDS: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Inspect,
    Preflight,
    Verify(Option<usize>),
    Sample {
        tick: Option<usize>,
        count: usize,
        seed: u64,
    },
    Observe(usize),
    ObserveSampled {
        repeats: usize,
        count: usize,
        seed: u64,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Algorithm {
    Reference,
    Grid(GridSettings),
    Sweep(SweepSettings),
    Tree(TreeSettings),
}

impl Algorithm {
    pub fn flags(self) -> String {
        match self {
            Self::Reference => "--candidate reference".to_owned(),
            Self::Grid(s) => format!("--candidate grid --cell {} --large {}", s.cell, s.large),
            Self::Sweep(s) => format!(
                "--candidate sweep --axis {} --repair {}",
                s.axis.name(),
                s.repair
            ),
            Self::Tree(s) => format!(
                "--candidate tree --margin {} --relative {} --tree-build {}",
                s.margin,
                s.relative,
                s.build.name()
            ),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub recipe: Recipe,
    pub mode: Mode,
    pub algorithm: Algorithm,
}

pub const USAGE: &str = "broadphase [inspect|preflight|verify|sample|observe|observe-sampled] [WORKLOAD COUNT TICKS SEED [fixed|expanding [CONTROL]]] [FLAGS]\n\
    Default: verify sparse-still 100 4 12345 expanding\n\
    verify/sample CONTROL selects one tick (0 is a separate initial check); default checks all.\n\
    observe/observe-sampled CONTROL sets passes (1-12, default 3) after one warm-up.\n\
    inspect replays state without pairs and accepts no CONTROL.\n\
    preflight checks exact oracle storage and work without measuring a candidate.\n\
    --candidate reference|grid|sweep|tree  [grid: --cell M --large N] [sweep: --axis x|y|adaptive --repair N]\n\
    tree: --margin M --relative F --tree-build baseline|spatial (baseline default).\n\
    sample/observe-sampled require an optimized candidate; --samples N (1-128), --audit-seed U64.\n\
    observe-sampled checks neighborhoods at the first and last normal ticks of each pass.";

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
        let flags_start = args
            .iter()
            .position(|s| s.starts_with("--"))
            .unwrap_or(args.len());
        let (args, flags) = args.split_at(flags_start);
        let FlagOptions {
            algorithm,
            samples,
            audit_seed,
        } = parse_flags(flags)?;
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
            ("preflight", None) => Mode::Preflight,
            ("verify", selected) if selected.is_none_or(|tick| tick <= recipe.ticks) => {
                Mode::Verify(selected)
            }
            ("sample", selected)
                if !matches!(algorithm, Algorithm::Reference)
                    && selected.is_none_or(|tick| tick <= recipe.ticks) =>
            {
                Mode::Sample {
                    tick: selected,
                    count: samples.unwrap_or(24),
                    seed: audit_seed.unwrap_or(DEFAULT_SEED),
                }
            }
            ("observe", repeats) if repeats.is_none_or(|n| (1..=MAX_REPEATS).contains(&n)) => {
                Mode::Observe(repeats.unwrap_or(3))
            }
            ("observe-sampled", repeats)
                if !matches!(algorithm, Algorithm::Reference)
                    && repeats.is_none_or(|n| (1..=MAX_REPEATS).contains(&n)) =>
            {
                Mode::ObserveSampled {
                    repeats: repeats.unwrap_or(3),
                    count: samples.unwrap_or(24),
                    seed: audit_seed.unwrap_or(DEFAULT_SEED),
                }
            }
            _ => return Err(invalid),
        };
        if (samples.is_some() || audit_seed.is_some())
            && !matches!(mode, Mode::Sample { .. } | Mode::ObserveSampled { .. })
            || matches!(mode, Mode::Inspect | Mode::Preflight)
                && !matches!(algorithm, Algorithm::Reference)
        {
            return Err(invalid);
        }
        Ok(Self {
            recipe,
            mode,
            algorithm,
        })
    }

    pub fn reproduction(self, tick: usize) -> String {
        let recipe = self.recipe;
        if let Mode::ObserveSampled {
            repeats,
            count,
            seed,
        } = self.mode
        {
            return format!(
                "observe-sampled {} {} {} {} {} {repeats} {} --samples {count} --audit-seed {seed}",
                recipe.family.name(),
                recipe.count,
                recipe.ticks,
                recipe.seed,
                recipe.density.name(),
                self.algorithm.flags()
            );
        }
        let (mode, audit) = match self.mode {
            Mode::Sample { count, seed, .. } => {
                ("sample", format!(" --samples {count} --audit-seed {seed}"))
            }
            _ => ("verify", String::new()),
        };
        format!(
            "{mode} {} {} {} {} {} {tick} {}{audit}",
            recipe.family.name(),
            recipe.count,
            recipe.ticks,
            recipe.seed,
            recipe.density.name(),
            self.algorithm.flags()
        )
    }
}

struct FlagOptions {
    algorithm: Algorithm,
    samples: Option<usize>,
    audit_seed: Option<u64>,
}

fn parse_flags(flags: &[String]) -> Result<FlagOptions, Error> {
    let invalid = Error::BadConfig("invalid, repeated or incompatible flag");
    let (flags, remainder) = flags.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(invalid);
    }
    let mut chosen = "reference";
    let mut grid = GridSettings::default();
    let mut sweep = SweepSettings::default();
    let mut tree = TreeSettings::default();
    let mut samples = None;
    let mut audit_seed = None;
    let (mut grid_flags, mut sweep_flags, mut tree_flags) = (false, false, false);
    for (index, pair) in flags.iter().enumerate() {
        if flags[..index].iter().any(|prev| prev[0] == pair[0]) {
            return Err(invalid);
        }
        let v = pair[1].as_str();
        match pair[0].as_str() {
            "--candidate" => chosen = v,
            "--cell" => {
                grid_flags = true;
                grid.cell = v.parse().map_err(|_| invalid)?;
            }
            "--large" => {
                grid_flags = true;
                grid.large = v.parse().map_err(|_| invalid)?;
            }
            "--axis" => {
                sweep_flags = true;
                sweep.axis = match v {
                    "x" => AxisPolicy::X,
                    "y" => AxisPolicy::Y,
                    "adaptive" => AxisPolicy::Adaptive,
                    _ => return Err(invalid),
                };
            }
            "--repair" => {
                sweep_flags = true;
                sweep.repair = v.parse().map_err(|_| invalid)?;
            }
            "--margin" => {
                tree_flags = true;
                tree.margin = v.parse().map_err(|_| invalid)?;
            }
            "--relative" => {
                tree_flags = true;
                tree.relative = v.parse().map_err(|_| invalid)?;
            }
            "--tree-build" => {
                tree_flags = true;
                tree.build = match v {
                    "baseline" => BuildPolicy::Baseline,
                    "spatial" => BuildPolicy::Spatial,
                    _ => return Err(invalid),
                };
            }
            "--samples" => {
                let value = v.parse().map_err(|_| invalid)?;
                if !(1..=MAX_SAMPLED).contains(&value) {
                    return Err(invalid);
                }
                samples = Some(value);
            }
            "--audit-seed" => audit_seed = Some(v.parse().map_err(|_| invalid)?),
            _ => return Err(invalid),
        }
    }
    let algorithm = match chosen {
        "reference" if !grid_flags && !sweep_flags && !tree_flags => Algorithm::Reference,
        "grid" if !sweep_flags && !tree_flags => {
            grid.validate()?;
            Algorithm::Grid(grid)
        }
        "sweep" if !grid_flags && !tree_flags => {
            sweep.validate()?;
            Algorithm::Sweep(sweep)
        }
        "tree" if !grid_flags && !sweep_flags => {
            tree.validate()?;
            Algorithm::Tree(tree)
        }
        _ => return Err(invalid),
    };
    Ok(FlagOptions {
        algorithm,
        samples,
        audit_seed,
    })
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
        matches!(config.algorithm, Algorithm::Reference),
        std::iter::once(trace.initial.len()).chain(trace.ticks.iter().map(|tick| tick.live)),
    )?;
    let planned_neighborhood = neighborhood_work(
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
        "algorithm,settings={},planned_neighborhood_comparisons={planned_neighborhood}",
        config.algorithm.flags()
    );
    println!("trace_order,digest={:#018x}", operation_digest(&trace));
    println!(
        "snapshot_columns,tick,live,static,kinematic,dynamic,sensors,aabb_world_span_x_m,aabb_world_span_y_m,max_extent_min_m,max_extent_mean_m,max_extent_max_m,remove_ops,insert_ops,bounds_ops,policy_ops,state_digest,authoritative_reserved_bytes,trace_reserved_bytes"
    );
    if config.mode == Mode::Inspect {
        inspect(&trace, &deadline)?;
    } else if config.mode == Mode::Preflight {
        prepare(&trace, &deadline, true, true)?;
    } else {
        match config.algorithm {
            Algorithm::Reference => run_candidate::<Reference>(&trace, config.mode, (), &deadline)?,
            Algorithm::Grid(settings) => {
                run_candidate::<Grid>(&trace, config.mode, settings, &deadline)?
            }
            Algorithm::Sweep(settings) => {
                run_candidate::<Sweep>(&trace, config.mode, settings, &deadline)?
            }
            Algorithm::Tree(settings) => {
                run_candidate::<Tree>(&trace, config.mode, settings, &deadline)?
            }
        }
    }
    deadline.check()?;
    println!("complete,wall_ns={}", start.elapsed().as_nanos());
    Ok(())
}

fn operation_digest(trace: &Trace) -> u64 {
    let mut digest = Digest::new();
    for tick in &trace.ticks {
        digest.write(tick.ops.len() as u64);
        for op in &tick.ops {
            let (tag, id) = match *op {
                Change::Remove(id) => (0, id),
                Change::Insert(proxy) => (1, proxy.id),
                Change::Bounds(id, _) => (2, id),
                Change::Policy(id, _) => (3, id),
            };
            digest.write(tag);
            digest.id(id);
        }
    }
    digest.finish()
}

fn run_candidate<C: Candidate>(
    trace: &Trace,
    mode: Mode,
    settings: C::Settings,
    deadline: &Deadline,
) -> Result<(), Failure> {
    match mode {
        Mode::Observe(_) | Mode::ObserveSampled { .. } => {
            observe::<C>(trace, mode, settings, deadline)
        }
        Mode::Verify(_) | Mode::Sample { .. } => verify_run::<C>(trace, mode, settings, deadline),
        Mode::Inspect | Mode::Preflight => unreachable!(),
    }
}

// Charge the independent exact oracle and every actual reference enumeration.
// Optimized pair visits and sampled-neighborhood checks have separate limits.
pub fn reference_work(
    mode: Mode,
    reference: bool,
    populations: impl Iterator<Item = usize>,
) -> Result<u64, Error> {
    let mut total = 0_u64;
    for (i, n) in populations.enumerate() {
        let passes = match mode {
            Mode::Inspect | Mode::Sample { .. } | Mode::ObserveSampled { .. } => 0,
            Mode::Preflight => u64::from(i > 0),
            Mode::Verify(pick) => {
                let oracle = u64::from(pick.is_none_or(|tick| i == tick));
                let actual = reference && pick.is_none_or(|tick| i == tick || i > 0 && i < tick);
                oracle + u64::from(actual)
            }
            Mode::Observe(repeats) if i > 0 => {
                if reference {
                    (repeats as u64)
                        .checked_add(WARMUP_PASSES as u64 + 1)
                        .ok_or(Error::Limit("reference passes"))?
                } else {
                    1
                }
            }
            Mode::Observe(_) => 0,
        };
        if passes != 0 {
            let work = unordered_pairs(n as u64).and_then(|count| count.checked_mul(passes));
            total = work
                .and_then(|count| total.checked_add(count))
                .filter(|&count| count <= MAX_EXAMINATIONS)
                .ok_or(Error::Limit("reference examinations for complete run"))?;
        }
    }
    Ok(total)
}

pub fn neighborhood_work(
    mode: Mode,
    populations: impl Iterator<Item = usize>,
) -> Result<u64, Error> {
    let (count, passes) = match mode {
        Mode::Sample { count, .. } => (count, 1),
        Mode::ObserveSampled { repeats, count, .. } => (
            count,
            (repeats as u64)
                .checked_add(WARMUP_PASSES as u64)
                .ok_or(Error::Limit("sampled passes"))?,
        ),
        _ => return Ok(0),
    };
    let mut total = 0_u64;
    let mut populations = populations.enumerate().peekable();
    while let Some((i, n)) = populations.next() {
        let checked = match mode {
            Mode::Sample { tick, .. } => tick.is_none_or(|tick| i == tick),
            _ => i == 1 || i > 0 && populations.peek().is_none(),
        };
        if checked {
            total = (count.min(n) as u64)
                .checked_mul(n.saturating_sub(1) as u64)
                .and_then(|work| work.checked_mul(passes))
                .and_then(|work| total.checked_add(work))
                .filter(|&work| work <= MAX_NEIGHBOR_CHECKS)
                .ok_or(Error::Limit("sampled neighborhood comparisons"))?;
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

pub(crate) fn verify_run<C: Candidate>(
    trace: &Trace,
    mode: Mode,
    settings: C::Settings,
    deadline: &Deadline,
) -> Result<(), Failure> {
    let selected = match mode {
        Mode::Verify(tick) | Mode::Sample { tick, .. } => tick,
        _ => unreachable!(),
    };
    let mut state = initial(trace)?;
    let mut candidate = C::configured(&trace.initial, settings)?;
    let (mut expected, mut actual) = (Output::default(), Output::default());
    let first = usize::from(selected.is_some_and(|tick| tick > 0));
    for index in first..=selected.unwrap_or(trace.ticks.len()) {
        apply_state(trace, &mut state, index, deadline)?;
        if index != 0 {
            for &op in &trace.ticks[index - 1].ops {
                candidate.apply(op).map_err(|e| Failure::AtTick(index, e))?;
            }
        }
        actual.clear();
        let counts = candidate
            .enumerate(&mut actual, deadline)
            .map_err(|e| Failure::AtTick(index, e))?;
        candidate
            .validate(&state)
            .map_err(|e| Failure::AtTick(index, e))?;
        let selected_here = selected.is_none_or(|tick| tick == index);
        if selected_here && matches!(mode, Mode::Verify(_)) {
            let oracle = expected_pairs(&state, &mut expected, deadline, index)?;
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
        } else {
            let (keys, faults) = verify::inspect(&state, actual.as_slice(), counts);
            require_clean(faults, index)?;
            if let Mode::Sample { count, seed, .. } = mode
                && selected_here
            {
                let audit = audit_neighborhoods(&state, &keys, (count, seed), index, deadline)?;
                snapshot(&state, trace, index);
                println!("sampled,tick={index},{audit}");
            } else {
                println!("replayed,tick={index},coverage=soundness");
            }
        }
        // Tick zero is a separate analytical check. Start ordinary replay
        // without that enumeration, just like measured passes.
        if index == 0 && selected.is_none() {
            candidate = C::configured(&trace.initial, settings)?;
            actual = Output::default();
        }
    }
    Ok(())
}

fn audit_neighborhoods(
    state: &State,
    keys: &[Pair],
    (count, seed): (usize, u64),
    index: usize,
    deadline: &Deadline,
) -> Result<String, Failure> {
    let seed = seed ^ (index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let ids = verify::select(state, count, seed);
    let (comparisons, covered, faults) = verify::check_neighborhoods(state, &ids, keys, deadline)
        .map_err(|e| Failure::AtTick(index, e))?;
    require_clean(faults, index)?;
    let labels = ids
        .iter()
        .map(|id| format!("{}:{}", id.slot, id.generation))
        .collect::<Vec<_>>()
        .join("|");
    Ok(format!(
        "live={},seed={seed},ids={},comparisons={comparisons},covered_pairs={covered},final_pairs={},pair_digest={:#018x},selection={labels}",
        state.len(),
        ids.len(),
        keys.len(),
        pair_digest(keys)
    ))
}

struct Expected {
    pairs: Vec<Pair>,
    digest: u64,
}

fn prepare(
    trace: &Trace,
    deadline: &Deadline,
    exact: bool,
    preflight: bool,
) -> Result<Vec<Expected>, Failure> {
    let mut state = initial(trace)?;
    let mut expected = Vec::with_capacity(trace.ticks.len());
    let mut output = Output::default();
    let mut kept = 0;
    snapshot(&state, trace, 0);
    for index in 1..=trace.ticks.len() {
        apply_state(trace, &mut state, index, deadline)?;
        snapshot(&state, trace, index);
        if !exact {
            continue;
        }
        expected_pairs(&state, &mut output, deadline, index)?;
        let digest = pair_digest(output.as_slice());
        if preflight {
            println!(
                "oracle_tick,tick={index},accepted={},pair_digest={digest:#018x}",
                output.as_slice().len()
            );
        }
        kept += output.as_slice().len();
        if kept > MAX_EXPECTED_PAIRS {
            return Err(Failure::AtTick(
                index,
                Error::Limit("retained oracle pairs"),
            ));
        }
        expected.push(Expected {
            pairs: output.as_slice().to_vec(),
            digest,
        });
    }
    println!(
        "oracle_storage,exact_pairs_retained={kept},pair_bytes={}",
        kept * size_of::<Pair>()
    );
    Ok(expected)
}

fn observe<C: Candidate>(
    trace: &Trace,
    mode: Mode,
    settings: C::Settings,
    deadline: &Deadline,
) -> Result<(), Failure> {
    let (repeats, sampling) = match mode {
        Mode::Observe(repeats) => (repeats, None),
        Mode::ObserveSampled {
            repeats,
            count,
            seed,
        } => (repeats, Some((count, seed))),
        _ => unreachable!(),
    };
    let expected = prepare(trace, deadline, sampling.is_none(), false)?;
    if sampling.is_some() {
        println!(
            "coverage,sampled_ticks=1|{},soundness_and_integrity=all,exact_ticks=none",
            trace.ticks.len()
        );
    } else {
        println!("coverage,exact_ticks=1..{}", trace.ticks.len());
    }
    println!(
        "sample_columns,pass,tick,live,remove_ops,insert_ops,bounds_ops,policy_ops,remove_ns,insert_ns,bounds_ns,policy_ns,pairs_ns,tick_ns,considered,ineligible,disjoint,raw,accepted,raw_density,accepted_density,proxy_live_bytes,proxy_reserved_bytes,index_reserved_bytes,scratch_reserved_bytes,output_live_bytes,output_reserved_bytes,trace_reserved_bytes,state_digest,pair_digest,index_live_bytes,scratch_live_bytes"
    );
    let mut samples: [Vec<u128>; 6] =
        std::array::from_fn(|_| Vec::with_capacity(repeats * trace.ticks.len()));
    let mut builds = Vec::with_capacity(repeats);
    let mut first_ticks = Vec::with_capacity(repeats);
    let mut startups = Vec::with_capacity(repeats);
    for pass in 0..repeats + WARMUP_PASSES {
        deadline.check()?;
        let mut state = initial(trace)?;
        let start = Instant::now();
        let mut candidate = C::configured(&trace.initial, settings)?;
        let build = start.elapsed().as_nanos();
        let measuring = pass >= WARMUP_PASSES;
        let mut output = Output::default();
        if measuring {
            builds.push(build);
            println!("build,pass={},ns={build}", pass + 1 - WARMUP_PASSES);
            let memory = candidate.memory();
            println!(
                "build_memory,{},{},{},{},{},{},{}",
                pass + 1 - WARMUP_PASSES,
                memory.live_proxy_bytes,
                memory.reserved_proxy_bytes,
                memory.index_live_bytes,
                memory.index_bytes,
                memory.scratch_live_bytes,
                memory.scratch_bytes
            );
            report_diagnostics(&candidate, pass + 1 - WARMUP_PASSES, 0);
        }
        for (i, tick) in trace.ticks.iter().enumerate() {
            let index = i + 1;
            apply_state(trace, &mut state, index, deadline)?;
            let (elapsed, counts) = measure_tick(&mut candidate, tick, &mut output, deadline)
                .map_err(|e| Failure::AtTick(index, e))?;
            candidate
                .validate(&state)
                .map_err(|e| Failure::AtTick(index, e))?;
            let digest = if let Some(oracle) = expected.get(i) {
                require_exact(&state, &oracle.pairs, &output, counts, index)?;
                oracle.digest
            } else {
                let (keys, faults) = verify::inspect(&state, output.as_slice(), counts);
                require_clean(faults, index)?;
                if let Some(selection) = sampling
                    && (index == 1 || index == trace.ticks.len())
                {
                    let audit = audit_neighborhoods(&state, &keys, selection, index, deadline)?;
                    println!(
                        "sampled_observation,pass={},tick={index},{audit}",
                        pass + 1 - WARMUP_PASSES
                    );
                }
                pair_digest(&keys)
            };
            if measuring {
                for (samples, elapsed) in samples.iter_mut().zip(elapsed) {
                    samples.push(elapsed);
                }
                let pass = pass + 1 - WARMUP_PASSES;
                let memory = candidate.memory();
                let [remove, insert, bounds, policy] = tick.groups;
                let [t0, t1, t2, t3, t4, t5] = elapsed;
                if index == 1 {
                    first_ticks.push(t5);
                    startups.push(build + t5);
                    println!(
                        "startup,pass={pass},build_ns={build},first_tick_ns={t5},combined_ns={}",
                        build + t5
                    );
                }
                let total = unordered_pairs(tick.live as u64).unwrap();
                let density = |count| {
                    if total == 0 {
                        0.0
                    } else {
                        count as f64 / total as f64
                    }
                };
                println!(
                    "sample,{pass},{index},{},{remove},{insert},{bounds},{policy},{t0},{t1},{t2},{t3},{t4},{t5},{},{},{},{},{},{:.9},{:.9},{},{},{},{},{},{},{},{:#018x},{:#018x},{},{}",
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
                    digest,
                    memory.index_live_bytes,
                    memory.scratch_live_bytes,
                );
                report_diagnostics(&candidate, pass, index);
            }
        }
    }
    println!("stats_columns,phase,samples,min_ns,max_ns,mean_ns,median_ns,p95_ns,p99_ns");
    report_stats("build", &mut builds);
    report_stats("first_tick", &mut first_ticks);
    report_stats("build_plus_first", &mut startups);
    for (stage, data) in STAGES.into_iter().zip(&mut samples) {
        report_stats(stage, data);
    }
    Ok(())
}

fn report_diagnostics<C: Candidate>(candidate: &C, pass: usize, index: usize) {
    for (name, count) in candidate.diagnostics() {
        println!("diagnostic,{pass},{index},{name},{count}");
    }
    for (name, value) in candidate.quality() {
        println!("quality,{pass},{index},{name},{value:.9}");
    }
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
    require_clean(compare(state, expected, actual.as_slice(), counts), tick)
}

fn require_clean(faults: Faults, tick: usize) -> Result<(), Failure> {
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
