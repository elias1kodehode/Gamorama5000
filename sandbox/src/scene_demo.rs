use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::{Draw2d, InputState, Key, WindowConfig};

mod components;
mod render;
mod simulation;
mod state;

use render::Visuals;
use simulation::advance;
use state::{DemoResult, SceneDemo};

#[cfg(test)]
mod tests;

fn default_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scenes/arena.json")
}

fn authored_output() -> PathBuf {
    let sandbox = Path::new(env!("CARGO_MANIFEST_DIR"));
    sandbox
        .parent()
        .expect("sandbox workspace member")
        .join("target/scene-demo/authored.json")
}

fn source_argument(mut arguments: impl Iterator<Item = OsString>) -> Result<PathBuf, &'static str> {
    match arguments.next() {
        None => Ok(default_source()),
        Some(flag) if flag == "--scene-file" => {
            let path = arguments
                .next()
                .filter(|value| !value.is_empty() && value != "--scene-file")
                .ok_or("--scene-file requires a path")?;
            if arguments.next().is_some() {
                return Err("unexpected argument after --scene-file PATH");
            }
            Ok(path.into())
        }
        Some(_) => Err("use --scene [--scene-file PATH]"),
    }
}

pub(super) fn run(mut config: WindowConfig, arguments: impl Iterator<Item = OsString>) -> ExitCode {
    let source = match source_argument(arguments) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("Scene arguments: {error}");
            return ExitCode::FAILURE;
        }
    };
    let start = Instant::now();
    let mut demo = match SceneDemo::open(&source) {
        Ok(demo) => demo,
        Err(error) => {
            eprintln!("Scene load failed for {}: {error}", source.display());
            return ExitCode::FAILURE;
        }
    };
    let filename = demo
        .source
        .file_name()
        .unwrap_or(demo.source.as_os_str())
        .to_string_lossy();
    config.title.push_str(&format!(" — Scene: {filename}"));
    let destination = authored_output();
    println!("WASD move | Space pause/resume | R reset | F5 reload | F6 save | T show targets");
    println!("Arrows pan | Q/E rotate | Z/X zoom | C reset camera");
    println!("Authored save destination {}", destination.display());
    report(&demo, "load", start);

    let mut camera = crate::world::Scene::new();
    let mut show_targets = false;
    let mut fault_reported = false;
    let update = move |visuals: &mut Visuals,
                       delta: Duration,
                       input: &InputState,
                       draw: &mut Draw2d| {
        camera.update_camera(delta, input, Key::C);
        if input.is_key_pressed(Key::Space) {
            demo.paused = !demo.paused;
            println!("Scene {}", if demo.paused { "paused" } else { "running" });
        }
        if input.is_key_pressed(Key::T) {
            show_targets = !show_targets;
            println!(
                "Scene target lines {}",
                if show_targets { "on" } else { "off" }
            );
        }
        let rebuilt = if input.is_key_pressed(Key::F5) {
            let start = Instant::now();
            let result = demo.reload();
            scene_operation("reload", result, &demo, start);
            true
        } else if input.is_key_pressed(Key::R) {
            let start = Instant::now();
            let result = demo.reset();
            scene_operation("reset", result, &demo, start);
            true
        } else {
            false
        };
        let saved = input.is_key_pressed(Key::F6);
        if saved {
            match demo.save(&destination) {
                Ok(()) => println!("Scene authored save succeeded at {}", destination.display()),
                Err(error) => eprintln!(
                    "Scene authored save failed for {}: {error}",
                    destination.display()
                ),
            }
        }
        let result = (|| -> DemoResult<()> {
            if !rebuilt && !saved {
                let axis = |negative, positive| {
                    f32::from(
                        i8::from(input.is_key_down(positive))
                            - i8::from(input.is_key_down(negative)),
                    )
                };
                advance(
                    &mut demo,
                    [axis(Key::A, Key::D), axis(Key::W, Key::S)],
                    delta,
                )?;
            }
            visuals.draw(&demo, camera.camera(), show_targets, draw)?;
            Ok(())
        })();
        if let Err(error) = result {
            if !fault_reported {
                eprintln!("Scene update failed: {error}");
                fault_reported = true;
            }
        } else {
            fault_reported = false;
        }
    };

    #[cfg(not(feature = "profiling"))]
    let result = gamorama5000_engine::run_with_textures(config, Visuals::create, update);
    #[cfg(feature = "profiling")]
    let mut update = update;
    #[cfg(feature = "profiling")]
    let result = gamorama5000_engine::profiling::run_profiled_with_textures(
        config,
        Visuals::create,
        move |visuals, delta, input, drawing| {
            update(visuals, delta, input, drawing);
            gamorama5000_engine::profiling::ProfileControl::Continue
        },
        profile_summary(),
    );
    crate::exit_with(result)
}

fn scene_operation(operation: &str, result: DemoResult<()>, demo: &SceneDemo, start: Instant) {
    match result {
        Ok(()) => report(demo, operation, start),
        Err(error) => eprintln!(
            "Scene {operation} failed for {}: {error}",
            demo.source.display()
        ),
    }
}

fn report(demo: &SceneDemo, operation: &str, start: Instant) {
    let instance = &demo.accepted.active.instance;
    println!(
        "Scene {operation} succeeded in {:.3} ms | {} | player {:?} | {} bindings, {} runtime entities | {}",
        start.elapsed().as_secs_f64() * 1000.0,
        demo.source.display(),
        demo.name().unwrap_or("unavailable"),
        instance.binding_count(),
        instance.world().diagnostics().live_entities,
        if demo.paused { "paused" } else { "running" },
    );
}

#[cfg(feature = "profiling")]
fn profile_summary() -> impl FnMut(gamorama5000_engine::profiling::ProfileEvent) {
    use gamorama5000_engine::profiling::ProfileEvent;
    let mut started = Instant::now();
    let mut update = Duration::ZERO;
    let mut redraw = Duration::ZERO;
    let mut updates = 0;
    let mut frames = 0;
    move |event| match event {
        ProfileEvent::Update(sample) => {
            update += sample.callback;
            updates += 1;
        }
        ProfileEvent::Render(sample) if sample.presented => {
            redraw += sample.total;
            frames += 1;
            if started.elapsed() >= Duration::from_secs(2) && updates > 0 {
                println!(
                    "Scene profile | {:.3} ms CPU/update incl. drawing | {:.3} ms CPU/redraw | {} draws, {} sprite commands | {} total texture uploads",
                    (update / updates).as_secs_f64() * 1000.0,
                    (redraw / frames).as_secs_f64() * 1000.0,
                    sample.draw_calls,
                    sample.sprite_commands,
                    sample.texture_uploads_total,
                );
                started = Instant::now();
                update = Duration::ZERO;
                redraw = Duration::ZERO;
                updates = 0;
                frames = 0;
            }
        }
        _ => {}
    }
}
