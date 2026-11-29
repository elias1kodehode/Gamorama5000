#![forbid(unsafe_code)]

mod retention;

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use gamorama5000_ecs_experiment::{
    Access, ArchetypeWorld, Config, Family, Layout, Limit, ReferenceWorld, Settings,
    SparseSetWorld, V2_MAX_VERIFY_STEPS, V2Options, World, benchmark, benchmark_v2,
    write_component_layouts,
};

const HELP: &str = "Gamorama5000 ECS experiment

Run in release for comparable timings.
  --implementation reference|sparse-set|archetype
                          default reference
  --family movement|integration|gameplay|sparse|particles|structural|random|lifecycle|single
  --entities N            1 to 1000000, default 1000
  --seed N                unsigned 64-bit seed, default 12345
  --layout ordered|disordered
  --active-percent N      sparse or fragmentation match percentage, default 5
  --churn-percent N       recycle or mixed gameplay churn percentage, default 10
  --payload small|large   existing row payload for structural workloads, default small
  --access hit|absent|stale
  --iterations N          default 20, max 10000 in protocol 1 or 100000 in protocol 2
  --seconds SECONDS       alternative to iterations, 0.025 to 30
  --warmup N              untimed samples per repeat, default 3
  --repeats N             fresh measured repeats, default 2
  --csv PATH              write results to a new CSV file
  --protocol 1|2          default 1; protocol 2 allows up to 100000 samples per repeat
  --verify-steps N        protocol 2 initial verification steps, default 20
  --samples-csv PATH      protocol 2 per-step samples in a new CSV file
  --machine-control TAG   protocol 2 machine condition, default uncontrolled
  --start-gate PATH       protocol 2 runner gate; wait up to 30 s before work
  Protocol 2 families and options:
    fragmentation         --signatures N (1 to 256), --active-percent N
    structural-batch      --affected-percent N (1 to 100), --payload small|large
    mixed-gameplay        --churn-percent N (1 to 100)
    retention             untimed checkpoints, --entities N (up to 100000 peak)
                          --seed N, --churn-percent N
    random                --trace-lanes N (1 to 64, up to 4M indices)
  --component-layouts     print the shared component sizes and alignments
  -h, --help              print usage
";

#[derive(Debug, Default, PartialEq, Eq)]
enum Implementation {
    #[default]
    Reference,
    SparseSet,
    Archetype,
}

#[derive(Debug)]
struct Options {
    implementation: Implementation,
    config: Config,
    settings: Settings,
    csv: Option<PathBuf>,
    protocol2: bool,
    retention: bool,
    verify_steps: usize,
    samples_csv: Option<PathBuf>,
    machine_control: String,
    start_gate: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        let profiling = V2Options::default();
        Self {
            implementation: Implementation::default(),
            config: Config::default(),
            settings: Settings::default(),
            csv: None,
            protocol2: false,
            retention: false,
            verify_steps: profiling.verify_steps,
            samples_csv: None,
            machine_control: profiling.machine_control,
            start_gate: None,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--component-layouts"] {
        return write_component_layouts(io::stdout().lock()).map_err(|error| error.to_string());
    }
    let Some(options) = parse(args)? else {
        print!("{HELP}");
        return Ok(());
    };
    if let Some(path) = &options.start_gate {
        wait_for_gate(path, Duration::from_secs(30))?;
    }
    match options.implementation {
        Implementation::Reference => execute::<ReferenceWorld>(options),
        Implementation::SparseSet => execute::<SparseSetWorld>(options),
        Implementation::Archetype => execute::<ArchetypeWorld>(options),
    }
}

fn execute<W: World>(options: Options) -> Result<(), String> {
    let mut out = io::stdout().lock();
    if options.retention {
        let report = retention::measure::<W>(
            options.config.entities,
            options.config.seed,
            options.config.churn_percent,
            options.machine_control,
        )?;
        report
            .write_summary(&mut out)
            .map_err(|error| error.to_string())?;
        write_new(options.csv, |file| report.write_csv(file))
    } else if options.protocol2 {
        let report = benchmark_v2::<W>(
            options.config,
            options.settings,
            V2Options {
                verify_steps: options.verify_steps,
                machine_control: options.machine_control,
                keep_samples: options.samples_csv.is_some(),
            },
        )?;
        report
            .write_summary(&mut out)
            .map_err(|error| error.to_string())?;
        write_new(options.csv, |file| report.write_csv(file))?;
        write_new(options.samples_csv, |file| report.write_samples_csv(file))
    } else {
        let report = benchmark::<W>(options.config, options.settings)?;
        report
            .write_summary(&mut out)
            .map_err(|error| error.to_string())?;
        write_new(options.csv, |file| report.write_csv(file))
    }
}

