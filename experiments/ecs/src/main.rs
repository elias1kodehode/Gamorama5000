#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use gamorama5000_ecs_experiment::{
    Access, ArchetypeWorld, Config, Family, Layout, Limit, ReferenceWorld, Settings,
    SparseSetWorld, benchmark, write_component_layouts,
};

const HELP: &str = "Gamorama5000 ECS experiment

Run in release for comparable timings.
  --implementation reference|sparse-set|archetype
                          default reference
  --family movement|integration|gameplay|sparse|particles|structural|random|lifecycle|single
  --entities N            1 to 1000000, default 1000
  --seed N                unsigned 64-bit seed, default 12345
  --layout ordered|disordered
  --active-percent N      sparse Velocity percentage, default 5
  --churn-percent N       particle or lifecycle recycle percentage, default 10
  --payload small|large   structural existing row payload, default small
  --access hit|absent|stale
  --iterations N          default 20, max 10000
  --seconds SECONDS       alternative to iterations, 0.025 to 30
  --warmup N              untimed samples per repeat, default 3
  --repeats N             fresh measured repeats, default 2
  --csv PATH              write results to a new CSV file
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

#[derive(Debug, Default)]
struct Options {
    implementation: Implementation,
    config: Config,
    settings: Settings,
    csv: Option<PathBuf>,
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
    let report = match options.implementation {
        Implementation::Reference => benchmark::<ReferenceWorld>(options.config, options.settings),
        Implementation::SparseSet => benchmark::<SparseSetWorld>(options.config, options.settings),
        Implementation::Archetype => benchmark::<ArchetypeWorld>(options.config, options.settings),
    }?;
    report
        .write_summary(io::stdout().lock())
        .map_err(|error| error.to_string())?;
    if let Some(path) = options.csv {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
        report
            .write_csv(file)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    }
    Ok(())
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
                options.config.family = Family::ALL
                    .into_iter()
                    .find(|family| family.name() == text)
                    .ok_or_else(|| format!("unknown workload {text:?}"))?;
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
            _ => return Err(format!("unknown option {flag:?}. Use --help.")),
        }
    }
    if seen.contains("--iterations") && seen.contains("--seconds") {
        return Err("choose one measurement limit".into());
    }
    options.config.validate()?;
    options.settings.validate()?;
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
}
