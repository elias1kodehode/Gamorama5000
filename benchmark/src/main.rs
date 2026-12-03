mod config;
mod report;
mod sampling;
mod sprites;
mod workload;

use std::cell::{Cell, RefCell};
use std::process::{Command, ExitCode};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gamorama5000_engine::presentation::PresentationConfig;
use gamorama5000_engine::profiling::{
    CpuProfiler, ENGINE_VERSION, ProfileControl, ProfileEvent, run_profiled,
    run_profiled_presented_with_textures, run_profiled_with_textures,
};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{Camera2d, WindowConfig};

use crate::config::{Config, HELP, Mode};
use crate::report::Report;
use crate::sampling::{NativeCapture, intervals};
use crate::sprites::SpriteScene;
use crate::workload::{HEIGHT, Scene, WIDTH};

const CPU_SAMPLE_LIMIT: usize = 20_000;
const UPDATE_BUDGET_MS: f64 = 1_000.0 / 60.0;

fn main() -> ExitCode {
    let config = match Config::parse(std::env::args().skip(1)) {
        Ok(Some(config)) => config,
        Ok(None) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}\nRun with --help for valid arguments.");
            return ExitCode::from(2);
        }
    };
    match run_benchmark(&config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Benchmark failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_benchmark(config: &Config) -> Result<(), String> {
    let scene = config.sprites.is_none().then(|| Scene::new(config));
    let mut report = build_report(config, scene.as_ref());
    let result = match config.mode {
        Mode::Cpu => {
            run_cpu(
                config,
                scene.as_ref().expect("CPU mode uses primitive geometry"),
                &mut report,
            );
            Ok(())
        }
        Mode::Window => run_window(config, scene.as_ref(), &mut report),
    };
    if let Some(path) = &config.csv {
        report
            .write_csv(path)
            .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    }
    report.print().map_err(|error| error.to_string())?;
    result
}

fn build_report(config: &Config, scene: Option<&Scene>) -> Report {
    let mut report = Report::new();
    report.metadata("engine_version", ENGINE_VERSION);
    report.metadata(
        "base_git_revision",
        git_value(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unavailable".into()),
    );
    let dirty = git_value(&["status", "--porcelain", "--untracked-files=normal"]).map_or(
        "unavailable",
        |status| if status.is_empty() { "no" } else { "yes" },
    );
    report.metadata("git_worktree_dirty", dirty);
    report.metadata(
        "build",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
    );
    report.metadata("os", std::env::consts::OS);
    report.metadata("architecture", std::env::consts::ARCH);
    report.metadata(
        "cpu_identifier",
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unavailable".into()),
    );
    report.metadata(
        "logical_parallelism",
        std::thread::available_parallelism()
            .map_or_else(|_| "unavailable".into(), |value| value.to_string()),
    );
    report.metadata("mode", config.mode.as_str());
    if config.presented {
        report.metadata("presentation_path", "configured fit, world only");
    }
    if let Some(sprites) = config.sprites {
        report.metadata("workload", "sprites");
        report.metadata(
            "workload_description",
            "12 x 12 sprites at deterministic static positions",
        );
        report.metadata("sprite_workload", sprites.as_str());
    } else if let Some(scene) = scene {
        report.metadata("workload", config.workload.as_str());
        report.metadata("workload_description", scene.description());
    }
    report.metadata("count", config.count);
    report.metadata("seed", config.seed);
    report.metadata("motion", config.motion.as_str());
    report.metadata("radius", config.radius.as_str());
    if config.transformed {
        report.metadata(
            "transforms",
            "Alternating object scales 1.1 and 0.95, angles 0.12 and -0.09 rad; camera rotation 0.06 rad, zoom 1.2; one screen-space outline",
        );
    }
    report.value("requested_warmup", "s", config.warmup.as_secs_f64());
    report.value("requested_measurement", "s", config.duration.as_secs_f64());
    report
}

fn git_value(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn run_cpu(config: &Config, scene: &Scene, report: &mut Report) {
    let mut cpu = CpuProfiler::new((WIDTH as f32, HEIGHT as f32));
    let warming = Instant::now();
    let mut step = 0;
    while warming.elapsed() < config.warmup {
        cpu.sample(|draw| scene.submit(draw, step));
        step += 1;
    }
    let warmed = warming.elapsed();
    let mut samples = Vec::with_capacity(CPU_SAMPLE_LIMIT);
    let measuring = Instant::now();
    while samples.len() < CPU_SAMPLE_LIMIT && measuring.elapsed() < config.duration {
        let step = samples.len() as u64;
        samples.push(cpu.sample(|draw| scene.submit(draw, step)));
    }
    let measured = measuring.elapsed();

    report.metadata(
        "status",
        if samples.len() == CPU_SAMPLE_LIMIT {
            "complete at sample limit"
        } else {
            "complete"
        },
    );
    report.metadata("logical_viewport", format_args!("{WIDTH}x{HEIGHT}"));
    for name in [
        "physical_viewport",
        "scale_factor",
        "gpu_adapter",
        "gpu_backend",
        "gpu_device_type",
        "present_mode",
    ] {
        report.metadata(name, "unavailable in CPU mode");
    }
    report.value(
        "actual_warmup",
        "s",
        format_args!("{:.6}", warmed.as_secs_f64()),
    );
    report.value(
        "actual_measurement",
        "s",
        format_args!("{:.6}", measured.as_secs_f64()),
    );
    report.value("warmup_iterations", "samples", step);
    report.value("valid_iterations", "samples", samples.len());
    rate(
        report,
        "iterations_per_second",
        "samples/s",
        samples.len() as u64,
        measured,
    );
    report.durations(
        "command_submission",
        samples.iter().map(|sample| sample.callback),
    );
    report.durations(
        "geometry_projection",
        samples.iter().map(|sample| sample.geometry),
    );
    report.durations(
        "vertex_serialization",
        samples.iter().map(|sample| sample.serialization),
    );
    report.durations(
        "combined_cpu_stages",
        samples
            .iter()
            .map(|sample| sample.callback + sample.geometry + sample.serialization),
    );
    report.distribution(
        "commands_per_sample",
        "commands",
        samples.iter().map(|sample| sample.commands as f64),
    );
    report.distribution(
        "vertices_per_sample",
        "vertices",
        samples.iter().map(|sample| sample.vertices as f64),
    );
    report.distribution(
        "triangles_per_sample",
        "triangles",
        samples.iter().map(|sample| (sample.vertices / 3) as f64),
    );
    report.distribution(
        "serialized_bytes_per_sample",
        "bytes",
        samples.iter().map(|sample| sample.serialized_bytes as f64),
    );
}

fn run_window(config: &Config, scene: Option<&Scene>, report: &mut Report) -> Result<(), String> {
    let started = Rc::new(Cell::new(None::<Instant>));
    let observer_start = Rc::clone(&started);
    let capture = Rc::new(RefCell::new(NativeCapture::new(
        config.warmup,
        config.duration,
    )));
    let observer_capture = Rc::clone(&capture);
    let stopped = Cell::new(false);
    let mut step = 0;
    let mut measuring = false;
    let window = WindowConfig {
        title: format!(
            "Gamorama5000 Benchmark - {}",
            config
                .sprites
                .map_or(config.workload.as_str(), |case| case.as_str())
        ),
        width: WIDTH,
        height: HEIGHT,
    };
    let mut admit = || {
        let start = started.get()?;
        let elapsed = start.elapsed();
        if elapsed >= config.warmup + config.duration {
            stopped.set(true);
            return None;
        }
        if !measuring && elapsed >= config.warmup {
            measuring = true;
            step = 0;
        }
        let current = step;
        step += 1;
        Some(current)
    };
    let mut update = |draw: &mut gamorama5000_engine::Draw2d, sprites: Option<&SpriteScene>| {
        let Some(step) = admit() else {
            return ProfileControl::Exit;
        };
        if let Some(sprites) = sprites {
            sprites.submit(draw);
        } else {
            scene
                .expect("ordinary window uses primitive geometry")
                .submit(draw, step);
        }
        ProfileControl::Continue
    };
    let observe = move |event| {
        if let ProfileEvent::Started(window) = &event {
            observer_start.set(Some(window.at));
        }
        observer_capture.borrow_mut().record(event);
    };
    let result = if config.presented {
        let extent = [f64::from(WIDTH), f64::from(HEIGHT)];
        run_profiled_presented_with_textures(
            window,
            PresentationConfig {
                visibility: Visibility2d::Fit { reference: extent },
                camera: Camera2d::new(extent.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
                ..Default::default()
            },
            |registry| {
                SpriteScene::create(
                    registry,
                    crate::sprites::SpriteCase::Shared,
                    config.count,
                    config.seed,
                )
            },
            |sprites, _, _, frame| {
                if admit().is_none() {
                    return ProfileControl::Exit;
                }
                sprites.submit_presented(frame.world());
                ProfileControl::Continue
            },
            observe,
        )
    } else if let Some(case) = config.sprites {
        run_profiled_with_textures(
            window,
            |registry| SpriteScene::create(registry, case, config.count, config.seed),
            |sprites, _, _, draw| update(draw, Some(sprites)),
            observe,
        )
    } else {
        run_profiled(window, |_, _, draw| update(draw, None), observe)
    };
    let capture = capture.borrow();
    let outcome = native_outcome(&capture, result.is_ok(), stopped.get());
    report.metadata("status", outcome.status);
    report.metadata("termination", outcome.termination);
    report.metadata("measured_samples_usable", outcome.measured_samples_usable);
    report.metadata(
        "controlled_comparison_valid",
        outcome.controlled_comparison_valid,
    );
    report_native(report, &capture, Instant::now());
    result.map_err(|error| error.to_string())
}

struct NativeOutcome {
    status: &'static str,
    termination: &'static str,
    measured_samples_usable: bool,
    controlled_comparison_valid: bool,
}

fn native_outcome(
    capture: &NativeCapture,
    event_loop_ok: bool,
    planned_stop: bool,
) -> NativeOutcome {
    let planned_completion = event_loop_ok && planned_stop;
    let termination = if !event_loop_ok {
        "failed"
    } else if !planned_stop {
        "closed before the planned stop"
    } else {
        "planned stop"
    };
    let has_updates = capture.measured.updates != 0;
    let has_presentations = capture.measured.presentations != 0;
    let measured_samples_usable = has_updates && has_presentations;
    let interrupted = capture.interrupted();
    let status = if !planned_completion {
        termination
    } else if interrupted {
        "interrupted, exclude from controlled comparisons"
    } else if !has_updates {
        "no measured updates"
    } else if !has_presentations {
        "no measured presentations"
    } else {
        "complete"
    };

    NativeOutcome {
        status,
        termination,
        measured_samples_usable,
        controlled_comparison_valid: planned_completion && measured_samples_usable && !interrupted,
    }
}

fn report_native(report: &mut Report, capture: &NativeCapture, finished_at: Instant) {
    let (warmed, measured) = capture.elapsed(finished_at);
    if let Some(window) = &capture.window {
        report.metadata(
            "logical_viewport",
            format_args!("{:.2}x{:.2}", window.logical.0, window.logical.1),
        );
        report.metadata(
            "physical_viewport",
            format_args!("{}x{}", window.physical.0, window.physical.1),
        );
        report.metadata("scale_factor", window.scale_factor);
        report.metadata("gpu_adapter", &window.adapter);
        report.metadata("gpu_backend", &window.backend);
        report.metadata("gpu_device_type", &window.device_type);
        report.value("textures_created", "textures", window.textures_created);
        report.value("initial_texture_uploads", "uploads", window.texture_uploads);
        report.metadata(
            "present_mode",
            window.present_mode.as_deref().unwrap_or("unavailable"),
        );
    } else {
        for name in [
            "logical_viewport",
            "physical_viewport",
            "scale_factor",
            "gpu_adapter",
            "gpu_backend",
            "gpu_device_type",
            "present_mode",
        ] {
            report.metadata(name, "unavailable");
        }
    }
    report.value(
        "actual_warmup",
        "s",
        format_args!("{:.6}", warmed.as_secs_f64()),
    );
    report.value(
        "actual_measurement",
        "s",
        format_args!("{:.6}", measured.as_secs_f64()),
    );
    report.value(
        "target_frame_budget",
        "ms",
        format_args!("{UPDATE_BUDGET_MS:.3}"),
    );
    let totals = &capture.measured;
    for (name, unit, value) in [
        ("warmup_updates", "updates", capture.warming.updates),
        (
            "warmup_presentations",
            "frames",
            capture.warming.presentations,
        ),
        (
            "warmup_buffer_allocations",
            "allocations",
            capture.warming.reallocations,
        ),
        (
            "warmup_peak_buffer_capacity",
            "bytes",
            capture.warming.buffer_capacity,
        ),
        (
            "warmup_interruptions",
            "events",
            capture.warming.interruptions,
        ),
        (
            "warmup_nondrawable_updates",
            "updates",
            capture.warming.nondrawable_updates,
        ),
        ("updates", "updates", totals.updates),
        ("presentations", "frames", totals.presentations),
        ("redraw_attempts", "redraws", totals.redraws),
        ("skipped_redraws", "redraws", totals.skipped_redraws),
        (
            "recoverable_acquisition_failures",
            "acquisitions",
            totals.recoverable_failures,
        ),
        ("nondrawable_updates", "updates", totals.nondrawable_updates),
        ("interruptions", "events", totals.interruptions),
        ("update_commands", "commands", totals.update_commands),
        ("render_commands", "commands", totals.render_commands),
        ("sprite_commands", "commands", totals.sprite_commands),
        ("textured_vertices", "vertices", totals.sprite_vertices),
        (
            "untextured_vertices",
            "vertices",
            totals.vertices - totals.sprite_vertices,
        ),
        ("textured_vertex_bytes", "bytes", totals.sprite_vertex_bytes),
        (
            "untextured_vertex_bytes",
            "bytes",
            totals.uploaded_bytes - totals.sprite_vertex_bytes,
        ),
        ("texture_bind_calls", "calls", totals.texture_binds),
        (
            "texture_uploads_observed_total",
            "uploads",
            totals.texture_uploads_total,
        ),
        ("generated_vertices", "vertices", totals.vertices),
        ("generated_triangles", "triangles", totals.vertices / 3),
        ("uploaded_bytes", "bytes", totals.uploaded_bytes),
        ("peak_buffer_capacity", "bytes", totals.buffer_capacity),
        ("buffer_allocations", "allocations", totals.reallocations),
        ("draw_calls", "calls", totals.draw_calls),
        (
            "omitted_update_samples",
            "samples",
            capture.updates.omitted() as u64,
        ),
        (
            "omitted_render_samples",
            "samples",
            capture.redraws.omitted() as u64,
        ),
    ] {
        report.value(name, unit, value);
    }
    rate(
        report,
        "updates_per_second",
        "updates/s",
        totals.updates,
        measured,
    );
    rate(
        report,
        "presentations_per_second",
        "frames/s",
        totals.presentations,
        measured,
    );
    rate(
        report,
        "approximate_upload_throughput",
        "bytes/s",
        totals.uploaded_bytes,
        measured,
    );
    report.durations(
        "update_callback",
        capture.updates.iter().map(|sample| sample.callback),
    );
    report.durations(
        "update_interval",
        intervals(
            capture
                .updates
                .iter()
                .map(|sample| sample.at - sample.callback),
        ),
    );
    let presented = || capture.redraws.iter().filter(|sample| sample.presented);
    report.durations(
        "presentation_interval",
        intervals(presented().map(|sample| sample.at)),
    );
    report.durations(
        "surface_acquisition_all_redraws",
        capture.redraws.iter().map(|sample| sample.acquisition),
    );
    report.durations(
        "render_total_all_redraws",
        capture.redraws.iter().map(|sample| sample.total),
    );
    report.durations(
        "geometry_projection",
        presented().map(|sample| sample.geometry),
    );
    report.durations(
        "vertex_serialization",
        presented().map(|sample| sample.serialization),
    );
    report.durations(
        "buffer_growth",
        presented().map(|sample| sample.buffer_growth),
    );
    report.durations(
        "queue_write_buffer_cpu",
        presented().map(|sample| sample.write_buffer),
    );
    report.durations(
        "render_command_encoding",
        presented().map(|sample| sample.encoding),
    );
    report.durations("queue_submit_cpu", presented().map(|sample| sample.submit));
    report.durations(
        "presentation_call_cpu",
        presented().map(|sample| sample.present),
    );
    let render_without_wait = |sample: &gamorama5000_engine::profiling::RenderSample| {
        sample
            .total
            .saturating_sub(sample.acquisition + sample.present)
    };
    report.durations(
        "render_excluding_acquisition_and_present",
        presented().map(render_without_wait),
    );
    report.distribution(
        "update_budget_consumption",
        "% of 16.667 ms",
        capture.updates.iter().map(|sample| budget(sample.callback)),
    );
    report.distribution(
        "render_budget_consumption",
        "% of 16.667 ms",
        presented().map(|sample| budget(sample.total)),
    );
    report.distribution(
        "render_budget_excluding_acquisition_and_present",
        "% of 16.667 ms",
        presented().map(|sample| budget(render_without_wait(sample))),
    );
    report.distribution(
        "commands_per_update",
        "commands",
        capture.updates.iter().map(|sample| sample.commands as f64),
    );
    report.distribution(
        "commands_per_presentation",
        "commands",
        presented().map(|sample| sample.commands as f64),
    );
    report.distribution(
        "vertices_per_presentation",
        "vertices",
        presented().map(|sample| sample.vertices as f64),
    );
    report.distribution(
        "triangles_per_presentation",
        "triangles",
        presented().map(|sample| (sample.vertices / 3) as f64),
    );
    report.distribution(
        "upload_bytes_per_presentation",
        "bytes",
        presented().map(|sample| sample.uploaded_bytes as f64),
    );
    report.distribution(
        "draw_calls_per_presentation",
        "calls",
        presented().map(|sample| f64::from(sample.draw_calls)),
    );
}

fn budget(duration: Duration) -> f64 {
    duration.as_secs_f64() * 100_000.0 / UPDATE_BUDGET_MS
}

fn rate(report: &mut Report, name: &str, unit: &str, count: u64, elapsed: Duration) {
    if elapsed.is_zero() {
        report.unavailable(name, unit);
    } else {
        report.value(
            name,
            unit,
            format_args!("{:.3}", count as f64 / elapsed.as_secs_f64()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_planned_stop_without_measured_presentations_is_unusable() {
        let mut capture = NativeCapture::new(Duration::from_secs(2), Duration::from_secs(5));
        capture.warming.presentations = 120;
        capture.measured.updates = 300;
        let outcome = native_outcome(&capture, true, true);

        assert_eq!(outcome.termination, "planned stop");
        assert_eq!(outcome.status, "no measured presentations");
        assert!(!outcome.measured_samples_usable);
        assert!(!outcome.controlled_comparison_valid);
    }

    #[test]
    fn interruptions_disqualify_otherwise_usable_samples() {
        let mut capture = NativeCapture::new(Duration::from_secs(2), Duration::from_secs(5));
        capture.measured.updates = 300;
        capture.measured.presentations = 280;
        capture.warming.interruptions = 1;
        let outcome = native_outcome(&capture, true, true);

        assert_eq!(outcome.termination, "planned stop");
        assert!(outcome.measured_samples_usable);
        assert!(!outcome.controlled_comparison_valid);
    }

    #[test]
    fn slow_runs_with_temporary_skips_can_be_valid() {
        let mut capture = NativeCapture::new(Duration::from_secs(2), Duration::from_secs(5));
        capture.measured.updates = 10;
        capture.measured.presentations = 7;
        capture.measured.skipped_redraws = 3;
        capture.measured.recoverable_failures = 3;
        let outcome = native_outcome(&capture, true, true);

        assert_eq!(outcome.status, "complete");
        assert!(outcome.measured_samples_usable);
        assert!(outcome.controlled_comparison_valid);
    }

    #[test]
    fn an_early_close_or_error_can_leave_usable_partial_measurements() {
        let mut capture = NativeCapture::new(Duration::from_secs(2), Duration::from_secs(5));
        capture.measured.updates = 3;
        capture.measured.presentations = 2;

        let early_close = native_outcome(&capture, true, false);
        assert_eq!(early_close.termination, "closed before the planned stop");
        assert!(early_close.measured_samples_usable);
        assert!(!early_close.controlled_comparison_valid);

        let error = native_outcome(&capture, false, true);
        assert_eq!(error.termination, "failed");
        assert!(error.measured_samples_usable);
        assert!(!error.controlled_comparison_valid);
    }
}
