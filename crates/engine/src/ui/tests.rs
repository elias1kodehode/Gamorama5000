use super::*;
use crate::presentation::PresentationConfig;
use crate::text::{HorizontalAlign as H, VerticalAlign as V};
use crate::viewport::{
    PhysicalPoint, PhysicalRect, Pick2d, ViewportMapping, Visibility2d, WindowMetrics,
};
use crate::{Camera2d, Color};

const FIRST: ButtonId = ButtonId(101);
const NEXT: ButtonId = ButtonId(102);

fn rect(x: f32, y: f32, w: f32, h: f32) -> UiRect {
    UiRect::new([x, y, w, h]).unwrap()
}

const SIZE: [u32; 2] = [160, 120];

#[test]
fn geometry_half_open_inset_scale_and_content() {
    let outer = rect(2.0, 4.0, 10.0, 12.0);
    assert!(outer.contains(LogicalPoint([2.0, 4.0])));
    for p in [[12.0, 4.0], [2.0, 16.0], [1.99, 4.0], [f64::NAN, 4.0]] {
        assert!(!outer.contains(LogicalPoint(p)));
    }
    assert!(!rect(2.0, 4.0, 0.0, 12.0).contains(LogicalPoint([2.0, 4.0])));
    assert_eq!(outer.inset(2.0), Some(rect(4.0, 6.0, 6.0, 8.0)));
    assert_eq!(outer.inset(20.0), Some(rect(7.0, 10.0, 0.0, 0.0)));
    assert_eq!(outer.inset(-1.0), None);
    for bad in [
        [f32::INFINITY, 0.0, 1.0, 1.0],
        [0.0, 0.0, -1.0, 1.0],
        [0.0, 0.0, 1.0, f32::NAN],
        [f32::MAX, 0.0, 1.0, 1.0],
    ] {
        assert!(UiRect::new(bad).is_none());
    }
    assert!(UiScale::new(f32::NAN).is_none());
    assert!(UiScale::new(0.0).is_none());
    let metrics = WindowMetrics::new([1600, 900], 2.0).unwrap();
    let camera = Camera2d::new([37.0, 20.0], 0.5, 2.0).unwrap();
    let view = ViewportMapping::new(
        metrics,
        metrics.full_panel(),
        Visibility2d::Fit {
            reference: [800.0, 600.0],
        },
        camera,
    )
    .unwrap();
    let window = UiRect::window(metrics).unwrap();
    let content = UiRect::content(view).unwrap();
    assert_eq!(window, rect(0.0, 0.0, 800.0, 450.0));
    assert_eq!(content, rect(100.0, 0.0, 600.0, 450.0));
    let scale = UiScale::new(1.25).unwrap();
    assert_eq!(
        scale.place(window, [60.0, 24.0], [4.0, 8.0], H::Start, V::Top),
        Some(rect(5.0, 10.0, 75.0, 30.0))
    );
    assert_eq!(
        scale.place(content, [80.0, 40.0], [0.0; 2], H::Center, V::Middle),
        Some(rect(350.0, 200.0, 100.0, 50.0))
    );
}

struct Driver {
    frame: PresentationFrame,
    input: InputState,
    ui: UiState,
}

impl Driver {
    fn new() -> Self {
        let mut d = Self {
            frame: PresentationFrame::new(PresentationConfig::default()),
            input: Default::default(),
            ui: Default::default(),
        };
        d.input.set_focused(true);
        d.frame.observe(SIZE, 1.0, true);
        d
    }

    fn next(&mut self) {
        if let Some(prepared) = self.frame.prepare() {
            self.frame.did_present(prepared);
        }
        self.input.finish_update();
        self.frame.finish_update();
        self.frame.begin_frame(None);
    }

    fn pointer(&mut self, p: [f64; 2]) {
        self.frame
            .observe_pointer(PhysicalPoint(p), self.input.is_focused());
    }

    fn event(&mut self, pressed: bool, p: [f64; 2]) {
        self.pointer(p);
        self.event_at_pointer(MouseButton::Left, pressed);
    }

