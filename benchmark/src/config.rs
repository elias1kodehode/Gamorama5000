use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use crate::sprites::SpriteCase;

const DEFAULT_COUNT: usize = 1000;
const DEFAULT_OVERDRAW_COUNT: usize = 100;
const MAX_COUNT: usize = 10_000;
const MAX_OVERDRAW_COUNT: usize = 500;

pub(crate) const HELP: &str = "Usage
  gamorama5000-benchmark [options]

Options
  --mode cpu|window
      CPU geometry or native window measurement. Default cpu.
  --workload empty|rectangles|circles|rings|lines|mixed|overdraw
      Scene to submit. Default mixed.
  --count N
      Shapes per iteration. Default 1000, with a maximum of 10000.
      Empty uses 0. Overdraw defaults to 100, with a maximum of 500.
  --warmup SECONDS
      Warm-up time from 0.05 to 15 seconds. Default 1.
  --duration SECONDS
      Measurement time from 0.05 to 30 seconds. Default 2.
  --seed N
      Unsigned 64-bit seed. Default 12345.
  --motion static|moving
      Fixed or periodically translated shapes. Default static.
  --radius small|medium
      Circle and ring radius range. Default small.
  --transformed
      Apply alternating object transforms and a camera to the scene.
  --sprites shared|regions|alternating|interleaved|transformed
      Use the selected sprite workload in window mode.
  --presented
      Use the configured direct world path with --mode window --sprites shared.
  --csv PATH
      Write a CSV result to this path.
  -h, --help
      Print this help.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Cpu,
    Window,
}

impl Mode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Window => "window",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Workload {
    Empty,
    Rectangles,
    Circles,
    Rings,
    Lines,
    Mixed,
    Overdraw,
}

