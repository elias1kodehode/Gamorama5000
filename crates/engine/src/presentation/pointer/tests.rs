use std::f64::consts::FRAC_PI_2;

use crate::Camera2d;
use crate::input::{InputState, MouseButton};
use crate::presentation::{PresentationConfig, PresentationFrame, PresentedFrame};
use crate::viewport::{LogicalPoint, PhysicalPoint, PhysicalRect, Pick2d, Visibility2d};

const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};
const LEFT: MouseButton = MouseButton::Left;

fn centered() -> Camera2d {
    Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap()
}

fn setup() -> (InputState, PresentationFrame) {
    let mut frame = PresentationFrame::new(PresentationConfig {
        visibility: FIT,
        camera: centered(),
        ..Default::default()
    });
    frame.observe([1000, 600], 1.25, true);
    frame.begin_frame(None);
    let mut input = InputState::default();
    input.set_focused(true);
    (input, frame)
}

fn present(frame: &mut PresentationFrame) -> PresentedFrame {
    frame.did_present(frame.prepare().unwrap());
    frame.last_presented().unwrap()
}

fn motion(input: &InputState, frame: &mut PresentationFrame, point: [f64; 2]) {
    frame.observe_pointer(PhysicalPoint(point), input.is_focused());
}

fn button(input: &mut InputState, frame: &mut PresentationFrame, pressed: bool) {
    if input.set_mouse_button(LEFT, pressed) {
        frame.record_pointer_button(LEFT, pressed);
    }
}

fn inside(pick: Pick2d, expected: [f64; 2]) {
    let Pick2d::Inside { world } = pick else {
        panic!("expected world coordinates {expected:?}, observed {pick:?}");
    };
    for (observed, expected) in world.into_iter().zip(expected) {
        assert!(
            (observed - expected).abs() < 1e-9,
            "{observed} != {expected}"
        );
    }
}

#[test]
fn startup_events_are_never_promoted_to_a_future_presentation() {
    let (mut input, mut frame) = setup();
    assert!(frame.pointer().is_none());
    motion(&input, &mut frame, [500.0, 300.0]);
    let point = frame.pointer().unwrap();
    assert_eq!(point.observed_presentation(), None);
    assert_eq!(point.pick_in(frame.last_presented()), Pick2d::Unavailable);
    button(&mut input, &mut frame, true);
    let a = present(&mut frame);
    assert_eq!(frame.pointer_button_events()[0].presentation(), None);
    assert_eq!(frame.pointer_button_events()[0].pick(), Pick2d::Unavailable);
    inside(point.pick_in(Some(a)), [400.0, 300.0]);
}

#[test]
fn physical_logical_and_world_points_have_independent_meaning() {
    let (input, mut frame) = setup();
    let view = present(&mut frame);
    motion(&input, &mut frame, [50.0, 250.0]);
    let point = frame.pointer().unwrap();
    assert_eq!(point.physical(), PhysicalPoint([50.0, 250.0]));
    assert_eq!(point.logical(), LogicalPoint([40.0, 200.0]));
    assert_eq!(point.observed_presentation(), Some(view.identity));
    assert_eq!(point.pick_in(Some(view)), Pick2d::Bar);
    assert_eq!(
        view.mapping
            .physical_to_world_unrestricted(point.physical()),
        Some([-50.0, 250.0])
    );
    motion(&input, &mut frame, [100.0, 0.0]);
    inside(frame.pointer().unwrap().pick_in(Some(view)), [0.0, 0.0]);
    motion(&input, &mut frame, [900.0, 150.0]);
    assert_eq!(frame.pointer().unwrap().pick_in(Some(view)), Pick2d::Bar);
    motion(&input, &mut frame, [-1.0, 150.0]);
    assert_eq!(
        frame.pointer().unwrap().pick_in(Some(view)),
        Pick2d::OutsidePanel
    );
    motion(&input, &mut frame, [f64::NAN, 150.0]);
    assert_eq!(frame.pointer(), None);
}