    fn event_at_pointer(&mut self, button: MouseButton, pressed: bool) {
        assert!(self.input.set_mouse_button(button, pressed));
        self.frame.record_pointer_button(button, pressed);
    }

    fn resolve(
        &mut self,
        screen: u64,
        modal: bool,
        regions: &[(ButtonId, UiRect, bool)],
    ) -> ResolvedUi<'_> {
        let mut registration = self.ui.begin(screen, modal);
        for &(id, rect, enabled) in regions {
            registration.button(id, rect, enabled).unwrap();
        }
        registration.resolve(&self.frame, &self.input)
    }

    fn ready(&mut self, modal: bool, regions: &[(ButtonId, UiRect, bool)]) {
        for _ in 0..3 {
            self.next();
            self.resolve(1, modal, regions);
        }
        self.next();
    }
}

fn controls() -> [(ButtonId, UiRect, bool); 2] {
    [
        (FIRST, rect(10.0, 10.0, 35.0, 25.0), true),
        (NEXT, rect(30.0, 15.0, 30.0, 25.0), true),
    ]
}

#[test]
fn recorded_positions_frontmost_and_ordered_pairs() {
    let buttons = controls();
    let mut d = Driver::new();
    d.ready(false, &buttons);
    for _ in 0..2 {
        d.event(true, [40.0, 20.0]);
        d.event(false, [40.0, 20.0]);
    }
    d.pointer([13.0, 12.0]);
    let result = d.resolve(1, false, &buttons);
    assert_eq!(result.button(NEXT).unwrap().activations, 2);
    assert_eq!(result.button(FIRST).unwrap().state, ButtonState::Hovered);
    assert_eq!(result.button(FIRST).unwrap().activations, 0);
    assert!((0..4).all(|i| !result.world_available(i)));
    let replay = d.resolve(1, false, &buttons);
    assert_eq!(replay.button(NEXT).unwrap().activations, 0);
    assert!(!replay.world_available(0));
}

#[test]
fn captured_drag_and_release_outside_stay_consumed() {
    let buttons = controls();
    let mut d = Driver::new();
    d.ready(false, &buttons);
    d.event(true, [12.0, 12.0]);
    let result = d.resolve(1, false, &buttons);
    assert_eq!(result.button(FIRST).unwrap().state, ButtonState::Pressed);
    d.next();
    d.pointer([52.0, 23.0]);
    let result = d.resolve(1, false, &buttons);
    assert_eq!(result.button(NEXT).unwrap().state, ButtonState::Normal);
    d.next();
    d.event(false, [52.0, 23.0]);
    let result = d.resolve(1, false, &buttons);
    assert!(!result.world_available(0));
    for id in [FIRST, NEXT] {
        assert_eq!(result.button(id).unwrap().activations, 0);
    }
    d.next();
    d.event(true, [80.0, 80.0]);
    d.event(false, [12.0, 12.0]);
    let result = d.resolve(1, false, &buttons);
    assert!(result.world_available(0) && result.world_available(1));
    assert_eq!(result.button(FIRST).unwrap().activations, 0);
}

#[test]
fn disabled_regions_are_ineligible_and_modal_closure_routes_nothing() {
    let mut buttons = controls();
    buttons[1].2 = false;
    let mut d = Driver::new();
    d.ready(true, &buttons);
    d.event(true, [40.0, 20.0]);
    d.event(false, [40.0, 20.0]);
    d.event(true, [80.0, 80.0]);
    d.event(false, [80.0, 80.0]);
    let result = d.resolve(1, true, &buttons);
    assert_eq!(result.button(NEXT).unwrap().state, ButtonState::Disabled);
    assert_eq!(result.button(FIRST).unwrap().activations, 1);
    assert!((0..4).all(|i| !result.world_available(i)));
    // Resolving again in the callback for a newly opened screen cannot replay.
    assert!((0..4).all(|i| !d.resolve(2, false, &[]).world_available(i)));
    d.next();
    d.resolve(2, false, &[]);
    d.next();
    d.event(true, [80.0, 80.0]);
    d.event(false, [80.0, 80.0]);
    let result = d.resolve(2, false, &[]);
    assert!(result.world_available(0) && result.world_available(1));
}

