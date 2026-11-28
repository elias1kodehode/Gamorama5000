use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::{ENGINE_NAME, Key, MouseButton, WindowConfig, run};

const DEMO_KEYS: [Key; 5] = [Key::W, Key::A, Key::S, Key::D, Key::Space];
const DEMO_MOUSE_BUTTONS: [MouseButton; 3] =
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle];

fn main() -> ExitCode {
    let config = WindowConfig {
        title: format!("{ENGINE_NAME} Sandbox"),
        width: 1280,
        height: 720,
    };

    let mut report_started = None;
    let mut update_count = 0_u32;
    let mut total_delta = Duration::ZERO;
    let mut cursor_was_available = false;

    let result = run(config, |delta, input| {
        let now = Instant::now();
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

            let cursor_position = input.cursor_position();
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

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