#[test]
fn panel_change_between_press_and_release_preserves_event_time_mapping() {
    let (mut input, mut frame) = setup();
    let first = present(&mut frame);
    motion(&input, &mut frame, [220.0, 320.0]);
    button(&mut input, &mut frame, true);
    let panel = PhysicalRect {
        origin: [300, 100],
        size: [620, 402],
    };
    frame.start_redraw(None).set_world_panel(Some(panel));
    assert_eq!(frame.last_presented(), Some(first));
    let second = present(&mut frame);
    assert_eq!(
        first.identity.metrics_generation,
        second.identity.metrics_generation
    );
    assert_eq!(second.identity.frame_id.0, first.identity.frame_id.0 + 1);
    assert_eq!(second.mapping.panel(), panel);
    button(&mut input, &mut frame, false);
    let events = frame.pointer_button_events();
    assert_eq!(events[0].presentation(), Some(&first));
    inside(events[0].pick(), [120.0, 320.0]);
    assert_eq!(events[1].presentation(), Some(&second));
    assert_eq!(events[1].pick(), Pick2d::OutsidePanel);
    assert_eq!(
        events[1].position().unwrap().logical(),
        LogicalPoint([176.0, 256.0])
    );
    assert_eq!(
        second.mapping.pick(PhysicalPoint([320.0, 110.0])),
        Pick2d::Bar
    );
    assert_eq!(
        second.mapping.pick(PhysicalPoint([610.0, 301.0])),
        Pick2d::Inside {
            world: [400.0, 300.0]
        }
    );
    let point = frame.pointer().unwrap();
    frame.observe([801, 600], 1.25, true);
    assert!(frame.last_presented().is_none());
    frame.set_world_panel(None);
    assert_eq!(
        point.pick_in(Some(present(&mut frame))),
        Pick2d::Unavailable
    );
    inside(frame.pointer_button_events()[0].pick(), [120.0, 320.0]);
}

#[test]
fn queued_transitions_use_their_own_camera_policy_and_position() {
    let (mut input, mut frame) = setup();
    let a = present(&mut frame);
    motion(&input, &mut frame, [580.0, 340.0]);
    button(&mut input, &mut frame, true);
    button(&mut input, &mut frame, true);

    let camera = Camera2d::new([600.0, 200.0], FRAC_PI_2, 2.0).unwrap();
    frame.set_view(Visibility2d::FixedHeight { height: 600.0 }, camera);
    let b = present(&mut frame);
    assert_eq!(a.identity.metrics_generation, b.identity.metrics_generation);
    let point = frame.pointer().unwrap();
    assert_eq!(point.logical(), LogicalPoint([464.0, 272.0]));
    // Relative to client center the displacement is (80, 40). Divide by
    // zoom and rotate clockwise by 90 degrees to unproject into the world.
    inside(point.pick_in(Some(b)), [580.0, 240.0]);
    motion(&input, &mut frame, [40.0, 300.0]);
    button(&mut input, &mut frame, false);

    frame.set_view(FIT, centered());
    let c = present(&mut frame);
    button(&mut input, &mut frame, true);
    button(&mut input, &mut frame, false);
    frame.set_view(Visibility2d::LegacyLogical, centered());
    let d = present(&mut frame);
    assert_ne!(c.identity, d.identity);

    let events = frame.pointer_button_events();
    assert_eq!(
        events.iter().map(|e| e.pressed).collect::<Vec<_>>(),
        [true, false, true, false]
    );
    assert_eq!(events[0].presentation(), Some(&a));
    inside(events[0].pick(), [480.0, 340.0]);
    assert_eq!(events[1].presentation(), Some(&b));
    inside(events[1].pick(), [600.0, -30.0]);
    assert_eq!(events[2].presentation(), Some(&c));
    assert_eq!(
        events[2].position().unwrap().observed_presentation(),
        Some(b.identity)
    );
    assert_eq!(events[2].pick(), Pick2d::Bar);
    assert_eq!(events[3].pick(), Pick2d::Bar);
    assert_eq!(
        events[0].position().unwrap().physical(),
        PhysicalPoint([580.0, 340.0])
    );
    assert_eq!(
        events[1].position().unwrap().physical(),
        PhysicalPoint([40.0, 300.0])
    );
    assert!(input.is_mouse_button_pressed(LEFT) && input.is_mouse_button_released(LEFT));
    assert!(!input.is_mouse_button_down(LEFT));
}

#[test]
fn resize_and_dpi_round_trip_do_not_revive_current_coordinates() {
    let (mut input, mut frame) = setup();
    let old = present(&mut frame);
    motion(&input, &mut frame, [500.0, 300.0]);
    button(&mut input, &mut frame, true);
    let original_point = frame.pointer().unwrap();

    frame.observe([1200, 700], 1.5, true);
    button(&mut input, &mut frame, false);
    assert_eq!(frame.pointer(), None);
    assert_eq!(frame.pointer_button_events()[1].position(), None);
    assert_eq!(frame.pointer_button_events()[1].presentation(), None);
    motion(&input, &mut frame, [600.0, 420.0]);
    button(&mut input, &mut frame, true);
    assert_eq!(
        frame.pointer_button_events()[2]
            .position()
            .unwrap()
            .logical(),
        LogicalPoint([400.0, 280.0])
    );
    assert_eq!(frame.pointer_button_events()[2].pick(), Pick2d::Unavailable);

    frame.observe([1000, 600], 1.25, true);
    let new = present(&mut frame);
    assert_eq!(frame.pointer(), None);
    assert_eq!(original_point.pick_in(Some(new)), Pick2d::Unavailable);
    let events = frame.pointer_button_events();
    assert_eq!(events[0].presentation(), Some(&old));
    inside(events[0].pick(), [400.0, 300.0]);
    assert_eq!(events[2].presentation(), None);
}