#[test]
fn visual_order_blocking_panel_and_secondary_capture() {
    let mut d = Driver::new();
    let region = rect(10.0, 10.0, 80.0, 80.0);
    for _ in 0..4 {
        d.next();
        let mut r = d.ui.begin(1, false);
        r.button(FIRST, region, true).unwrap();
        r.block(region).unwrap();
        r.resolve(&d.frame, &d.input);
    }
    d.next();
    d.event(true, [14.0, 14.0]);
    d.event(false, [94.0, 94.0]);
    d.pointer([20.0, 20.0]);
    d.event_at_pointer(MouseButton::Right, true);
    d.pointer([100.0, 100.0]);
    d.event_at_pointer(MouseButton::Right, false);
    let mut r = d.ui.begin(1, false);
    r.button(FIRST, region, true).unwrap();
    r.block(region).unwrap();
    let result = r.resolve(&d.frame, &d.input);
    assert_eq!(result.button(FIRST).unwrap().activations, 0);
    assert!((0..4).all(|i| !result.world_available(i)));
}

#[test]
fn cancellation_on_geometry_screen_disable_or_removal_keeps_release_owned() {
    for case in 0..4 {
        let mut d = Driver::new();
        let buttons = controls();
        d.ready(false, &buttons);
        d.event(true, [12.0, 12.0]);
        d.resolve(1, false, &buttons);
        d.next();
        let mut changed = buttons.to_vec();
        let mut screen = 1;
        match case {
            0 => changed[0].1 = rect(8.0, 8.0, 35.0, 25.0),
            1 => screen = 2,
            2 => changed[0].2 = false,
            _ => {
                changed.remove(0);
            }
        }
        d.resolve(screen, false, &changed);
        d.next();
        d.event(false, [12.0, 12.0]);
        let result = d.resolve(screen, false, &changed);
        assert!(!result.world_available(0));
        assert!(
            result
                .button(FIRST)
                .is_none_or(|response| response.activations == 0)
        );
    }
}

#[test]
fn panel_change_cancels_capture_on_layout_change_and_keeps_overlay_interactive() {
    let mut d = Driver::new();
    let original = [(FIRST, rect(8.0, 7.0, 40.0, 22.0), true)];
    d.ready(false, &original);
    d.event(true, [20.0, 14.0]);
    assert_eq!(
        d.resolve(1, false, &original).button(FIRST).unwrap().state,
        ButtonState::Pressed
    );
    d.frame.set_world_panel(Some(PhysicalRect {
        origin: [30, 40],
        size: [109, 65],
    }));
    d.next();
    let moved = [(FIRST, rect(9.0, 7.0, 40.0, 22.0), true)];
    d.event(false, [20.0, 14.0]);
    assert_eq!(
        d.frame.pointer_button_events()[0].pick(),
        Pick2d::OutsidePanel
    );
    let result = d.resolve(1, false, &moved);
    assert_eq!(result.button(FIRST).unwrap().activations, 0);
    assert!(!result.world_available(0));
    d.next();
    d.event(true, [20.0, 14.0]);
    d.event(false, [20.0, 14.0]);
    assert_eq!(
        d.resolve(1, false, &moved)
            .button(FIRST)
            .unwrap()
            .activations,
        1
    );
    d.ready(true, &moved);
    d.event(true, [80.0, 70.0]);
    d.event(false, [80.0, 70.0]);
    assert!(!d.resolve(1, true, &moved).world_available(0));
}

