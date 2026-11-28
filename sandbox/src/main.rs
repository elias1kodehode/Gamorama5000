use std::process::ExitCode;

use gamorama5000_engine::{ENGINE_NAME, WindowConfig, run};

fn main() -> ExitCode {
    let config = WindowConfig {
        title: format!("{ENGINE_NAME} Sandbox"),
        width: 1280,
        height: 720,
    };

    match run(config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
