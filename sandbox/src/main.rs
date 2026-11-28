use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::{ENGINE_NAME, WindowConfig, run};

fn main() -> ExitCode {
    let config = WindowConfig {
        title: format!("{ENGINE_NAME} Sandbox"),
        width: 1280,
        height: 720,
    };

    let mut report_started = None;
    let mut update_count = 0_u32;
    let mut total_delta = Duration::ZERO;

    let result = run(config, |delta| {
        let now = Instant::now();
        let Some(started) = report_started else {
            report_started = Some(now);
            return;
        };

        update_count += 1;
        total_delta += delta;
        let elapsed = now.duration_since(started);
        if elapsed >= Duration::from_secs(1) {
            let updates_per_second = f64::from(update_count) / elapsed.as_secs_f64();
            let average_delta_ms = (total_delta / update_count).as_secs_f64() * 1000.0;
            println!("{updates_per_second:.1} updates/s | average delta {average_delta_ms:.2} ms");

            report_started = Some(now);
            update_count = 0;
            total_delta = Duration::ZERO;
        }
    });

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