#[test]
fn focus_loss_overflow_missing_position_and_stale_generation_cancel() {
    let buttons = controls();
    for case in 0..4 {
        let mut d = Driver::new();
        d.ready(false, &buttons);
        d.event(true, [12.0, 12.0]);
        d.resolve(1, false, &buttons);
        d.next();
        match case {
            0 => {
                d.input.set_focused(false);
                d.input.set_focused(true);
                d.event(true, [12.0, 12.0]);
                d.event(false, [12.0, 12.0]);
            }
            1 => {
                d.event(false, [12.0, 12.0]);
                for _ in 0..32 {
                    d.event(true, [12.0, 12.0]);
                    d.event(false, [12.0, 12.0]);
                }
                assert_eq!(d.frame.dropped_pointer_button_events(), 1);
            }
            2 => {
                d.frame.invalidate_pointer();
                d.event_at_pointer(MouseButton::Left, false);
            }
            _ => {
                d.event(false, [12.0, 12.0]);
                d.frame.observe([200, 120], 1.25, true);
            }
        }
        let result = d.resolve(1, false, &buttons);
        assert_eq!(result.button(FIRST).unwrap().activations, 0);
        assert!(!result.world_available(0));
    }
}

#[test]
fn duplicate_and_capacity_fail_closed_and_preserve_registration_bounds() {
    let mut d = Driver::new();
    let buttons: Vec<_> = (0..128)
        .map(|i| (ButtonId(i), rect(0.0, 0.0, 23.0, 23.0), true))
        .collect();
    d.ready(false, &buttons);
    for duplicate in [true, false] {
        d.event(true, [12.0, 12.0]);
        d.event(false, [12.0, 12.0]);
        let mut r = d.ui.begin(1, false);
        for &(id, rect, enabled) in &buttons {
            r.button(id, rect, enabled).unwrap();
        }
        if duplicate {
            assert_eq!(
                r.button(ButtonId(1), buttons[0].1, true),
                Err(RegistrationError::DuplicateButton)
            );
        } else {
            assert_eq!(r.block(buttons[0].1), Err(RegistrationError::Capacity));
        }
        let result = r.resolve(&d.frame, &d.input);
        assert_eq!(result.regions.len(), MAX_REGIONS);
        assert_eq!(result.button(ButtonId(127)).unwrap().activations, 0);
        assert!(!result.world_available(1));
        d.next();
    }
}

#[test]
fn scaled_button_draw_uses_resolved_rectangle_and_scaled_label() {
    use crate::drawing::{BatchKind, LayerProjection, SpriteFrame, TextDraw};
    let (mut fonts, font) = crate::text::tests::catalog();
    let label = fonts.layout(font, "A", crate::text::tests::STYLE).unwrap();
    let scale = UiScale::new(1.5).unwrap();
    let bounds = scale
        .place(
            rect(0.0, 0.0, 160.0, 120.0),
            [40.0, 20.0],
            [8.0, 6.0],
            H::Start,
            V::Top,
        )
        .unwrap();
    assert!(bounds.contains(LogicalPoint([71.9, 38.9])));
    assert!(!bounds.contains(LogicalPoint([72.0, 39.0])));
    let mut d = Driver::new();
    let a = ButtonAppearance {
        panel: PanelStyle {
            background: Color::WHITE,
            border: None,
        },
        tint: Color::WHITE,
    };
    let style = ButtonStyle {
        normal: a,
        hovered: a,
        pressed: a,
        disabled: a,
        padding: 0.0,
    };
    let response = d
        .resolve(1, false, &[(FIRST, bounds, true)])
        .button(FIRST)
        .unwrap();
    UiPainter::new(d.frame.overlay(), scale)
        .button(response, &label, style)
        .unwrap();
    let mut transformed = None;
    let mut text = |draw: TextDraw<'_>| {
        transformed = draw.transform.transform_point([0.0; 2]);
        assert_eq!(draw.transform.scale(), 1.5);
        Ok(())
    };
    let mut primitives = Vec::new();
    let mut output = SpriteFrame::default();
    d.frame
        .overlay
        .append_layer(
            LayerProjection::Configured {
                extent: [160.0, 120.0],
                camera: None,
            },
            &mut primitives,
            &mut output,
            Some(&mut text),
        )
        .unwrap();
    assert_eq!(output.batches[0].kind, BatchKind::Primitive);
    let expected = [2.0 * 12.0 / 160.0 - 1.0, 1.0 - 2.0 * 9.0 / 120.0];
    assert_eq!(primitives[0].position, expected);
    let [w, h] = label.metrics().size().map(f64::from);
    let expected = [42.0 - w * 0.75, 24.0 - h * 0.75];
    for (a, b) in transformed.unwrap().into_iter().zip(expected) {
        assert!((a - b).abs() < 0.0001);
    }
}

