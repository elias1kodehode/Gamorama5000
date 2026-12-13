use std::ffi::OsStr;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::{
    ApplicationError, Color, Draw2d, ENGINE_NAME, Key, MouseButton, WindowConfig, run,
};

#[cfg(feature = "asset-png")]
mod assets_demo;
#[cfg(feature = "audio")]
mod audio_demo;
#[cfg(feature = "audio")]
mod audio_spatial;
mod ecs_demo;
#[cfg(feature = "text")]
mod interpolation_demo;
#[cfg(feature = "text")]
mod native_input_demo;
#[cfg(feature = "text")]
mod offscreen_demo;
#[cfg(feature = "text")]
mod physics_ccd_demo;
mod physics_demo;
mod physics_lab;
#[cfg(feature = "text")]
mod physics_materials_demo;
#[cfg(all(feature = "text", feature = "profiling"))]
mod physics_performance_demo;
#[cfg(feature = "text")]
mod physics_queries_demo;
mod physics_scene_demo;
#[cfg(feature = "text")]
mod physics_sensors_snapshots_demo;
#[cfg(feature = "text")]
mod physics_transactions_angular_demo;
#[cfg(feature = "text")]
mod presentation_lab;
mod scene_demo;
mod sprites;
#[cfg(feature = "text")]
mod studio;
#[cfg(feature = "text")]
mod text_demo;
#[cfg(feature = "text")]
mod ui_demo;
mod viewport_demo;
mod world;

