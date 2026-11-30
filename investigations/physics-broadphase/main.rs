#![forbid(unsafe_code)]

// Import the checked geometry exactly as it was used by 009A.1. This
// executable uses the bounds portion of those standalone modules.
#[allow(dead_code)]
#[path = "../physics-geometry/math.rs"]
mod math;
#[allow(dead_code)]
#[path = "../physics-geometry/shapes.rs"]
mod shapes;

mod contract;
mod grid;
mod reference;
mod runner;
mod state;
mod store;
mod sweep;
mod timing;
mod trace;
mod tree;
mod verify;

#[cfg(test)]
mod candidate_tests;
#[cfg(test)]
mod tests;

fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args == ["--help"] {
        println!("{}", runner::USAGE);
        println!(
            "Workloads: {}",
            trace::Family::ALL.map(trace::Family::name).join(", ")
        );
        return ExitCode::SUCCESS;
    }
    let config = match runner::Config::parse(&args) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("status=incomplete error={error:?}\n{}", runner::USAGE);
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = runner::run(config) {
        eprintln!("status=incomplete error={error} args={args:?}");
        if let Some(tick) = error.tick() {
            eprintln!("reproduce: {}", config.reproduction(tick));
        }
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
