//! Opt-in measurements of the reducer without OS dispatch or draw work.

use std::hint::black_box;
use std::time::Instant;

use super::*;
use crate::application::{WindowChange, WindowState};
use crate::viewport::{PhysicalPoint, WindowMetrics};

#[test]
#[ignore = "release input reducer measurements"]
fn reducer_measurements() {
    let metrics = WindowMetrics::new([1280, 720], 1.25).unwrap();
    let point = PointerLocation::from_physical(PhysicalPoint([375., 250.]), metrics).unwrap();
    let wheel = InputEvent::Wheel(WheelEvent {
        delta: WheelDelta::Lines([0.125, -0.25]),
        position: Some(WheelPosition::LastMotion(point)),
        modifiers: Modifiers::default(),
        phase: ScrollPhase::Moved,
    });
    let resize = WindowState {
        physical_size: [1280, 720],
        scale_factor: 1.25,
        focused: true,
        active: None,
        minimized: Some(false),
        maximized: false,
        occluded: false,
        drawable: true,
    };
    println!(
        "input-bench,case,trial,updates,received,retained,dropped,coalesced,high_water,reserved,loop_ns"
    );
    for name in [
        "idle", "gameplay", "motion", "wheel", "text", "repeat", "overflow", "resize",
    ] {
        let submit = |input: &mut InputState| match name {
            "idle" => 0,
            "gameplay" => {
                input.key_event(Key::D, true, false);
                input.motion(Some(point));
                input.set_mouse_button(MouseButton::Left, true);
                input.set_mouse_button(MouseButton::Left, false);
                input.key_event(Key::D, false, false);
                5
            }
            "motion" => {
                for delta in 0..32 {
                    let mut point = point;
                    point.physical.0[0] += f64::from(delta);
                    input.motion(Some(black_box(point)));
                }
                32
            }
            "wheel" => {
                for _ in 0..24 {
                    input.record(black_box(wheel.clone()));
                }
                24
            }
            "text" => {
                for _ in 0..8 {
                    input.committed_text(black_box("æøå😀"));
                }
                8
            }
            "repeat" => {
                input.key_event(Key::A, true, false);
                for _ in 0..32 {
                    input.key_event(Key::A, true, true);
                }
                input.key_event(Key::A, false, false);
                34
            }
            "overflow" => {
                for _ in 0..768 {
                    input.record(black_box(wheel.clone()));
                }
                768
            }
            _ => {
                for width in 1180..1188 {
                    input.record(InputEvent::Window {
                        change: WindowChange::Resized([width, 720]),
                        state: black_box(resize),
                    });
                }
                8
            }
        };
        for trial in 0..5 {
            let mut input = InputState::default();
            input.set_focused(true);
            input.set_text_enabled(true);
            for _ in 0..64 {
                submit(&mut input);
                input.finish_update();
            }
            let mut counts = [0; 5];
            let iterations = 4096;
            let start = Instant::now();
            for _ in 0..iterations {
                counts[0] += submit(black_box(&mut input));
                let stats = input.diagnostics();
                counts[1] += input.events().len();
                counts[2] += stats.dropped_events;
                counts[3] += stats.coalesced_moves;
                counts[4] = counts[4].max(stats.high_water);
                input.finish_update();
            }
            let elapsed = start.elapsed().as_nanos();
            let [received, retained, dropped, coalesced, high] = counts;
            println!(
                "input-bench,{name},{trial},{iterations},{received},{retained},{dropped},{coalesced},{high},{},{elapsed}",
                input.diagnostics().reserved_events
            );
        }
    }
}
