use super::{Limit, Report, Run, Settings, available, csv_field, ms, statistics};
use crate::verify::verify_measured_state;
use crate::workload::WorkloadDescriptors;
use crate::{Config, Scenario, Work, World, verify, verify_lifecycle};
use std::hint::black_box;
use std::io::{self, Write};
use std::time::{Duration, Instant};

pub const V2_MAX_SAMPLES: usize = 100_000;
pub const V2_MAX_VERIFY_STEPS: usize = 1_000;
const FULL_STATE_ENTITY_LIMIT: usize = 100_000;
const PREFLIGHT_ENTITY_SNAPSHOTS: usize = 1_000_000;
const REPLAY_ENTITY_STEPS: usize = 20_000_000;
const MEASUREMENT_MODE: &str = "individual-step";
const ENTITY_LIMIT_REASON: &str = "population exceeds 100000 full-state entity limit";
const REPLAY_LIMIT_REASON: &str = "actual steps exceed 20000000 entity-step replay budget";

impl Settings {
    pub fn validate_v2(self) -> Result<(), String> {
        self.validate_with_sample_limit(V2_MAX_SAMPLES)
    }
}

#[derive(Clone, Debug)]
pub struct V2Options {
    pub verify_steps: usize,
    pub machine_control: String,
    pub keep_samples: bool,
}

