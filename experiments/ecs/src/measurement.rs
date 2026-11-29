use std::hint::black_box;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::{Config, Kind, Memory, Scenario, Work, World, verify};

mod v2;

pub use v2::*;

const MAX_SAMPLES: usize = 10_000;
const VERIFICATION_STEPS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Iterations(usize),
    Duration(Duration),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub warmup: usize,
    pub limit: Limit,
    pub repeats: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warmup: 3,
            limit: Limit::Iterations(20),
            repeats: 2,
        }
    }
}

impl Settings {
    pub fn validate(self) -> Result<(), String> {
        self.validate_with_sample_limit(MAX_SAMPLES)
    }

    fn validate_with_sample_limit(self, sample_limit: usize) -> Result<(), String> {
        if self.warmup > 1_000 || !(1..=20).contains(&self.repeats) {
            return Err("warm-up must be in 0..=1000 and repeats in 1..=20".into());
        }
        match self.limit {
            Limit::Iterations(n) if !(1..=sample_limit).contains(&n) => {
                Err(format!("iterations must be in 1..={sample_limit}"))
            }
            Limit::Duration(t)
                if !(Duration::from_millis(25)..=Duration::from_secs(30)).contains(&t) =>
            {
                Err("seconds must be in 0.025..=30".into())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Statistics {
    pub count: usize,
    pub mean_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub min_ms: f64,
    pub max_ms: f64,
}

pub fn statistics(samples: &[Duration]) -> Option<Statistics> {
    if samples.is_empty() {
        return None;
    }
    let mut ms: Vec<_> = samples
        .iter()
        .map(|duration| duration.as_secs_f64() * 1e3)
        .collect();
    ms.sort_unstable_by(f64::total_cmp);
    let count = ms.len();
    let rank = |p: usize| ms[(count * p).div_ceil(100) - 1];
    Some(Statistics {
        count,
        mean_ms: ms.iter().sum::<f64>() / count as f64,
        median_ms: (ms[(count - 1) / 2] + ms[count / 2]) * 0.5,
        p95_ms: rank(95),
        p99_ms: rank(99),
        min_ms: ms[0],
        max_ms: ms[count - 1],
    })
}

#[derive(Debug)]
pub struct Run {
    pub setup: Duration,
    pub measurement_wall: Duration,
    pub active_sample_time: Duration,
    pub sample_cap_reached: bool,
    pub timing: Statistics,
    pub work_per_sample: Work,
    pub checksum: u64,
    pub operations_per_second: f64,
    pub memory: Memory,
}

#[derive(Debug)]
pub struct Report {
    pub implementation: &'static str,
    pub config: Config,
    pub settings: Settings,
    pub runs: Vec<Run>,
    pub build: &'static str,
    pub cpu: String,
    pub logical_cpus: Option<usize>,
}

/// Runs correctness verification in separate worlds before warming and
/// measuring any timed repeat.
pub fn benchmark<W: World>(config: Config, settings: Settings) -> Result<Report, String> {
    config.validate()?;
    if config.variant() != "legacy" {
        return Err("this workload variant requires benchmark_v2".into());
    }
    settings.validate()?;
    verify::<W>(config, VERIFICATION_STEPS)?;
    let mut runs = Vec::with_capacity(settings.repeats);
    for _ in 0..settings.repeats {
        let started = Instant::now();
        let mut scenario = Scenario::<W>::new(config)?;
        let setup = started.elapsed();
        for _ in 0..settings.warmup {
            let work = black_box(scenario.step()?);
            config.check_work(work)?;
        }
        let max_samples = match settings.limit {
            Limit::Iterations(n) => n,
            Limit::Duration(_) => MAX_SAMPLES,
        };
        let mut samples = Vec::with_capacity(max_samples);
        let mut checksum = 0_u64;
        let wall = Instant::now();
        let mut work_per_sample = Work::default();
        while samples.len() < max_samples {
            let start = Instant::now();
            let work = scenario.step();
            let elapsed = start.elapsed();
            black_box(scenario.world());
            let work = black_box(work?);
            config.check_work(work)?;
            checksum = checksum.wrapping_add(work.checksum);
            work_per_sample = Work {
                checksum: 0,
                ..work
            };
            samples.push(elapsed);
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
                config.entities, memory.live_entities
            ));
        }
        let active_sample_time: Duration = samples.iter().sum();
        let seconds = active_sample_time.as_secs_f64();
        let operations_per_second = if seconds > 0.0 {
            work_per_sample.operations() as f64 * samples.len() as f64 / seconds
        } else {
            0.0
        };
        runs.push(Run {
            setup,
            measurement_wall,
            active_sample_time,
            sample_cap_reached: matches!(settings.limit, Limit::Duration(_))
                && samples.len() == MAX_SAMPLES,
            timing: statistics(&samples).expect("validated limit yields at least one sample"),
            work_per_sample,
            checksum,
            operations_per_second,
            memory,
        });
    }
    Ok(Report {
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
    })
}

impl Report {
    pub fn write_summary(&self, mut out: impl Write) -> io::Result<()> {
        let config = self.config;
        writeln!(
            out,
            "{} / {} / {:?} / {} entities / seed {}",
            self.implementation,
            config.family.name(),
            config.layout,
            config.entities,
            config.seed
        )?;
        writeln!(
            out,
            "{} | {} | {:?} access | {}% active | {}% churn",
            config.family.phase(),
            config.distribution(),
            config.access,
            config.active_percent,
            config.churn_percent
        )?;
        writeln!(
            out,
            "Build {} on {}/{} | CPU {} | {} logical CPUs",
            self.build,
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.cpu,
            available(self.logical_cpus)
        )?;
        writeln!(
            out,
            "Correctness passed ({VERIFICATION_STEPS} verified steps plus a lifecycle trace). Warm-up {} samples, {:?}, {} repeats.",
            self.settings.warmup, self.settings.limit, self.settings.repeats
        )?;
        for (i, run) in self.runs.iter().enumerate() {
            let time = run.timing;
            let memory = run.memory;
            writeln!(
                out,
                "Run {} | {} samples | setup {:.3} ms | measured wall {:.3} ms | sample sum {:.3} ms | sample cap {}",
                i + 1,
                time.count,
                ms(run.setup),
                ms(run.measurement_wall),
                ms(run.active_sample_time),
                run.sample_cap_reached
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
                run.operations_per_second
            )?;
            writeln!(
                out,
                "  work/sample {:?} | checksum {}",
                run.work_per_sample, run.checksum
            )?;
            writeln!(
                out,
                "  memory estimate {} reserved bytes, {} live payload bytes, {:.2} reserved bytes/live entity",
                memory.reserved(),
                memory.live_payload,
                memory.reserved() as f64 / memory.live_entities as f64
            )?;
        }
        Ok(())
    }

    pub fn write_csv(&self, out: impl Write) -> io::Result<()> {
        self.write_csv_with(out, "", |_, _| ("passed", VERIFICATION_STEPS, Vec::new()))
    }

    fn write_csv_with(
        &self,
        mut out: impl Write,
        extra_columns: &str,
        mut extra_fields: impl FnMut(usize, &Run) -> (&'static str, usize, Vec<String>),
    ) -> io::Result<()> {
        writeln!(
            out,
            "implementation,workload,phase,seed,entities,distribution,layout,access,active_percent,churn_percent,large_payload,build,os,arch,cpu,logical_cpus,correctness,verified_steps,warmup_iterations,limit_kind,limit_value,repeat,repeats,samples,sample_cap_reached,setup_ms,measurement_wall_ms,active_sample_ms,mean_ms,median_ms,p95_ms,p99_ms,min_ms,max_ms,ops_per_second,visited,lookups,hits,writes,inserted,removed,spawned,despawned,checksum,live_entities,live_payload,entity_metadata,sparse_indices,dense_indices,archetype_metadata,component_capacity,free_list,auxiliary,reserved_unused,reserved_bytes,reserved_bytes_per_live_entity{extra_columns}"
        )?;
        let config = self.config;
        let (limit_kind, limit_value) = match self.settings.limit {
            Limit::Iterations(n) => ("iterations", n.to_string()),
            Limit::Duration(t) => ("seconds", t.as_secs_f64().to_string()),
        };
        for (i, run) in self.runs.iter().enumerate() {
            let time = run.timing;
            let work = run.work_per_sample;
            let mem = run.memory;
            let (correctness, verified_steps, extra) = extra_fields(i, run);
            let mut fields = vec![
                self.implementation.into(),
                config.family.name().into(),
                config.family.phase().into(),
                config.seed.to_string(),
                config.entities.to_string(),
                config.distribution().into(),
                format!("{:?}", config.layout),
                format!("{:?}", config.access),
                config.active_percent.to_string(),
                config.churn_percent.to_string(),
                config.large_payload.to_string(),
                self.build.into(),
                std::env::consts::OS.into(),
                std::env::consts::ARCH.into(),
                self.cpu.clone(),
                available(self.logical_cpus),
                correctness.into(),
                verified_steps.to_string(),
                self.settings.warmup.to_string(),
                limit_kind.into(),
                limit_value.clone(),
                (i + 1).to_string(),
                self.settings.repeats.to_string(),
                time.count.to_string(),
                run.sample_cap_reached.to_string(),
            ];
            fields.extend(
                [
                    ms(run.setup),
                    ms(run.measurement_wall),
                    ms(run.active_sample_time),
                    time.mean_ms,
                    time.median_ms,
                    time.p95_ms,
                    time.p99_ms,
                    time.min_ms,
                    time.max_ms,
                    run.operations_per_second,
                ]
                .map(|value| format!("{value:.6}")),
            );
            fields.extend(
                [
                    work.visited,
                    work.lookups,
                    work.hits,
                    work.writes,
                    work.inserted,
                    work.removed,
                    work.spawned,
                    work.despawned,
                ]
                .map(|value| value.to_string()),
            );
            fields.push(run.checksum.to_string());
            fields.extend(
                [
                    mem.live_entities,
                    mem.live_payload,
                    mem.entity_metadata,
                    mem.sparse_indices,
                    mem.dense_indices,
                    mem.archetype_metadata,
                    mem.component_capacity,
                    mem.free_list,
                    mem.auxiliary,
                ]
                .map(|value| value.to_string()),
            );
            fields.push(available(mem.reserved_unused));
            fields.push(mem.reserved().to_string());
            fields.push(format!(
                "{:.6}",
                mem.reserved() as f64 / mem.live_entities as f64
            ));
            fields.extend(extra);
            let row: Vec<_> = fields.iter().map(|field| csv_field(field)).collect();
            writeln!(out, "{}", row.join(","))?;
        }
        Ok(())
    }
}

pub fn write_component_layouts(mut out: impl Write) -> io::Result<()> {
    writeln!(out, "Component,size_bytes,alignment_bytes")?;
    for kind in Kind::ALL {
        let (name, size, alignment) = kind.layout();
        writeln!(out, "{name},{size},{alignment}")?;
    }
    Ok(())
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

fn available(value: Option<usize>) -> String {
    value.map_or_else(|| "unavailable".into(), |value| value.to_string())
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Family, ReferenceWorld};

    #[test]
    fn statistics_use_sorted_measurements_and_nearest_rank() {
        assert_eq!(statistics(&[]), None);
        let singleton = statistics(&[Duration::from_millis(2)]).unwrap();
        assert_eq!(
            (singleton.count, singleton.median_ms, singleton.p99_ms),
            (1, 2.0, 2.0)
        );
        let samples: Vec<_> = (1..=100).rev().map(Duration::from_millis).collect();
        let stats = statistics(&samples).unwrap();
        assert_eq!(
            (
                stats.mean_ms,
                stats.median_ms,
                stats.p95_ms,
                stats.p99_ms,
                stats.min_ms,
                stats.max_ms
            ),
            (50.5, 50.5, 95.0, 99.0, 1.0, 100.0)
        );
    }

    #[test]
    fn reports_csv_with_stable_work_and_correctness_outside_timing() {
        let report = benchmark::<ReferenceWorld>(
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
        )
        .unwrap();
        for run in &report.runs {
            assert_eq!(run.timing.count, 4);
            assert_eq!(
                (run.work_per_sample.visited, run.work_per_sample.spawned),
                (20, 2)
            );
            assert_eq!(run.memory.live_entities, 20);
        }
        let mut output = Vec::new();
        report.write_csv(&mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert_eq!(output.lines().count(), 3);
        assert!(output.lines().next().unwrap().contains("p95_ms,p99_ms"));
        assert!(
            output
                .lines()
                .nth(1)
                .unwrap()
                .starts_with("reference,particles,simulate-and-recycle,12345,20,")
        );
        assert!(output.contains(",passed,3,2,iterations,4,"));
        assert_eq!(csv_field("a,\"b\""), "\"a,\"\"b\"\"\"");
    }

    #[test]
    fn legacy_benchmark_rejects_v2_workload_variants() {
        for config in [
            Config {
                family: Family::Fragmentation,
                ..Config::default()
            },
            Config {
                family: Family::Random,
                trace_lanes: 2,
                ..Config::default()
            },
        ] {
            assert_eq!(
                benchmark::<ReferenceWorld>(config, Settings::default()).unwrap_err(),
                "this workload variant requires benchmark_v2",
            );
        }
    }
}
