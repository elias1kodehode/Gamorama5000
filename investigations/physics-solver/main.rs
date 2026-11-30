#![forbid(unsafe_code)]

#[path = "../physics-geometry/box_box.rs"]
mod box_box;
#[path = "../physics-geometry/circle_box.rs"]
mod circle_box;
#[path = "../physics-geometry/circles.rs"]
mod circles;
#[allow(dead_code)]
#[path = "../physics-broadphase/contract.rs"]
mod contract;
#[path = "../physics-geometry/manifold.rs"]
mod manifold;
#[allow(dead_code)]
#[path = "../physics-geometry/math.rs"]
mod math;
#[allow(dead_code)]
#[path = "../physics-broadphase/reference.rs"]
mod reference;
#[allow(dead_code)]
#[path = "../physics-geometry/shapes.rs"]
mod shapes;
#[allow(dead_code)]
#[path = "../physics-broadphase/state.rs"]
mod state;

mod analytical;
mod body;
mod cache;
mod fixtures;
mod performance;
mod position;
mod response;
mod simulation;
mod solver;
mod world;

const MAX_BODIES: usize = 20_000;
const MAX_MANIFOLDS: usize = 10_000;
const MAX_POINTS: usize = 20_000;
const MAX_VELOCITY_SWEEPS: usize = 16;
const MAX_POSITION_SWEEPS: usize = 3;
const MAX_TICKS: usize = 7_200;
const MAX_WORK: usize = 80_000_000;

fn reserve<T>(vector: &mut Vec<T>, needed: usize) -> Result<(), Error> {
    if needed > vector.capacity() {
        vector
            .try_reserve_exact(needed - vector.len())
            .map_err(|_| Error::Limit("allocation failed"))?;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Error {
    Invalid(&'static str),
    Limit(&'static str),
    Numerical(&'static str),
    Geometry(shapes::Error),
    BroadPhase(contract::Error),
    Output,
    Timeout,
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Output
    }
}

impl From<shapes::Error> for Error {
    fn from(value: shapes::Error) -> Self {
        Self::Geometry(value)
    }
}

impl From<contract::Error> for Error {
    fn from(value: contract::Error) -> Self {
        Self::BroadPhase(value)
    }
}

fn main() -> std::process::ExitCode {
    use std::io::{self, Write};
    use std::process::ExitCode;
    let args: Vec<_> = std::env::args().skip(1).collect();
    let stdout = io::stdout();
    let mut output = io::BufWriter::new(stdout.lock());
    let result = match args.as_slice() {
        [action, fixture, variant, rate, seconds, seed] if action == "simulate" => simulation::run(
            &mut output,
            fixture,
            variant,
            parse(rate),
            parse(seconds),
            parse(seed),
        ),
        [action, layout, count, variant] if action == "performance" => {
            performance::run(&mut output, layout, parse(count), variant)
        }
        [action] if action == "analytical" => analytical::run(&mut output),
        [help] if help == "--help" => writeln!(
            output,
            "analytical\nsimulate FIXTURE VARIANT HZ SECONDS SEED\nperformance pairs|chain|step POINT_TARGET VARIANT\nFixtures: {}\nVariants: {}",
            fixtures::NAMES.join(" "),
            simulation::VARIANTS.join(" ")
        )
        .map_err(Error::from),
        _ => Err(Error::Invalid("usage: see --help")),
    };
    let flush = output.flush();
    match result.and_then(|()| flush.map_err(Error::from)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("status=incomplete error={error:?} args={args:?}");
            ExitCode::FAILURE
        }
    }
}

fn parse<T: std::str::FromStr>(value: &str) -> Option<T> {
    value.parse().ok()
}