fn write_new(
    path: Option<PathBuf>,
    write: impl FnOnce(File) -> io::Result<()>,
) -> Result<(), String> {
    let Some(path) = path else { return Ok(()) };
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    write(file).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn wait_for_gate(path: &Path, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => return Ok(()),
            Ok(_) => return Err(format!("start gate {} is not a file", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "cannot inspect start gate {}: {error}",
                    path.display()
                ));
            }
        }
        if started.elapsed() >= timeout {
            return Err(format!(
                "timed out waiting for start gate {}",
                path.display()
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut args = args.into_iter();
    let mut options = Options::default();
    let mut seen = HashSet::new();
    while let Some(flag) = args.next() {
        if matches!(flag.as_str(), "-h" | "--help") {
            return Ok(None);
        }
        if !seen.insert(flag.clone()) {
            return Err(format!("{flag} supplied more than once"));
        }
        let text = args
            .next()
            .filter(|value| !value.is_empty() && !value.starts_with("--"))
            .ok_or_else(|| format!("{flag} requires a value"))?;
        let number = || {
            text.parse::<usize>()
                .map_err(|_| format!("{flag} requires a whole number"))
        };
        match flag.as_str() {
            "--implementation" => {
                options.implementation = match text.as_str() {
                    "reference" => Implementation::Reference,
                    "sparse-set" => Implementation::SparseSet,
                    "archetype" => Implementation::Archetype,
                    _ => {
                        return Err(
                            "--implementation requires reference, sparse-set or archetype".into(),
                        );
                    }
                };
            }
            "--family" => {
                if text == "retention" {
                    options.retention = true;
                } else {
                    options.config.family = Family::ALL
                        .into_iter()
                        .chain(Family::V2)
                        .find(|family| family.name() == text)
                        .ok_or_else(|| format!("unknown workload {text:?}"))?;
                }
            }
            "--entities" => options.config.entities = number()?,
            "--seed" => {
                options.config.seed = text
                    .parse()
                    .map_err(|_| "--seed requires an unsigned 64-bit integer")?
            }
            "--layout" => {
                options.config.layout = match text.as_str() {
                    "ordered" => Layout::Ordered,
                    "disordered" => Layout::Disordered,
                    _ => return Err("--layout requires ordered or disordered".into()),
                };
            }
            "--active-percent" => options.config.active_percent = number()?,
            "--churn-percent" => options.config.churn_percent = number()?,
            "--payload" => {
                options.config.large_payload = match text.as_str() {
                    "small" => false,
                    "large" => true,
                    _ => return Err("--payload requires small or large".into()),
                };
            }
            "--access" => {
                options.config.access = match text.as_str() {
                    "hit" => Access::Hit,
                    "absent" => Access::Absent,
                    "stale" => Access::Stale,
                    _ => return Err("--access requires hit, absent or stale".into()),
                };
            }
            "--iterations" => options.settings.limit = Limit::Iterations(number()?),
            "--seconds" => {
                let value = text
                    .parse::<f64>()
                    .map_err(|_| "--seconds requires a number")?;
                if !(0.025..=30.0).contains(&value) {
                    return Err("seconds must be in 0.025..=30".into());
                }
                options.settings.limit = Limit::Duration(Duration::from_secs_f64(value));
            }
            "--warmup" => options.settings.warmup = number()?,
            "--repeats" => options.settings.repeats = number()?,
            "--csv" => options.csv = Some(PathBuf::from(text)),
            "--protocol" => {
                options.protocol2 = match text.as_str() {
                    "1" => false,
                    "2" => true,
                    _ => return Err("--protocol requires 1 or 2".into()),
                };
            }
            "--signatures" => options.config.signatures = number()?,
            "--affected-percent" => options.config.affected_percent = number()?,
            "--trace-lanes" => options.config.trace_lanes = number()?,
            "--verify-steps" => options.verify_steps = number()?,
            "--samples-csv" => options.samples_csv = Some(text.into()),
            "--machine-control" => {
                if text.len() > 64
                    || !text
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                {
                    return Err("--machine-control requires a tag of up to 64 ASCII letters, numbers, dots, dashes or underscores".into());
                }
                options.machine_control = text;
            }
            "--start-gate" => options.start_gate = Some(text.into()),
            _ => return Err(format!("unknown option {flag:?}. Use --help.")),
        }
    }
    if seen.contains("--iterations") && seen.contains("--seconds") {
        return Err("choose one measurement limit".into());
    }
    let v2_flags = [
        "--signatures",
        "--affected-percent",
        "--trace-lanes",
        "--verify-steps",
        "--samples-csv",
        "--machine-control",
        "--start-gate",
    ];
    if !options.protocol2
        && (options.retention
            || Family::V2.contains(&options.config.family)
            || v2_flags.iter().any(|flag| seen.contains(*flag)))
    {
        return Err("the selected workload or option requires --protocol 2".into());
    }
    if options.csv.is_some() && options.csv == options.samples_csv {
        return Err("--csv and --samples-csv require different paths".into());
    }
    if options.retention {
        let valid = [
            "--protocol",
            "--implementation",
            "--family",
            "--entities",
            "--seed",
            "--churn-percent",
            "--machine-control",
            "--start-gate",
            "--csv",
        ];
        if let Some(flag) = seen
            .iter()
            .filter(|flag| !valid.contains(&flag.as_str()))
            .min()
        {
            return Err(format!(
                "{flag} does not apply to the untimed retention diagnostic"
            ));
        }
        if !(1..=retention::MAX_POPULATION).contains(&options.config.entities) {
            return Err(format!(
                "retention entities must be in 1..={}",
                retention::MAX_POPULATION
            ));
        }
    }
    options.config.validate()?;
    if options.protocol2 {
        options.settings.validate_v2()?;
        if options.verify_steps > V2_MAX_VERIFY_STEPS {
            return Err(format!(
                "verification steps must be in 0..={V2_MAX_VERIFY_STEPS}"
            ));
        }
    } else {
        options.settings.validate()?;
    }
    for (flag, family) in [
        ("--signatures", Family::Fragmentation),
        ("--affected-percent", Family::StructuralBatch),
        ("--trace-lanes", Family::Random),
    ] {
        if seen.contains(flag) && options.config.family != family {
            return Err(format!("{flag} requires --family {}", family.name()));
        }
    }
    Ok(Some(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_reference_and_accepts_all_implementations() {
        assert_eq!(
            parse([]).unwrap().unwrap().implementation,
            Implementation::Reference
        );
        for (argument, expected) in [
            ("reference", Implementation::Reference),
            ("sparse-set", Implementation::SparseSet),
            ("archetype", Implementation::Archetype),
        ] {
            let options = parse(["--implementation", argument].map(str::to_owned))
                .unwrap()
                .unwrap();
            assert_eq!(options.implementation, expected);
        }
    }

    #[test]
    fn parses_explicit_seed_family_layout_and_high_scale() {
        let options = parse(
            [
                "--family",
                "structural",
                "--layout",
                "disordered",
                "--payload",
                "large",
                "--seed",
                "21",
                "--entities",
                "1000000",
                "--seconds",
                "0.25",
                "--warmup",
                "0",
                "--repeats",
                "1",
            ]
            .map(str::to_owned),
        )
        .unwrap()
        .unwrap();
        assert_eq!(options.config.entities, 1_000_000);
        assert_eq!(options.config.family, Family::Structural);
        assert_eq!(options.config.layout, Layout::Disordered);
        assert_eq!(options.config.seed, 21);
        assert!(options.config.large_payload);
        assert_eq!(
            options.settings.limit,
            Limit::Duration(Duration::from_millis(250))
        );
        assert!(parse(["--help".to_owned()]).unwrap().is_none());
    }

    #[test]
    fn rejects_invalid_or_conflicting_settings() {
        for args in [
            &["--entities", "1000001"][..],
            &["--entities", "0"],
            &["--repeats", "0"],
            &["--seconds", "NaN"],
            &["--iterations", "0"],
            &["--family", "other"],
            &["--iterations", "5", "--seconds", "1"],
            &["--seed", "4", "--seed", "5"],
            &["--entities"],
            &["--access", "stale"],
            &["--payload", "large"],
            &["--active-percent", "0"],
            &["--churn-percent", "101"],
            &["--implementation", "other"],
            &["--implementation"],
            &[
                "--implementation",
                "reference",
                "--implementation",
                "sparse-set",
            ],
        ] {
            assert!(
                parse(args.iter().map(|arg| (*arg).to_owned())).is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn protocol_two_is_explicit_and_retention_is_untimed() {
        let parse = |args: &[&str]| super::parse(args.iter().map(|arg| (*arg).to_owned()));
        assert!(parse(&["--family", "fragmentation"]).is_err());
        assert!(parse(&["--trace-lanes", "8", "--family", "random"]).is_err());
        assert!(parse(&["--protocol", "2", "--trace-lanes", "8"]).is_err());
        assert!(
            parse(&[
                "--protocol",
                "2",
                "--family",
                "retention",
                "--layout",
                "ordered"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "--protocol",
                "2",
                "--family",
                "retention",
                "--entities",
                "100001"
            ])
            .is_err()
        );
        assert!(parse(&["--protocol", "2", "--machine-control", "control,tag"]).is_err());
        assert!(parse(&["--protocol", "2", "--csv", "x", "--samples-csv", "x"]).is_err());
        let retention = parse(&["--protocol", "2", "--family", "retention"])
            .unwrap()
            .unwrap();
        assert!(retention.retention);
        let fragmentation = parse(&[
            "--family",
            "fragmentation",
            "--protocol",
            "2",
            "--signatures",
            "32",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(fragmentation.config.family, Family::Fragmentation);
        assert_eq!(fragmentation.config.signatures, 32);
    }

    #[test]
    fn startup_gate_times_out_and_accepts_a_ready_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(wait_for_gate(&root.join("gate-does-not-exist"), Duration::ZERO).is_err());
        assert!(wait_for_gate(root, Duration::ZERO).is_err());
        assert!(wait_for_gate(&root.join("Cargo.toml"), Duration::ZERO).is_ok());
    }
}