impl Default for V2Options {
    fn default() -> Self {
        Self {
            verify_steps: 20,
            machine_control: "uncontrolled".into(),
            keep_samples: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preflight {
    steps: usize,
    scope: &'static str,
    reason: &'static str,
}

impl Preflight {
    fn plan(entities: usize, requested: usize) -> Self {
        if entities > FULL_STATE_ENTITY_LIMIT {
            return Self {
                steps: 0,
                scope: "lifecycle-only",
                reason: ENTITY_LIMIT_REASON,
            };
        }

        let steps = requested.min(PREFLIGHT_ENTITY_SNAPSHOTS / entities - 1);
        if steps == requested {
            Self {
                steps,
                scope: "full-state",
                reason: "",
            }
        } else {
            Self {
                steps,
                scope: "reduced-full-state",
                reason: "requested steps exceed 1000000 entity-snapshot preflight budget",
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FinalState {
    Passed { warmup: usize, measured: usize },
    Skipped(&'static str),
}

impl FinalState {
    fn fields(self) -> (&'static str, &'static str, usize, usize) {
        match self {
            Self::Passed { warmup, measured } => ("passed", "", warmup, measured),
            Self::Skipped(reason) => ("skipped", reason, 0, 0),
        }
    }
}

#[derive(Debug)]
struct RunContext {
    final_state: FinalState,
    descriptors: WorkloadDescriptors,
}

#[derive(Debug)]
pub struct V2Report {
    base: Report,
    options: V2Options,
    preflight: Preflight,
    contexts: Vec<RunContext>,
    samples: Option<Vec<Vec<Duration>>>,
}

/// Runs protocol v2 with unbatched legacy sample boundaries. Each permitted
/// final-state replay starts only after the actual measured repeat has ended.
pub fn benchmark_v2<W: World>(
    config: Config,
    settings: Settings,
    options: V2Options,
) -> Result<V2Report, String> {
    config.validate()?;
    settings.validate_v2()?;
    if options.verify_steps > V2_MAX_VERIFY_STEPS {
        return Err(format!(
            "verification steps must be in 0..={V2_MAX_VERIFY_STEPS}"
        ));
    }

    let preflight = Preflight::plan(config.entities, options.verify_steps);
    let preflight_result = if preflight.scope == "lifecycle-only" {
        verify_lifecycle::<W>(config.seed)
    } else {
        verify::<W>(config, preflight.steps)
    };
    preflight_result.map_err(|error| format!("preflight verification failed: {error}"))?;

    let mut runs = Vec::with_capacity(settings.repeats);
    let mut contexts = Vec::with_capacity(settings.repeats);
    let mut samples = options
        .keep_samples
        .then(|| Vec::with_capacity(settings.repeats));
    for repeat in 1..=settings.repeats {
        let (run, context, timings) = measure_repeat::<W>(config, settings)
            .map_err(|error| format!("repeat {repeat}: {error}"))?;
        runs.push(run);
        contexts.push(context);
        if let Some(samples) = &mut samples {
            samples.push(timings);
        }
    }

    Ok(V2Report {
        base: Report {
            implementation: W::NAME,
            config,
            settings,
            runs,
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            cpu: std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unavailable".into()),
            logical_cpus: std::thread::available_parallelism().ok().map(usize::from),
        },
        options,
        preflight,
        contexts,
        samples,
    })
}

fn measure_repeat<W: World>(
    config: Config,
    settings: Settings,
) -> Result<(Run, RunContext, Vec<Duration>), String> {
    let started = Instant::now();
    let mut scenario = Scenario::<W>::new(config)?;
    let setup = started.elapsed();

    let max_samples = match settings.limit {
        Limit::Iterations(n) => n,
        Limit::Duration(_) => V2_MAX_SAMPLES,
    };
    let replay_limit = if config.entities <= FULL_STATE_ENTITY_LIMIT {
        REPLAY_ENTITY_STEPS / config.entities
    } else {
        0
    };
    let checksum_limit = replay_limit.min(settings.warmup + max_samples);
    let mut replay_checksums = Vec::with_capacity(checksum_limit);
    let mut remember_checksum = |work: Work| {
        if replay_checksums.len() < checksum_limit {
            replay_checksums.push(work.checksum);
        }
    };

    for _ in 0..settings.warmup {
        let work = black_box(scenario.step()?);
        config.check_work(work)?;
        remember_checksum(work);
    }

    let mut timings = Vec::with_capacity(max_samples);
    let mut checksum = 0_u64;
    let wall = Instant::now();
    let mut work_per_sample = Work::default();
    while timings.len() < max_samples {
        let start = Instant::now();
        let work = scenario.step();
        let elapsed = start.elapsed();
        black_box(scenario.world());
        let work = black_box(work?);
        config.check_work(work)?;
        remember_checksum(work);
        checksum = checksum.wrapping_add(work.checksum);
        work_per_sample = Work {
            checksum: 0,
            ..work
        };
        timings.push(elapsed);
        if let Limit::Duration(duration) = settings.limit
            && wall.elapsed() >= duration
        {
            break;
        }
    }
    let measurement_wall = wall.elapsed();

    let memory = scenario.world().memory();
    if memory.live_entities != config.entities {
        return Err(format!(
            "expected {} live entities, got {}",
            config.entities, memory.live_entities,
        ));
    }

    let completed_steps = settings.warmup + timings.len();
    let final_state = if config.entities > FULL_STATE_ENTITY_LIMIT {
        FinalState::Skipped(ENTITY_LIMIT_REASON)
    } else if completed_steps > replay_limit {
        FinalState::Skipped(REPLAY_LIMIT_REASON)
    } else {
        verify_measured_state(&scenario, settings.warmup, &replay_checksums)
            .map_err(|error| format!("measured final-state verification failed: {error}"))?;
        FinalState::Passed {
            warmup: settings.warmup,
            measured: timings.len(),
        }
    };
    let descriptors = scenario.descriptors();

    let active_sample_time: Duration = timings.iter().sum();
    let seconds = active_sample_time.as_secs_f64();
    let operations_per_second = if seconds > 0.0 {
        work_per_sample.operations() as f64 * timings.len() as f64 / seconds
    } else {
        0.0
    };
    let run = Run {
        setup,
        measurement_wall,
        active_sample_time,
        sample_cap_reached: matches!(settings.limit, Limit::Duration(_))
            && timings.len() == V2_MAX_SAMPLES,
        timing: statistics(&timings).expect("validated limit yields at least one sample"),
        work_per_sample,
        checksum,
        operations_per_second,
        memory,
    };
    Ok((
        run,
        RunContext {
            final_state,
            descriptors,
        },
        timings,
    ))
}

impl V2Report {
    pub fn runs(&self) -> &[Run] {
        &self.base.runs
    }

    pub fn write_summary(&self, mut out: impl Write) -> io::Result<()> {
        let config = self.base.config;
        writeln!(
            out,
            "Protocol 2 | {} / {} / {} / {:?} / {} entities / seed {}",
            self.base.implementation,
            config.family.name(),
            config.variant(),
            config.layout,
            config.entities,
            config.seed,
        )?;
        writeln!(
            out,
            "{} | {} | {:?} access | {}% active | {}% churn | {}% affected",
            config.family.phase(),
            config.distribution(),
            config.access,
            config.active_percent,
            config.churn_percent,
            config.affected_percent,
        )?;
        writeln!(
            out,
            "Build {} on {}/{} | CPU {} | {} logical CPUs | control {}",
            self.base.build,
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.base.cpu,
            available(self.base.logical_cpus),
            self.options.machine_control,
        )?;
        writeln!(
            out,
            "Preflight {} | {} of {} requested verified steps plus lifecycle trace",
            self.preflight.scope, self.preflight.steps, self.options.verify_steps,
        )?;
        if !self.preflight.reason.is_empty() {
            writeln!(out, "  coverage limit: {}", self.preflight.reason)?;
        }
        writeln!(
            out,
            "{MEASUREMENT_MODE} samples | {} warm-up steps | {:?} | {} repeats | cap {V2_MAX_SAMPLES} per repeat",
            self.base.settings.warmup, self.base.settings.limit, self.base.settings.repeats,
        )?;

        for (index, (run, context)) in self.runs().iter().zip(&self.contexts).enumerate() {
            let time = run.timing;
            let (status, reason, warmup, measured) = context.final_state.fields();
            writeln!(
                out,
                "Run {} | {} samples | setup {:.3} ms | measured wall {:.3} ms | sample sum {:.3} ms | sample cap {}",
                index + 1,
                time.count,
                ms(run.setup),
                ms(run.measurement_wall),
                ms(run.active_sample_time),
                run.sample_cap_reached,
            )?;
            writeln!(
                out,
                "  ms mean {:.6} median {:.6} p95 {:.6} p99 {:.6} min {:.6} max {:.6} | {:.0} operations/s",
                time.mean_ms,
                time.median_ms,
                time.p95_ms,
                time.p99_ms,
                time.min_ms,
                time.max_ms,
                run.operations_per_second,
            )?;
            writeln!(
                out,
                "  work/sample {:?} | total operations {} | measured checksum {}",
                run.work_per_sample,
                total(run.work_per_sample.operations(), time.count),
                run.checksum,
            )?;
            match context.final_state {
                FinalState::Passed { .. } => writeln!(
                    out,
                    "  final measured-state verification {status} | replayed {warmup} warm-up and {measured} measured steps",
                )?,
                FinalState::Skipped(_) => {
                    writeln!(
                        out,
                        "  final measured-state verification {status} | {reason}"
                    )?;
                }
            }
            let descriptors = &context.descriptors;
            if let Some(populated) = descriptors.populated_signatures {
                writeln!(
                    out,
                    "  logical recipe signatures populated {populated}, matching {}, encountered {} | matching entities {}",
                    available(descriptors.matching_signatures),
                    available(descriptors.encountered_signatures),
                    available(descriptors.matching_entities),
                )?;
            }
            if let Some(indices) = descriptors.trace_indices {
                writeln!(
                    out,
                    "  pre-generated access trace {indices} indices / {} lanes",
                    config.trace_lanes,
                )?;
            }
            writeln!(
                out,
                "  memory estimate {} reserved bytes, {} live payload bytes, {:.2} reserved bytes/live entity",
                run.memory.reserved(),
                run.memory.live_payload,
                run.memory.reserved() as f64 / run.memory.live_entities as f64,
            )?;
        }
        Ok(())
    }

    pub fn write_csv(&self, out: impl Write) -> io::Result<()> {
        self.base.write_csv_with(
            out,
            concat!(
                ",protocol_version,workload_variant,measurement_mode,machine_control,sample_limit",
                ",requested_verify_steps,preflight_scope,preflight_reason",
                ",final_state_verification,final_state_reason,replayed_warmup_steps,replayed_measured_steps",
                ",configured_signatures,populated_signatures,matching_signatures,matching_entities,encountered_signatures",
                ",affected_percent,trace_lanes,trace_indices",
                ",total_visited,total_lookups,total_hits,total_writes,total_inserted,total_removed,total_spawned,total_despawned,total_operations",
            ),
            |index, run| {
                let config = self.base.config;
                let context = &self.contexts[index];
                let (status, reason, warmup, measured) = context.final_state.fields();
                let descriptors = &context.descriptors;
                let correctness = if self.preflight.scope == "full-state" && status == "passed" {
                    "passed"
                } else {
                    "reduced-coverage"
                };
                let mut fields = vec![
                    "2".into(),
                    config.variant().into(),
                    MEASUREMENT_MODE.into(),
                    self.options.machine_control.clone(),
                    V2_MAX_SAMPLES.to_string(),
                    self.options.verify_steps.to_string(),
                    self.preflight.scope.into(),
                    self.preflight.reason.into(),
                    status.into(),
                    reason.into(),
                    warmup.to_string(),
                    measured.to_string(),
                    config.signatures.to_string(),
                    available(descriptors.populated_signatures),
                    available(descriptors.matching_signatures),
                    available(descriptors.matching_entities),
                    available(descriptors.encountered_signatures),
                    config.affected_percent.to_string(),
                    config.trace_lanes.to_string(),
                    available(descriptors.trace_indices),
                ];
                let work = run.work_per_sample;
                fields.extend([
                    work.visited, work.lookups, work.hits, work.writes, work.inserted,
                    work.removed, work.spawned, work.despawned, work.operations(),
                ].map(|count| total(count, run.timing.count).to_string()));
                (correctness, self.preflight.steps, fields)
            },
        )
    }

    pub fn write_samples_csv(&self, mut out: impl Write) -> io::Result<()> {
        let samples = self.samples.as_ref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "sample timings were not retained",
            )
        })?;
        writeln!(
            out,
            "protocol_version,measurement_mode,implementation,workload,workload_variant,layout,seed,entities,machine_control,repeat,sample,elapsed_ns",
        )?;
        let config = self.base.config;
        let control = csv_field(&self.options.machine_control);
        for (repeat, samples) in samples.iter().enumerate() {
            for (index, sample) in samples.iter().enumerate() {
                writeln!(
                    out,
                    "2,{MEASUREMENT_MODE},{},{},{},{:?},{},{},{},{},{},{}",
                    self.base.implementation,
                    config.family.name(),
                    config.variant(),
                    config.layout,
                    config.seed,
                    config.entities,
                    control,
                    repeat + 1,
                    index + 1,
                    sample.as_nanos(),
                )?;
            }
        }
        Ok(())
    }
}

fn total(per_sample: usize, samples: usize) -> u64 {
    per_sample as u64 * samples as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Component, Components, EditError, Entity, Family, Kernel, Kind, Memory, Position, Query,
        ReferenceWorld,
    };

    #[test]
    fn v2_preserves_legacy_limits_and_bounds_preflight() {
        let mut settings = Settings {
            limit: Limit::Iterations(V2_MAX_SAMPLES),
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
        assert!(settings.validate_v2().is_ok());
        settings.limit = Limit::Iterations(V2_MAX_SAMPLES + 1);
        assert!(settings.validate_v2().is_err());
        settings.limit = Limit::Duration(Duration::from_millis(24));
        assert!(settings.validate_v2().is_err());
        assert_eq!(Preflight::plan(1_000, 20).steps, 20);
        let limited = Preflight::plan(FULL_STATE_ENTITY_LIMIT, 20);
        assert_eq!((limited.steps, limited.scope), (9, "reduced-full-state"));
        let large = Preflight::plan(FULL_STATE_ENTITY_LIMIT + 1, 20);
        assert_eq!((large.steps, large.scope), (0, "lifecycle-only"));
        assert_eq!(large.reason, ENTITY_LIMIT_REASON);
    }

    #[test]
    fn v2_retains_per_repeat_samples_and_replays_actual_step_counts() {
        let report = benchmark_v2::<ReferenceWorld>(
            Config {
                entities: 20,
                family: Family::Particles,
                ..Config::default()
            },
            Settings {
                warmup: 2,
                limit: Limit::Iterations(4),
                repeats: 2,
            },
            V2Options {
                verify_steps: 5,
                keep_samples: true,
                ..V2Options::default()
            },
        )
        .unwrap();
        assert_eq!(report.preflight.steps, 5);
        assert_eq!(report.runs().len(), 2);
        for (run, context) in report.runs().iter().zip(&report.contexts) {
            assert_eq!(run.timing.count, 4);
            assert_eq!(run.work_per_sample.visited, 20);
            assert_eq!(run.work_per_sample.spawned, 2);
            assert_eq!(run.work_per_sample.despawned, 2);
            assert_eq!(
                context.final_state,
                FinalState::Passed {
                    warmup: 2,
                    measured: 4
                }
            );
        }
        let mut output = Vec::new();
        report.write_csv(&mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert_eq!(output.lines().count(), 3);
        assert!(output.contains("protocol_version,workload_variant,measurement_mode"));
        assert!(output.contains(",passed,5,2,iterations,4,"));
        let mut samples = Vec::new();
        report.write_samples_csv(&mut samples).unwrap();
        let samples = String::from_utf8(samples).unwrap();
        assert_eq!(samples.lines().count(), 9);
        assert!(
            samples
                .lines()
                .next()
                .unwrap()
                .ends_with("repeat,sample,elapsed_ns")
        );
        assert!(
            samples
                .lines()
                .last()
                .unwrap()
                .contains(",uncontrolled,2,4,")
        );
    }

    #[test]
    fn v2_detects_drift_after_preflight_in_the_measured_world() {
        let error = benchmark_v2::<DriftAfterPreflight>(
            Config {
                entities: 20,
                ..Config::default()
            },
            Settings {
                warmup: 2,
                limit: Limit::Iterations(4),
                repeats: 1,
            },
            V2Options {
                verify_steps: 3,
                ..V2Options::default()
            },
        )
        .unwrap_err();
        assert!(error.contains("repeat 1: measured final-state verification failed"));
        assert!(error.contains("logical entity 0 Position mismatch"));
    }

    /// It returns all the right work counts but changes a live value during
    /// the measured verification target, after the three-step preflight.
    #[derive(Default)]
    struct DriftAfterPreflight {
        reference: ReferenceWorld,
        first: Option<Entity>,
        steps: usize,
    }

    impl World for DriftAfterPreflight {
        const NAME: &'static str = "test-drift";

        fn spawn(&mut self, components: Components) -> Option<Entity> {
            let entity = self.reference.spawn(components)?;
            self.first.get_or_insert(entity);
            Some(entity)
        }

        fn despawn(&mut self, entity: Entity) -> bool {
            self.reference.despawn(entity)
        }

        fn is_alive(&self, entity: Entity) -> bool {
            self.reference.is_alive(entity)
        }

        fn insert(
            &mut self,
            entity: Entity,
            value: Component,
        ) -> Result<Option<Component>, EditError> {
            self.reference.insert(entity, value)
        }

        fn remove(&mut self, entity: Entity, kind: Kind) -> Result<Option<Component>, EditError> {
            self.reference.remove(entity, kind)
        }

        fn get(&self, entity: Entity, kind: Kind) -> Option<Component> {
            self.reference.get(entity, kind)
        }

        fn for_each_match(&self, query: Query, visit: impl FnMut(Entity)) {
            self.reference.for_each_match(query, visit);
        }

        fn execute(&mut self, kernel: Kernel, expired: &mut Vec<Entity>) -> (usize, u64) {
            let work = self.reference.execute(kernel, expired);
            self.steps += 1;
            if self.steps == 4 {
                self.reference
                    .insert(
                        self.first.unwrap(),
                        Component::Position(Position([1000.0, 0.0])),
                    )
                    .unwrap();
            }
            work
        }

        fn memory(&self) -> Memory {
            self.reference.memory()
        }
    }
}