const DEMO_KEYS: [Key; 5] = [Key::W, Key::A, Key::S, Key::D, Key::Space];
const DEMO_MOUSE_BUTTONS: [MouseButton; 3] =
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
const PLAYER_SIZE: (f32, f32) = (96.0, 72.0);
const PLAYER_SPEED: f32 = 260.0;

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let mode = first.as_deref().and_then(OsStr::to_str);
    match mode {
        None if first.is_none() => {}
        Some(
            "--primitives"
            | "--sprites"
            | "--viewport-demo"
            | "--offscreen-demo"
            | "--interpolation-demo"
            | "--presentation-lab"
            | "--text-demo"
            | "--ui-demo"
            | "--ecs"
            | "--scene"
            | "--physics"
            | "--physics-scene"
            | "--physics-interaction"
            | "--physics-lab"
            | "--physics-materials"
            | "--physics-queries"
            | "--physics-ccd"
            | "--physics-rotational-ccd"
            | "--physics-sensors-snapshots"
            | "--physics-transactions-angular"
            | "--physics-performance"
            | "--physics-ccd-scalability"
            | "--physics-parallel"
            | "--physics-parallel-solver"
            | "--native-input"
            | "--studio"
            | "--ui-lab"
            | "--assets"
            | "--audio"
            | "--audio-spatial"
            | "--audio-lab",
        ) => {}
        Some("-h" | "--help") => {
            println!(
                "Run the world camera demo, --sprites for textured drawing, --primitives for the original scene, --ecs for particles, --scene [--scene-file PATH] for the authored arena, --physics for rigid bodies, or --physics-scene [--scene-file PATH] [--save-file PATH] for authored rigid bodies. --physics-interaction adds event and mouse query overlays to the authored scene."
            );
            println!("--text-demo, --ui-demo and --offscreen-demo use the optional text feature.");
            println!(
                "--interpolation-demo compares latest and fixed-step interpolated physics poses (text feature)."
            );
            println!("--physics-lab opens the interactive 2D physics laboratory.");
            println!(
                "--physics-materials compares restitution policies and impulses (text feature)."
            );
            println!(
                "--physics-queries inspects spatial queries and detailed contacts (text feature)."
            );
            println!("--physics-ccd compares discrete and continuous simulation (text feature).");
            println!("--physics-rotational-ccd opens nine angular CCD comparisons (text feature).");
            println!(
                "--physics-sensors-snapshots opens the sensor and world-branch labs (text feature)."
            );
            println!(
                "--physics-transactions-angular opens the edit, sweep and angular sensor labs (text feature)."
            );
            println!(
                "--physics-performance opens the factory performance lab (text and profiling features)."
            );
            println!(
                "--physics-ccd-scalability opens the CCD scalability lab (text and profiling features)."
            );
            println!(
                "--physics-parallel opens the geometry and prediction labs (text and profiling features)."
            );
            println!("--physics-parallel-solver opens the constraint island laboratory.");
            println!("--native-input [--trace] opens the native interaction lab (text feature).");
            println!(
                "--studio and --ui-lab open the scene editor and component laboratory. --watch enables GCSS reload."
            );
            println!(
                "--presentation-lab [--redraw-hz 30|60|120|240] opens the integrated laboratory (text feature)."
            );
            println!(
                "--viewport-demo opens the direct world and overlay presentation demonstration."
            );
            #[cfg(feature = "asset-png")]
            println!(
                "--assets [--asset-root DIR] [--scene-texture KEY] opens the PNG atlas demonstration."
            );
            #[cfg(feature = "audio")]
            println!(
                "--audio, --audio-spatial and --audio-lab [--disabled-audio | --strict-audio] open audio demonstrations."
            );
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!(
                "Unknown sandbox argument {:?}. Use --help for options.",
                first.as_deref().unwrap_or_default()
            );
            return ExitCode::FAILURE;
        }
    }
    let config = WindowConfig {
        title: format!("{ENGINE_NAME} Sandbox"),
        width: 1280,
        height: 720,
    };
    match mode {
        #[cfg(feature = "audio")]
        Some("--audio") => return audio_demo::run_demo(config, arguments),
        #[cfg(feature = "audio")]
        Some("--audio-spatial") => return audio_spatial::run_demo(config, arguments),
        #[cfg(feature = "audio")]
        Some("--audio-lab") => return audio_spatial::run_lab(config, arguments),
        #[cfg(not(feature = "audio"))]
        Some("--audio" | "--audio-spatial" | "--audio-lab") => {
            eprintln!("The audio demonstration requires the audio feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "asset-png")]
        Some("--assets") => return assets_demo::run(config, arguments),
        #[cfg(not(feature = "asset-png"))]
        Some("--assets") => {
            eprintln!("The asset demonstration requires the asset-png feature.");
            return ExitCode::FAILURE;
        }
        Some("--scene") => return scene_demo::run(config, arguments),
        Some("--ecs") => return ecs_demo::run(config),
        Some("--physics") => return physics_demo::run(config),
        Some("--physics-lab") => return physics_lab::run(config, arguments),
        #[cfg(feature = "text")]
        Some("--physics-ccd") => return exit_with(physics_ccd_demo::run(config)),
        #[cfg(feature = "text")]
        Some("--native-input") => return native_input_demo::launch(config, arguments),
        #[cfg(feature = "text")]
        Some("--studio" | "--ui-lab") => {
            return studio::launch(config, arguments, mode == Some("--ui-lab"));
        }
        #[cfg(not(feature = "text"))]
        Some("--studio" | "--ui-lab") => {
            eprintln!("Studio requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(not(feature = "text"))]
        Some("--native-input") => {
            eprintln!("The native input lab requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--physics-rotational-ccd") => {
            return exit_with(physics_ccd_demo::run_angular(config));
        }
        #[cfg(not(feature = "text"))]
        Some("--physics-ccd" | "--physics-rotational-ccd") => {
            eprintln!("The CCD demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--physics-sensors-snapshots") => {
            return exit_with(physics_sensors_snapshots_demo::run(config));
        }
        #[cfg(not(feature = "text"))]
        Some("--physics-sensors-snapshots") => {
            eprintln!("The sensor and snapshot labs require the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--physics-transactions-angular") => {
            return exit_with(physics_transactions_angular_demo::run(config));
        }
        #[cfg(not(feature = "text"))]
        Some("--physics-transactions-angular") => {
            eprintln!("The transaction and angular labs require the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(all(feature = "text", feature = "profiling"))]
        Some("--physics-performance") => return exit_with(physics_performance_demo::run(config)),
        #[cfg(all(feature = "text", feature = "profiling"))]
        Some("--physics-ccd-scalability") => {
            return physics_performance_demo::scalability::launch(config, arguments);
        }
        #[cfg(all(feature = "text", feature = "profiling"))]
        Some("--physics-parallel") => {
            return physics_performance_demo::parallel::launch_lab(config, arguments);
        }
        #[cfg(all(feature = "text", feature = "profiling"))]
        Some("--physics-parallel-solver") => {
            return physics_performance_demo::solver::launch(config, arguments);
        }
        #[cfg(not(all(feature = "text", feature = "profiling")))]
        Some(
            "--physics-performance"
            | "--physics-ccd-scalability"
            | "--physics-parallel"
            | "--physics-parallel-solver",
        ) => {
            eprintln!("Physics performance labs require the text and profiling features.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--physics-queries") => return exit_with(physics_queries_demo::run(config)),
        #[cfg(not(feature = "text"))]
        Some("--physics-queries") => {
            eprintln!("The physics query demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--physics-materials") => return exit_with(physics_materials_demo::run(config)),
        #[cfg(not(feature = "text"))]
        Some("--physics-materials") => {
            eprintln!("The physics materials demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        Some("--physics-scene" | "--physics-interaction") => {
            return physics_scene_demo::run(
                config,
                arguments,
                mode == Some("--physics-interaction"),
            );
        }
        Some("--sprites") => return exit_with(sprites::run(config)),
        #[cfg(feature = "text")]
        Some("--presentation-lab") => return presentation_lab::launch(config, arguments),
        #[cfg(not(feature = "text"))]
        Some("--presentation-lab") => {
            eprintln!("The presentation laboratory requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--text-demo") => {
            let option = arguments.next();
            if arguments.next().is_some() {
                return ExitCode::FAILURE;
            }
            return exit_with(text_demo::run(config, option.as_deref()));
        }
        #[cfg(not(feature = "text"))]
        Some("--text-demo") => {
            eprintln!("The text demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--ui-demo") => {
            let option = arguments.next();
            if arguments.next().is_some()
                || option.as_deref().is_some_and(|arg| arg != "--validate")
            {
                eprintln!("Usage: --ui-demo [--validate]");
                return ExitCode::FAILURE;
            }
            return exit_with(ui_demo::run(config, option.is_some()));
        }
        #[cfg(not(feature = "text"))]
        Some("--ui-demo") => {
            eprintln!("The UI demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--offscreen-demo") => {
            let option = arguments.next();
            if arguments.next().is_some() {
                eprintln!("Usage: --offscreen-demo [--validate | --measure]");
                return ExitCode::FAILURE;
            }
            return exit_with(offscreen_demo::run(config, option.as_deref()));
        }
        #[cfg(not(feature = "text"))]
        Some("--offscreen-demo") => {
            eprintln!("The offscreen demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        #[cfg(feature = "text")]
        Some("--interpolation-demo") => {
            let option = arguments.next();
            let mode = match option.as_deref().and_then(OsStr::to_str) {
                None if option.is_none() => None,
                Some("--validate") => Some(interpolation_demo::ValidationMode::Short),
                Some("--validate-lifecycle") => Some(interpolation_demo::ValidationMode::Lifecycle),
                _ => {
                    eprintln!("Usage: --interpolation-demo [--validate | --validate-lifecycle]");
                    return ExitCode::FAILURE;
                }
            };
            if arguments.next().is_some() {
                eprintln!("Usage: --interpolation-demo [--validate | --validate-lifecycle]");
                return ExitCode::FAILURE;
            }
            if option.is_some() && !cfg!(feature = "profiling") {
                eprintln!("Interpolation validation requires the profiling feature.");
                return ExitCode::FAILURE;
            }
            return exit_with(interpolation_demo::run(config, mode));
        }
        #[cfg(not(feature = "text"))]
        Some("--interpolation-demo") => {
            eprintln!("The interpolation demonstration requires the text feature.");
            return ExitCode::FAILURE;
        }
        Some("--viewport-demo") => {
            let sequence = arguments.next();
            if sequence
                .as_deref()
                .is_some_and(|arg| arg != "--validation-sequence")
                || arguments.next().is_some()
            {
                eprintln!("Usage: --viewport-demo [--validation-sequence]");
                return ExitCode::FAILURE;
            }
            return exit_with(viewport_demo::run(config, sequence.is_some()));
        }
        None => return exit_with(world::run(config)),
        _ => {}
    }

    let mut report_started = None;
    let mut update_count = 0_u32;
    let mut total_delta = Duration::ZERO;
    let mut cursor_was_available = false;
    let mut player_position = (80.0, 440.0);

    let result = run(config, |delta, input, draw| {
        let now = Instant::now();
        let direction = (
            i8::from(input.is_key_down(Key::D)) - i8::from(input.is_key_down(Key::A)),
            i8::from(input.is_key_down(Key::S)) - i8::from(input.is_key_down(Key::W)),
        );
        player_position = move_rectangle(player_position, direction, delta, draw.viewport_size());
        let cursor_position = input.cursor_position();
        draw_demo(draw, player_position, cursor_position);

        for key in DEMO_KEYS {
            if input.is_key_pressed(key) {
                println!("Key {key:?} pressed");
            }
            if input.is_key_released(key) {
                println!("Key {key:?} released");
            }
        }
        for button in DEMO_MOUSE_BUTTONS {
            if input.is_mouse_button_pressed(button) {
                println!("Mouse button {button:?} pressed");
            }
            if input.is_mouse_button_released(button) {
                println!("Mouse button {button:?} released");
            }
        }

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

            let held_keys = DEMO_KEYS
                .into_iter()
                .filter(|&key| input.is_key_down(key))
                .collect::<Vec<_>>();
            let held_buttons = DEMO_MOUSE_BUTTONS
                .into_iter()
                .filter(|&button| input.is_mouse_button_down(button))
                .collect::<Vec<_>>();
            if !held_keys.is_empty() || !held_buttons.is_empty() {
                println!("Held input | keys {held_keys:?} | mouse buttons {held_buttons:?}");
            }

            if let Some((x, y)) = cursor_position {
                println!("Cursor position ({x:.1}, {y:.1}) logical pixels");
            } else if cursor_was_available {
                println!("Cursor position unavailable");
            }
            cursor_was_available = cursor_position.is_some();

            report_started = Some(now);
            update_count = 0;
            total_delta = Duration::ZERO;
        }
    });

    exit_with(result)
}

fn exit_with(result: Result<(), ApplicationError>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn draw_demo(
    draw: &mut Draw2d,
    (player_x, player_y): (f32, f32),
    cursor_position: Option<(f64, f64)>,
) {
    let blue = Color::rgba(0.10, 0.49, 0.81, 1.0);
    let pale = Color::rgba(0.75, 0.84, 0.92, 1.0);
    let amber = Color::rgba(0.90, 0.56, 0.06, 1.0);

    draw.set_clear_color(Color::rgba(0.015, 0.022, 0.04, 1.0));
    draw.fill_circle(92.0, 140.0, 14.0, blue);
    draw.fill_circle(173.0, 140.0, 30.0, blue);
    draw.fill_circle(297.0, 140.0, 58.0, blue);
    draw.stroke_circle(
        350.0,
        174.0,
        66.0,
        18.0,
        Color::rgba(0.90, 0.56, 0.06, 0.65),
    );
    draw.stroke_circle(514.0, 140.0, 42.0, 6.0, pale);
    draw.stroke_rectangle(
        720.0,
        76.0,
        340.0,
        164.0,
        14.0,
        Color::rgba(0.70, 0.22, 0.55, 0.60),
    );

    draw.draw_line([675.0, 364.0], [931.0, 364.0], 8.0, blue);
    draw.draw_line([1020.0, 334.0], [1020.0, 535.0], 12.0, pale);
    draw.draw_line([690.0, 529.0], [936.0, 419.0], 16.0, amber);

    draw.fill_rectangle(
        player_x,
        player_y,
        PLAYER_SIZE.0,
        PLAYER_SIZE.1,
        Color::rgba(0.10, 0.80, 0.38, 1.0),
    );
    if let Some((cursor_x, cursor_y)) = cursor_position {
        let center = [
            player_x + PLAYER_SIZE.0 * 0.5,
            player_y + PLAYER_SIZE.1 * 0.5,
        ];
        draw.draw_line(
            center,
            [cursor_x as f32, cursor_y as f32],
            5.0,
            Color::rgba(0.92, 0.93, 0.98, 0.88),
        );
    }
}

fn move_rectangle(
    (mut x, mut y): (f32, f32),
    (horizontal, vertical): (i8, i8),
    delta: Duration,
    (viewport_width, viewport_height): (f32, f32),
) -> (f32, f32) {
    if viewport_width <= 0.0 || viewport_height <= 0.0 {
        return (x, y);
    }

    let horizontal = f32::from(horizontal);
    let vertical = f32::from(vertical);
    let length = horizontal.hypot(vertical);
    if length > 0.0 {
        let distance = PLAYER_SPEED * delta.as_secs_f32();
        x += (horizontal / length) * distance;
        y += (vertical / length) * distance;
    }

    (
        x.clamp(0.0, (viewport_width - PLAYER_SIZE.0).max(0.0)),
        y.clamp(0.0, (viewport_height - PLAYER_SIZE.1).max(0.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_at_the_same_speed_with_diagonal_input() {
        let delta = Duration::from_millis(100);
        let viewport = (1280.0, 720.0);
        let start = (200.0, 200.0);
        let straight = move_rectangle(start, (1, 0), delta, viewport);
        let diagonal = move_rectangle(start, (1, -1), delta, viewport);

        let straight_distance = straight.0 - start.0;
        let diagonal_distance = (diagonal.0 - start.0).hypot(diagonal.1 - start.1);
        assert!((straight_distance - 26.0).abs() < 0.001);
        assert!((diagonal_distance - straight_distance).abs() < 0.001);
        assert!(diagonal.0 > start.0 && diagonal.1 < start.1);
    }

    #[test]
    fn movement_uses_elapsed_time() {
        let viewport = (1280.0, 720.0);
        let start = (200.0, 200.0);
        let one_step = move_rectangle(start, (1, 0), Duration::from_millis(100), viewport);
        let half_step = move_rectangle(start, (1, 0), Duration::from_millis(50), viewport);
        let two_steps = move_rectangle(half_step, (1, 0), Duration::from_millis(50), viewport);

        assert!((one_step.0 - two_steps.0).abs() < 0.001);
        assert_eq!(one_step.1, two_steps.1);
    }

    #[test]
    fn clamps_to_the_viewport_even_when_it_is_smaller_than_the_rectangle() {
        let delta = Duration::from_millis(100);
        let viewport = (200.0, 120.0);
        assert_eq!(
            move_rectangle((95.0, 45.0), (1, 1), delta, viewport),
            (104.0, 48.0)
        );
        assert_eq!(
            move_rectangle((5.0, 5.0), (-1, -1), delta, viewport),
            (0.0, 0.0)
        );
        assert_eq!(
            move_rectangle((95.0, 45.0), (0, 0), delta, (32.0, 50.0)),
            (0.0, 0.0)
        );
    }

    #[test]
    fn preserves_position_when_the_viewport_has_no_area() {
        let position = (80.0, 440.0);
        assert_eq!(
            move_rectangle(position, (1, 0), Duration::from_millis(100), (0.0, 720.0)),
            position
        );
    }
}