impl Workload {
    pub(crate) const ALL: [Self; 7] = [
        Self::Empty,
        Self::Rectangles,
        Self::Circles,
        Self::Rings,
        Self::Lines,
        Self::Mixed,
        Self::Overdraw,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Rectangles => "rectangles",
            Self::Circles => "circles",
            Self::Rings => "rings",
            Self::Lines => "lines",
            Self::Mixed => "mixed",
            Self::Overdraw => "overdraw",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motion {
    Static,
    Moving,
}

impl Motion {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Moving => "moving",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Radius {
    Small,
    Medium,
}

impl Radius {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub(crate) mode: Mode,
    pub(crate) workload: Workload,
    pub(crate) count: usize,
    pub(crate) warmup: Duration,
    pub(crate) duration: Duration,
    pub(crate) seed: u64,
    pub(crate) motion: Motion,
    pub(crate) radius: Radius,
    pub(crate) transformed: bool,
    pub(crate) sprites: Option<SpriteCase>,
    pub(crate) presented: bool,
    pub(crate) csv: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Cpu,
            workload: Workload::Mixed,
            count: DEFAULT_COUNT,
            warmup: Duration::from_secs(1),
            duration: Duration::from_secs(2),
            seed: 12_345,
            motion: Motion::Static,
            radius: Radius::Small,
            transformed: false,
            sprites: None,
            presented: false,
            csv: None,
        }
    }
}

impl Config {
    pub(crate) fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Self>, String> {
        let mut config = Self::default();
        let mut args = args.into_iter();
        let mut seen = HashSet::new();

        while let Some(flag) = args.next() {
            if flag == "--help" || flag == "-h" {
                return Ok(None);
            }
            if !seen.insert(flag.clone()) {
                return Err(format!("option {flag} was supplied more than once"));
            }
            let mut value = || {
                args.next()
                    .filter(|value| !value.starts_with("--") && value != "-h")
                    .ok_or_else(|| format!("{flag} needs a value"))
            };
            match flag.as_str() {
                "--transformed" => config.transformed = true,
                "--presented" => config.presented = true,
                "--sprites" => {
                    config.sprites = Some(parse_choice(
                        &flag,
                        &value()?,
                        &SpriteCase::ALL,
                        SpriteCase::as_str,
                    )?)
                }
                "--mode" => {
                    config.mode =
                        parse_choice(&flag, &value()?, &[Mode::Cpu, Mode::Window], Mode::as_str)?;
                }
                "--workload" => {
                    config.workload =
                        parse_choice(&flag, &value()?, &Workload::ALL, Workload::as_str)?;
                }
                "--count" => {
                    let value = value()?;
                    config.count = value.parse().map_err(|_| {
                        format!("{flag} needs a nonnegative integer, received {value:?}")
                    })?;
                }
                "--warmup" => config.warmup = parse_duration(&flag, &value()?, 15.0)?,
                "--duration" => config.duration = parse_duration(&flag, &value()?, 30.0)?,
                "--seed" => {
                    let value = value()?;
                    config.seed = value.parse().map_err(|_| {
                        format!("{flag} needs an unsigned 64-bit integer, received {value:?}")
                    })?;
                }
                "--motion" => {
                    config.motion = parse_choice(
                        &flag,
                        &value()?,
                        &[Motion::Static, Motion::Moving],
                        Motion::as_str,
                    )?;
                }
                "--radius" => {
                    config.radius = parse_choice(
                        &flag,
                        &value()?,
                        &[Radius::Small, Radius::Medium],
                        Radius::as_str,
                    )?;
                }
                "--csv" => {
                    let path = value()?;
                    if path.is_empty() {
                        return Err(format!("{flag} needs a nonempty path"));
                    }
                    config.csv = Some(PathBuf::from(path));
                }
                _ => return Err(format!("unknown argument {flag:?}. Use --help for options")),
            }
        }

        if config.presented && config.sprites != Some(SpriteCase::Shared) {
            return Err("--presented requires --mode window --sprites shared".into());
        }
        if let Some(case) = config.sprites {
            if config.mode != Mode::Window
                || config.transformed
                || seen.contains("--workload")
                || seen.contains("--radius")
                || config.motion != Motion::Static
            {
                return Err("--sprites requires window mode, static motion, and its own workload and transforms".to_owned());
            }
            if !(1..=case.max_count()).contains(&config.count) {
                return Err(format!(
                    "--count for sprites must be in 1..={}",
                    case.max_count()
                ));
            }
            return Ok(Some(config));
        }
        let count_range = match config.workload {
            Workload::Empty => 0..=0,
            Workload::Overdraw => 1..=MAX_OVERDRAW_COUNT,
            _ => 1..=MAX_COUNT,
        };
        if !seen.contains("--count") {
            config.count = match config.workload {
                Workload::Empty => 0,
                Workload::Overdraw => DEFAULT_OVERDRAW_COUNT,
                _ => DEFAULT_COUNT,
            };
        }
        if !count_range.contains(&config.count) {
            return Err(format!(
                "--count for {} must be in {}..={}, received {}",
                config.workload.as_str(),
                count_range.start(),
                count_range.end(),
                config.count
            ));
        }
        Ok(Some(config))
    }
}

fn parse_choice<T: Copy>(
    flag: &str,
    value: &str,
    choices: &[T],
    name: fn(T) -> &'static str,
) -> Result<T, String> {
    choices
        .iter()
        .copied()
        .find(|&choice| name(choice) == value)
        .ok_or_else(|| {
            let accepted = choices
                .iter()
                .copied()
                .map(name)
                .collect::<Vec<_>>()
                .join(", ");
            format!("{flag} expects one of {accepted}, received {value:?}")
        })
}

fn parse_duration(flag: &str, value: &str, max: f64) -> Result<Duration, String> {
    let range = 0.05..=max;
    match value.parse::<f64>() {
        Ok(seconds) if range.contains(&seconds) => Ok(Duration::from_secs_f64(seconds)),
        _ => Err(format!(
            "{flag} must be between {} and {} seconds, received {value:?}",
            range.start(),
            range.end()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<Config>, String> {
        Config::parse(args.iter().map(ToString::to_string))
    }

    #[test]
    fn accepts_defaults_and_help() {
        assert_eq!(parse(&[]), Ok(Some(Config::default())));
        assert_eq!(parse(&["--help"]), Ok(None));
        assert_eq!(parse(&["-h"]), Ok(None));
    }

    #[test]
    fn accepts_native_sprite_cases_and_caps_many_texture_switches() {
        let config = parse(&[
            "--mode",
            "window",
            "--sprites",
            "shared",
            "--count",
            "10000",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(config.sprites, Some(SpriteCase::Shared));
        assert_eq!(config.count, 10_000);
        assert!(parse(&["--sprites", "regions"]).is_err());
        assert!(
            parse(&[
                "--mode",
                "window",
                "--sprites",
                "alternating",
                "--count",
                "1001"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "--mode",
                "window",
                "--sprites",
                "transformed",
                "--transformed"
            ])
            .is_err()
        );
    }

    #[test]
    fn parses_all_options() {
        let config = parse(&[
            "--mode",
            "window",
            "--workload",
            "rings",
            "--count",
            "250",
            "--warmup",
            "0.05",
            "--duration",
            "0.125",
            "--seed",
            "0",
            "--motion",
            "moving",
            "--radius",
            "medium",
            "--transformed",
            "--csv",
            "benchmark results.csv",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(
            config,
            Config {
                mode: Mode::Window,
                workload: Workload::Rings,
                count: 250,
                warmup: Duration::from_millis(50),
                duration: Duration::from_millis(125),
                seed: 0,
                motion: Motion::Moving,
                radius: Radius::Medium,
                transformed: true,
                sprites: None,
                presented: false,
                csv: Some(PathBuf::from("benchmark results.csv")),
            }
        );
    }

    #[test]
    fn presented_requires_the_comparable_window_workload() {
        assert!(
            parse(&["--mode", "window", "--sprites", "shared", "--presented"])
                .unwrap()
                .unwrap()
                .presented
        );
        assert!(
            parse(&[
                "--mode",
                "window",
                "--sprites",
                "interleaved",
                "--presented"
            ])
            .is_err()
        );
        assert!(parse(&["--sprites", "shared", "--presented"]).is_err());
    }

    #[test]
    fn checks_values_errors_and_duplicates() {
        let invalid: &[(&[&str], &str)] = &[
            (&["--bad"], "unknown argument"),
            (&["--mode"], "needs a value"),
            (&["--mode", "--help"], "needs a value"),
            (&["--mode", "bogus"], "cpu, window"),
            (&["--workload", "bogus"], "empty, rectangles"),
            (&["--count", "-2"], "nonnegative integer"),
            (&["--seed", "-1"], "unsigned 64-bit integer"),
            (&["--motion", "running"], "static, moving"),
            (&["--radius", "huge"], "small, medium"),
            (&["--csv", ""], "nonempty path"),
            (&["--seed", "1", "--seed", "2"], "more than once"),
            (&["--warmup", "0.01"], "between 0.05 and 15"),
            (&["--warmup", "NaN"], "between 0.05 and 15"),
            (&["--duration", "31"], "between 0.05 and 30"),
            (&["--duration", "inf"], "between 0.05 and 30"),
        ];
        for (args, expected) in invalid {
            assert!(
                parse(args).unwrap_err().contains(expected),
                "{args:?} should report {expected:?}"
            );
        }
    }

    #[test]
    fn applies_workload_specific_count_limits() {
        assert_eq!(parse(&["--workload", "empty"]).unwrap().unwrap().count, 0);
        assert_eq!(
            parse(&["--workload", "overdraw"]).unwrap().unwrap().count,
            100
        );
        assert!(parse(&["--workload", "empty", "--count", "0"]).is_ok());
        assert!(parse(&["--workload", "empty", "--count", "1"]).is_err());
        assert!(parse(&["--workload", "overdraw", "--count", "500"]).is_ok());
        assert!(parse(&["--workload", "overdraw", "--count", "501"]).is_err());
        assert!(parse(&["--count", "0"]).is_err());
        assert!(parse(&["--count", "10000"]).is_ok());
        assert!(parse(&["--count", "10001"]).is_err());
    }
}