#[test]
fn fresh_redraws_paint_copied_responses_without_replaying_interaction() {
    let (mut fonts, font) = crate::text::tests::catalog();
    let label = fonts
        .layout(font, "Mode", crate::text::tests::STYLE)
        .unwrap();
    let appearance = ButtonAppearance {
        panel: PanelStyle {
            background: Color::WHITE,
            border: None,
        },
        tint: Color::WHITE,
    };
    let style = ButtonStyle {
        normal: appearance,
        hovered: appearance,
        pressed: appearance,
        disabled: appearance,
        padding: 0.0,
    };
    let mut d = Driver::new();
    let buttons = controls();
    d.ready(false, &buttons);
    d.event(true, [20.0, 20.0]);
    d.event(false, [20.0, 20.0]);
    let response = d.resolve(1, false, &buttons).button(FIRST).unwrap();
    assert_eq!(response.activations, 1);
    d.frame.finish_update();
    d.input.finish_update();
    let update = d.frame.update_id();
    for _ in 0..4 {
        let mut draw = d.frame.start_redraw(None);
        UiPainter::new(draw.overlay(), UiScale::new(1.0).unwrap())
            .button(response, &label, style)
            .unwrap();
        let prepared = d.frame.prepare().unwrap();
        d.frame.did_present(prepared);
        assert_eq!(d.frame.update_id(), update);
        assert_eq!(d.frame.overlay.command_count(), 2);
        assert!(d.frame.pointer_button_events().is_empty());
        assert_eq!(
            d.resolve(1, false, &buttons)
                .button(FIRST)
                .unwrap()
                .activations,
            0
        );
    }
    d.event(true, [20.0, 20.0]);
    d.frame.begin_update();
    assert_eq!(
        d.resolve(1, false, &buttons).button(FIRST).unwrap().state,
        ButtonState::Pressed
    );
    d.frame.finish_update();
    d.input.finish_update();
    d.event(false, [20.0, 20.0]);
    d.frame.begin_update();
    let changed = [(FIRST, rect(11.0, 11.0, 36.0, 26.0), true), buttons[1]];
    assert_eq!(
        d.resolve(1, false, &changed)
            .button(FIRST)
            .unwrap()
            .activations,
        0
    );
}

#[test]
#[ignore = "focused optimized interaction timings"]
fn performance() {
    for count in [5, 128] {
        let buttons: Vec<_> = (0..count)
            .map(|i| (ButtonId(i), rect(10.0, 10.0, 50.0, 50.0), true))
            .collect();
        let mut d = Driver::new();
        d.ready(false, &buttons);
        let mut measured = std::time::Duration::ZERO;
        for i in 0..22_000 {
            d.event(true, [20.0, 20.0]);
            d.event(false, [20.0, 20.0]);
            let mut registration = d.ui.begin(1, false);
            for &(id, rect, enabled) in &buttons {
                registration.button(id, rect, enabled).unwrap();
            }
            let now = std::time::Instant::now();
            let result = std::hint::black_box(registration.resolve(&d.frame, &d.input));
            let duration = now.elapsed();
            assert_eq!(result.button(ButtonId(count - 1)).unwrap().activations, 1);
            if i >= 2000 {
                measured += duration;
            }
            d.next();
        }
        println!(
            "regions={count},events=2,warmup=2000,samples=20000,total_ns={},mean_ns={}",
            measured.as_nanos(),
            measured.as_nanos() / 20_000
        );
    }
}