#[test]
fn preparation_and_failed_or_skipped_attempts_do_not_publish() {
    let (mut input, mut frame) = setup();
    let old = present(&mut frame);
    motion(&input, &mut frame, [500.0, 300.0]);
    frame.set_view(FIT, Camera2d::new([800.0, 300.0], 0.0, 1.0).unwrap());
    let unpresented = frame.prepare().unwrap();
    button(&mut input, &mut frame, true);
    inside(frame.pointer_button_events()[0].pick(), [400.0, 300.0]);

    frame.set_view(
        Visibility2d::Fit {
            reference: [-1.0, 600.0],
        },
        centered(),
    );
    assert!(frame.prepare().is_none());
    button(&mut input, &mut frame, false);
    assert_eq!(frame.pointer_button_events()[1].presentation(), Some(&old));

    frame.observe([1000, 600], 1.25, false);
    motion(&input, &mut frame, [500.0, 300.0]);
    assert_eq!(frame.pointer(), None);
    button(&mut input, &mut frame, true);
    frame.observe([1000, 600], 1.25, true);
    frame.did_present(unpresented);
    assert_eq!(frame.last_presented(), None);
    assert_eq!(frame.pointer_button_events()[2].pick(), Pick2d::Unavailable);
}

#[test]
fn focus_cleanup_and_departure_preserve_observed_history() {
    let (mut input, mut frame) = setup();
    let view = present(&mut frame);
    motion(&input, &mut frame, [600.0, 300.0]);
    button(&mut input, &mut frame, true);
    frame.invalidate_pointer();
    input.set_focused(false);
    assert!(input.focus_lost());
    assert!(input.is_mouse_button_released(LEFT) && !input.is_mouse_button_down(LEFT));
    motion(&input, &mut frame, [700.0, 300.0]);
    button(&mut input, &mut frame, false);
    assert_eq!(frame.pointer_button_events().len(), 1);
    assert_eq!(frame.pointer(), None);
    input.set_focused(true);
    button(&mut input, &mut frame, true);
    assert_eq!(frame.pointer_button_events()[1].presentation(), Some(&view));
    assert_eq!(frame.pointer_button_events()[1].pick(), Pick2d::Unavailable);
    motion(&input, &mut frame, [700.0, 300.0]);
    // Native leave, entry and move notifications invalidate only the live point.
    frame.invalidate_pointer();
    button(&mut input, &mut frame, false);
    assert_eq!(frame.pointer_button_events()[2].position(), None);
    inside(frame.pointer_button_events()[0].pick(), [500.0, 300.0]);
}

#[test]
fn bounded_queue_reports_loss_and_resets_after_update() {
    let (mut input, mut frame) = setup();
    present(&mut frame);
    for i in 0..69 {
        motion(&input, &mut frame, [100.0 + f64::from(i), 100.0]);
        button(&mut input, &mut frame, i % 2 == 0);
    }
    let events = frame.pointer_button_events();
    assert_eq!(events.len(), 64);
    for (i, event) in events.iter().enumerate() {
        assert_eq!(event.pressed, i % 2 == 0);
        assert_eq!(
            event.position().unwrap().physical(),
            PhysicalPoint([100.0 + i as f64, 100.0])
        );
    }
    assert_eq!(frame.dropped_pointer_button_events(), 5);
    assert!(input.is_mouse_button_down(LEFT));
    input.finish_update();
    frame.finish_update();
    assert_eq!(frame.dropped_pointer_button_events(), 0);
    assert!(frame.pointer_button_events().is_empty());
    assert!(input.is_mouse_button_down(LEFT));
    assert_eq!(
        frame.pointer().unwrap().physical(),
        PhysicalPoint([168.0, 100.0])
    );
    button(&mut input, &mut frame, false);
    assert_eq!(frame.pointer_button_events().len(), 1);
}

#[test]
fn legacy_state_reports_only_real_mouse_transitions_to_the_application() {
    let mut input = InputState::default();
    assert!(!input.set_mouse_button(LEFT, true));
    input.set_focused(true);
    input.set_cursor_position(Some((440.0, 280.0)));
    assert!(input.set_mouse_button(LEFT, true));
    assert!(!input.set_mouse_button(LEFT, true));
    assert!(input.is_mouse_button_pressed(LEFT));
    input.finish_update();
    assert!(input.is_mouse_button_down(LEFT) && !input.is_mouse_button_pressed(LEFT));
    assert_eq!(input.cursor_position(), Some((440.0, 280.0)));
    assert!(input.set_mouse_button(LEFT, false));
    assert!(!input.set_mouse_button(LEFT, false));
}
