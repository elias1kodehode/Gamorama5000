#![forbid(unsafe_code)]

mod audit;
mod box_box;
mod circle_box;
mod circles;
mod fixtures;
mod manifold;
mod math;
mod observations;
mod reference;
mod shapes;

#[cfg(test)]
mod tests;

fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    let mut args = std::env::args_os().skip(1);
    match (
        args.next().as_deref().and_then(std::ffi::OsStr::to_str),
        args.next(),
    ) {
        (Some("correctness"), None) if audit::run() => ExitCode::SUCCESS,
        (Some("correctness"), None) => ExitCode::FAILURE,
        (Some("observe"), None) => {
            observations::run();
            ExitCode::SUCCESS
        }
        (Some("--help"), None) => {
            println!("usage: physics-geometry correctness|observe");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: physics-geometry correctness|observe");
            ExitCode::FAILURE
        }
    }
}
