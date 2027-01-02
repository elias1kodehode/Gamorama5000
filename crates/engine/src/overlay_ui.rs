//! Lightweight, immediate-style overlay UI for game HUDs and clickable menus.
//!
//! [`OverlayUi`] draws directly into a [`PresentationFrame`]'s overlay layer in
//! top-left Y-down logical coordinates (`[x, y, width, height]`) and tracks
//! whether the pointer interacted with any UI element or modal scrim this tick.
//! Gameplay code can gate world aiming/clicking with `if !ui.consumed_pointer()`.
//!
//! Reach for [`OverlayUi`] for game HUDs, health/cooldown bars, and Title/Pause/
//! Game-Over menus; use [`crate::ui::tree::WidgetTree`] + GCSS when you need
//! text inputs, focus traversal, scrolling containers, tabs, or editor layouts.

#![forbid(unsafe_code)]

use crate::presentation::PresentationFrame;
#[cfg(feature = "text")]
use crate::text::{FontHandle, Fonts, HorizontalAlign, TextStyle, VerticalAlign};
use crate::{Color, InputState, MouseButton};

/// Interaction outcome for one [`OverlayUi`] button during the current tick.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ButtonResponse {
    /// Whether the pointer is currently inside the button rectangle.
    pub hovered: bool,
    /// Whether the primary mouse button is currently held while hovering.
    pub held: bool,
    /// Whether a complete primary-button click/release occurred inside the button this tick.
    pub clicked: bool,
}

/// Visual colors for an [`OverlayUi`] button across interaction states.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayButtonStyle {
    pub normal: Color,
    pub hover: Color,
    pub pressed: Color,
    pub border: Color,
    pub text: Color,
    pub border_width: f32,
}

impl OverlayButtonStyle {
    /// Derives the default button style from an [`OverlayTheme`].
    pub const fn from_theme(theme: OverlayTheme) -> Self {
        Self {
            normal: theme.button_normal,
            hover: theme.button_hover,
            pressed: theme.button_pressed,
            border: theme.button_border,
            text: theme.text,
            border_width: theme.border_width,
        }
    }

    /// Derives an accent button style (for example, emerald PLAY or coral QUIT)
    /// with lighter hover and darker pressed states computed from `fill`.
    pub fn accent(fill: Color) -> Self {
        let [r, g, b, a] = fill.components();
        let hover = Color::rgba(
            r + (1.0 - r) * 0.18,
            g + (1.0 - g) * 0.18,
            b + (1.0 - b) * 0.18,
            a,
        );
        let pressed = Color::rgba(r * 0.72, g * 0.72, b * 0.72, a);
        let border = Color::rgba(
            r + (1.0 - r) * 0.42,
            g + (1.0 - g) * 0.42,
            b + (1.0 - b) * 0.42,
            a,
        );
        Self {
            normal: fill,
            hover,
            pressed,
            border,
            text: Color::srgb_u8(248, 250, 255, 255),
            border_width: 2.0,
        }
    }
}

/// Cohesive color palette and border thickness for [`OverlayUi`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayTheme {
    pub scrim: Color,
    pub panel_bg: Color,
    pub panel_border: Color,
    pub button_normal: Color,
    pub button_hover: Color,
    pub button_pressed: Color,
    pub button_border: Color,
    pub text: Color,
    pub accent: Color,
    pub border_width: f32,
}

impl OverlayTheme {
    /// Clean dark-mode sRGB defaults suitable for HUDs and modal menus.
    pub fn dark() -> Self {
        Self {
            scrim: Color::srgb_u8(8, 10, 16, 180),
            panel_bg: Color::srgb_u8(24, 28, 40, 242),
            panel_border: Color::srgb_u8(78, 92, 122, 255),
            button_normal: Color::srgb_u8(42, 50, 70, 255),
            button_hover: Color::srgb_u8(64, 78, 108, 255),
            button_pressed: Color::srgb_u8(30, 36, 52, 255),
            button_border: Color::srgb_u8(110, 128, 164, 255),
            text: Color::srgb_u8(240, 244, 252, 255),
            accent: Color::srgb_u8(44, 178, 126, 255),
            border_width: 2.0,
        }
    }
}

impl Default for OverlayTheme {
    fn default() -> Self {
        Self::dark()
    }
}

/// Per-tick immediate-mode overlay UI builder bound to a [`PresentationFrame`].
pub struct OverlayUi<'a> {
    frame: &'a mut PresentationFrame,
    input: &'a InputState,
    #[cfg(feature = "text")]
    text: Option<(&'a mut Fonts, FontHandle)>,
    theme: OverlayTheme,
    viewport: [f32; 2],
    pointer: Option<[f64; 2]>,
    consumed_pointer: bool,
}

impl<'a> OverlayUi<'a> {
    /// Starts an overlay UI pass without text fonts (panels, scrims, progress
    /// bars, and untextured interactive boxes).
    pub fn new(frame: &'a mut PresentationFrame, input: &'a InputState) -> Self {
        let viewport = frame
            .metrics()
            .map(|metrics| metrics.logical_size().map(|v| v as f32))
            .unwrap_or([0.0, 0.0]);
        let pointer = frame
            .pointer()
            .map(|obs| obs.logical().0)
            .or_else(|| input.cursor_position().map(|(x, y)| [x, y]))
            .filter(|p| p[0].is_finite() && p[1].is_finite());

        Self {
            frame,
            input,
            #[cfg(feature = "text")]
            text: None,
            theme: OverlayTheme::dark(),
            viewport,
            pointer,
            consumed_pointer: false,
        }
    }

    /// Starts an overlay UI pass with a font catalog and default font for
    /// [`Self::label`], [`Self::button`], and [`Self::button_styled`].
    #[cfg(feature = "text")]
    pub fn with_fonts(
        frame: &'a mut PresentationFrame,
        input: &'a InputState,
        fonts: &'a mut Fonts,
        default_font: FontHandle,
    ) -> Self {
        let mut ui = Self::new(frame, input);
        ui.text = Some((fonts, default_font));
        ui
    }

    /// Replaces the active theme using builder chaining.
    pub fn with_theme(mut self, theme: OverlayTheme) -> Self {
        self.theme = theme;
        self
    }

    /// Returns a copy of the active theme.
    pub const fn theme(&self) -> OverlayTheme {
        self.theme
    }

    /// Replaces the active theme in place.
    pub fn set_theme(&mut self, theme: OverlayTheme) {
        self.theme = theme;
    }

    /// Changes the active font used for subsequent labels and buttons.
    #[cfg(feature = "text")]
    pub fn set_font(&mut self, font: FontHandle) {
        if let Some((_, current)) = &mut self.text {
            *current = font;
        }
    }

    /// Returns the client logical viewport size `[width, height]`.
    pub const fn viewport(&self) -> [f32; 2] {
        self.viewport
    }

    /// Returns the current logical pointer position `[x, y]`, if available.
    pub const fn pointer(&self) -> Option<[f64; 2]> {
        self.pointer
    }

    /// Returns a rectangle of `(width, height)` centered within the viewport.
    pub fn centered_rect(&self, width: f32, height: f32) -> [f32; 4] {
        let w = if width.is_finite() && width > 0.0 {
            width
        } else {
            0.0
        };
        let h = if height.is_finite() && height > 0.0 {
            height
        } else {
            0.0
        };
        [
            (self.viewport[0] - w) * 0.5,
            (self.viewport[1] - h) * 0.5,
            w,
            h,
        ]
    }

    /// Returns `true` if the pointer hovered or clicked any interactive widget
    /// or a blocking modal scrim was drawn during this pass.
    pub const fn consumed_pointer(&self) -> bool {
        self.consumed_pointer
    }

    /// Explicitly marks the pointer as consumed for this frame.
    pub fn consume_pointer(&mut self) {
        self.consumed_pointer = true;
    }

    /// Draws a full-viewport translucent backdrop and marks the pointer as
    /// consumed so modal clicks never leak into world gameplay.
    pub fn scrim(&mut self, color: Color) {
        self.scrim_with_blocking(color, true);
    }

    /// Draws a full-viewport backdrop with explicit pointer-consumption control.
    pub fn scrim_with_blocking(&mut self, color: Color, consume_pointer: bool) {
        if self.viewport[0] > 0.0 && self.viewport[1] > 0.0 {
            self.frame.overlay().fill_rectangle(
                0.0,
                0.0,
                self.viewport[0],
                self.viewport[1],
                color,
            );
        }
        if consume_pointer {
            self.consumed_pointer = true;
        }
    }

    /// Draws a filled panel rectangle with an optional border.
    pub fn panel(&mut self, rect: [f32; 4], fill: Color, border: Color, border_width: f32) {
        if !valid_rect(rect) {
            return;
        }
        let [x, y, w, h] = rect;
        let mut overlay = self.frame.overlay();
        overlay.fill_rectangle(x, y, w, h, fill);
        if border_width.is_finite() && border_width > 0.0 && border.a() > 0.0 {
            overlay.stroke_rectangle(x, y, w, h, border_width, border);
        }
    }

    /// Draws a horizontal meter with `fraction` clamped to `0.0..=1.0`.
    pub fn progress_bar(
        &mut self,
        rect: [f32; 4],
        fraction: f32,
        fill_color: Color,
        bg_color: Color,
        border_color: Color,
    ) {
        if !valid_rect(rect) {
            return;
        }
        let [x, y, w, h] = rect;
        let frac = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut overlay = self.frame.overlay();
        overlay.fill_rectangle(x, y, w, h, bg_color);

        let inset = if border_color.a() > 0.0 && w > 2.0 && h > 2.0 {
            1.0
        } else {
            0.0
        };
        let inner_w = (w - 2.0 * inset).max(0.0);
        let inner_h = (h - 2.0 * inset).max(0.0);
        let fill_w = inner_w * frac;
        if fill_w > 0.0 && inner_h > 0.0 {
            overlay.fill_rectangle(x + inset, y + inset, fill_w, inner_h, fill_color);
        }
        if border_color.a() > 0.0 {
            overlay.stroke_rectangle(x, y, w, h, 1.0, border_color);
        }
    }

    /// Draws and hit-tests an interactive button box without text (available
    /// even when the `text` feature is disabled).
    pub fn interactive_box(&mut self, rect: [f32; 4], style: OverlayButtonStyle) -> ButtonResponse {
        if !valid_rect(rect) {
            return ButtonResponse::default();
        }
        let response = self.evaluate_button(rect);
        let fill = if response.held {
            style.pressed
        } else if response.hovered {
            style.hover
        } else {
            style.normal
        };
        self.panel(rect, fill, style.border, style.border_width);
        response
    }

    /// Draws text anchored vertically in the middle of `rect` with the chosen
    /// horizontal alignment.
    #[cfg(feature = "text")]
    pub fn label(
        &mut self,
        rect: [f32; 4],
        text: &str,
        size: f32,
        color: Color,
        align: HorizontalAlign,
    ) {
        self.label_aligned(rect, text, size, color, align, VerticalAlign::Middle);
    }

    /// Draws text anchored inside `rect` with explicit horizontal and vertical
    /// alignment.
    #[cfg(feature = "text")]
    pub fn label_aligned(
        &mut self,
        rect: [f32; 4],
        text: &str,
        size: f32,
        color: Color,
        horizontal: HorizontalAlign,
        vertical: VerticalAlign,
    ) {
        if !valid_rect(rect) || text.is_empty() {
            return;
        }
        let Some((fonts, font)) = &mut self.text else {
            return;
        };
        let Ok(layout) = fonts.layout(
            *font,
            text,
            TextStyle {
                size,
                line_align: horizontal,
            },
        ) else {
            return;
        };
        let Ok(anchor) = layout.anchor_in(rect, horizontal, vertical) else {
            return;
        };
        let _ = self.frame.overlay().draw_layout(&layout, anchor, color);
    }

    /// Draws an interactive button using the active [`OverlayTheme`], returning
    /// its hover, held, and click state for this tick.
    #[cfg(feature = "text")]
    pub fn button(&mut self, rect: [f32; 4], label: &str, size: f32) -> ButtonResponse {
        self.button_styled(
            rect,
            label,
            size,
            OverlayButtonStyle::from_theme(self.theme),
        )
    }

    /// Draws an interactive button using a custom [`OverlayButtonStyle`] (for
    /// example, [`OverlayButtonStyle::accent`]), returning its interaction state.
    #[cfg(feature = "text")]
    pub fn button_styled(
        &mut self,
        rect: [f32; 4],
        label: &str,
        size: f32,
        style: OverlayButtonStyle,
    ) -> ButtonResponse {
        let response = self.interactive_box(rect, style);
        if valid_rect(rect) && !label.is_empty() {
            self.label_aligned(
                rect,
                label,
                size,
                style.text,
                HorizontalAlign::Center,
                VerticalAlign::Middle,
            );
        }
        response
    }

    fn evaluate_button(&mut self, rect: [f32; 4]) -> ButtonResponse {
        let hovered = self.pointer.is_some_and(|p| rect_contains(rect, p));
        let held = hovered
            && !self.input.focus_lost()
            && self.input.is_mouse_button_down(MouseButton::Left);

        let mut clicked = false;
        let mut event_inside = false;
        let events = self.frame.pointer_button_events();
        if !events.is_empty() {
            for event in events {
                let pos = event.position().map(|obs| obs.logical().0).or(self.pointer);
                if pos.is_some_and(|p| rect_contains(rect, p)) {
                    event_inside = true;
                    if !event.pressed && event.button == MouseButton::Left {
                        clicked = true;
                    }
                }
            }
        } else if hovered
            && !self.input.focus_lost()
            && self.input.is_mouse_button_released(MouseButton::Left)
        {
            clicked = true;
        }

        if hovered || clicked || event_inside {
            self.consumed_pointer = true;
        }

        ButtonResponse {
            hovered,
            held,
            clicked,
        }
    }
}

fn valid_rect(rect: [f32; 4]) -> bool {
    rect.into_iter().all(f32::is_finite) && rect[2] > 0.0 && rect[3] > 0.0
}

fn rect_contains(rect: [f32; 4], point: [f64; 2]) -> bool {
    if !valid_rect(rect) || !point[0].is_finite() || !point[1].is_finite() {
        return false;
    }
    let left = f64::from(rect[0]);
    let top = f64::from(rect[1]);
    let right = left + f64::from(rect[2]);
    let bottom = top + f64::from(rect[3]);
    point[0] >= left && point[0] < right && point[1] >= top && point[1] < bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::PresentationConfig;
    use crate::{AppBuilder, InputScript, WindowConfig};

    #[test]
    fn centered_rect_progress_bar_and_scrim_consumption() {
        #[derive(Default)]
        struct Check {
            viewport: [f32; 2],
            card: [f32; 4],
            non_blocking_consumed: bool,
            blocking_consumed: bool,
            overlay_cmds: usize,
        }

        let empty = InputScript::new();
        let report = AppBuilder::new(WindowConfig {
            title: "OverlayBasics".into(),
            width: 800,
            height: 600,
        })
        .presentation(PresentationConfig::default())
        .with_state(Check::default())
        .run_headless(1, &empty, |state, _dt, input, frame| {
            let mut ui = OverlayUi::new(frame, input);
            state.viewport = ui.viewport();
            state.card = ui.centered_rect(300.0, 200.0);
            ui.scrim_with_blocking(ui.theme().scrim, false);
            state.non_blocking_consumed = ui.consumed_pointer();
            let black = Color::rgba(0.0, 0.0, 0.0, 1.0);
            ui.progress_bar(
                [20.0, 20.0, 120.0, 16.0],
                1.5, // clamped to 1.0
                Color::WHITE,
                black,
                Color::WHITE,
            );
            ui.progress_bar(
                [20.0, 44.0, 120.0, 16.0],
                f32::NAN, // treated as 0.0
                Color::WHITE,
                black,
                Color::WHITE,
            );
            ui.scrim(ui.theme().scrim);
            state.blocking_consumed = ui.consumed_pointer();
            state.overlay_cmds = frame.overlay_command_count();
        })
        .expect("headless run should succeed");

        assert_eq!(report.state.viewport, [800.0, 600.0]);
        assert_eq!(report.state.card, [250.0, 200.0, 300.0, 200.0]);
        assert!(!report.state.non_blocking_consumed);
        assert!(report.state.blocking_consumed);
        assert!(report.state.overlay_cmds >= 5);
    }

    #[test]
    fn interactive_box_handles_hold_click_outside_and_focus_loss() {
        #[derive(Default)]
        struct State {
            held_ticks: u32,
            clicks: u32,
            world_clicks: u32,
        }

        let btn = [100.0, 100.0, 120.0, 40.0];
        let script = InputScript::new()
            // Tick 0: press inside button (held, not clicked yet)
            .cursor_move(0, 150.0, 120.0)
            .mouse_down(0, MouseButton::Left)
            // Tick 1: release inside button -> click 1
            .mouse_up(1, MouseButton::Left)
            // Tick 2: click outside button -> world click, not UI click
            .mouse_click(2, 10.0, 10.0, MouseButton::Left)
            // Tick 3: press inside, then lose focus on tick 4 -> no click
            .cursor_move(3, 150.0, 120.0)
            .mouse_down(3, MouseButton::Left)
            .focus_lost(4);

        let report = AppBuilder::new(WindowConfig {
            title: "OverlayClick".into(),
            width: 400,
            height: 300,
        })
        .presentation(PresentationConfig::default())
        .with_state(State::default())
        .run_headless(5, &script, |state, _dt, input, frame| {
            let mut ui = OverlayUi::new(frame, input);
            let res = ui.interactive_box(btn, OverlayButtonStyle::from_theme(ui.theme()));
            if res.held {
                state.held_ticks += 1;
            }
            if res.clicked {
                state.clicks += 1;
            }
            if !ui.consumed_pointer()
                && !input.focus_lost()
                && input.is_mouse_button_released(MouseButton::Left)
            {
                state.world_clicks += 1;
            }
        })
        .expect("headless run should succeed");

        assert_eq!(report.state.held_ticks, 2);
        assert_eq!(report.state.clicks, 1);
        assert_eq!(report.state.world_clicks, 1);
    }

    #[cfg(feature = "text")]
    #[test]
    fn button_click_consumes_pointer_and_prevents_world_shots() {
        use std::sync::Arc;

        const TEST_FONT: &[u8] =
            include_bytes!("../../../sandbox/assets/fonts/noto-sans-regular.ttf");

        struct Game {
            fonts: Fonts,
            font: FontHandle,
            play_clicks: u32,
            world_shots: u32,
            consumed_on_click: bool,
            consumed_on_outside: bool,
        }

        let mut fonts = Fonts::new();
        let font = fonts
            .register(Arc::from(TEST_FONT), 0)
            .expect("test font should register");

        let btn = [120.0, 100.0, 160.0, 44.0];
        let script = InputScript::new()
            // Tick 0: click inside the PLAY button
            .mouse_click(0, 200.0, 122.0, MouseButton::Left)
            // Tick 1: click outside the button in the game world
            .mouse_click(1, 20.0, 20.0, MouseButton::Left);

        let report = AppBuilder::new(WindowConfig {
            title: "OverlayButton".into(),
            width: 400,
            height: 300,
        })
        .presentation(PresentationConfig::default())
        .with_state(Game {
            fonts,
            font,
            play_clicks: 0,
            world_shots: 0,
            consumed_on_click: false,
            consumed_on_outside: true,
        })
        .run_headless(2, &script, |game, _dt, input, frame| {
            let mut ui = OverlayUi::with_fonts(frame, input, &mut game.fonts, game.font);
            let play = ui.button(btn, "PLAY", 20.0);
            if play.clicked {
                game.play_clicks += 1;
                game.consumed_on_click = ui.consumed_pointer();
            }
            if !ui.consumed_pointer() && input.is_mouse_button_pressed(MouseButton::Left) {
                game.world_shots += 1;
                game.consumed_on_outside = ui.consumed_pointer();
            }
        })
        .expect("headless run should succeed");

        assert_eq!(report.state.play_clicks, 1);
        assert!(report.state.consumed_on_click);
        assert_eq!(report.state.world_shots, 1);
        assert!(!report.state.consumed_on_outside);
    }

    #[cfg(feature = "builtin-font")]
    #[test]
    fn headless_capture_renders_modal_card_label_progress_bar_and_hovered_button() {
        use crate::{CaptureError, HeadlessRenderer};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let (fonts, font) = Fonts::with_builtin().expect("builtin font should load");
        struct ModalState {
            fonts: Fonts,
            font: FontHandle,
            hovered: bool,
        }

        // Hover directly over the centered button so it renders in hover state.
        let script = InputScript::new().cursor_move(0, 160.0, 165.0);
        let mut app = AppBuilder::new(WindowConfig {
            title: "OverlayModal".into(),
            width: 320,
            height: 240,
        })
        .presentation(PresentationConfig {
            background: Color::srgb_u8(10, 12, 20, 255),
            ..PresentationConfig::default()
        })
        .with_state(ModalState {
            fonts,
            font,
            hovered: false,
        })
        .build_headless(|state, _dt, input, frame| {
            let mut ui = OverlayUi::with_fonts(frame, input, &mut state.fonts, state.font);
            let theme = ui.theme();
            ui.scrim(theme.scrim);
            let card = ui.centered_rect(220.0, 160.0);
            ui.panel(card, theme.panel_bg, theme.panel_border, 2.0);
            ui.label(
                [card[0] + 12.0, card[1] + 14.0, card[2] - 24.0, 32.0],
                "PAUSED",
                22.0,
                Color::WHITE,
                HorizontalAlign::Center,
            );
            ui.progress_bar(
                [card[0] + 24.0, card[1] + 62.0, card[2] - 48.0, 18.0],
                0.75,
                Color::srgb_u8(40, 220, 120, 255),
                Color::srgb_u8(16, 20, 28, 255),
                Color::WHITE,
            );
            let btn = ui.button_styled(
                [card[0] + 40.0, card[1] + 102.0, card[2] - 80.0, 40.0],
                "RESUME",
                18.0,
                OverlayButtonStyle::accent(Color::srgb_u8(40, 140, 240, 255)),
            );
            state.hovered = btn.hovered;
        })
        .expect("headless app should build");

        app.step_with_script(1, &script);
        assert!(app.state().hovered);

        let captured = app
            .capture_frame(&mut renderer)
            .expect("single-shot capture should succeed");
        assert_eq!(captured.width, 320);
        assert_eq!(captured.height, 240);

        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * captured.width + x) * 4) as usize;
            [
                captured.rgba[i],
                captured.rgba[i + 1],
                captured.rgba[i + 2],
                captured.rgba[i + 3],
            ]
        };

        // Corner shows darkened background/scrim (distinct from card/bar/button).
        let corner = pixel(4, 4);
        // Progress bar filled left side (card = [50, 40, 220, 160], bar = [74, 102, 172, 18]).
        let bar_fill = pixel(100, 111);
        assert!(
            bar_fill[1] > 180 && bar_fill[1] > bar_fill[0] + 80,
            "expected bright green progress bar fill, got {bar_fill:?}"
        );
        // Hovered accent blue button interior (button = [90, 142, 140, 40]).
        let btn_px = pixel(96, 162);
        assert!(
            btn_px[2] > 180 && btn_px[2] > corner[2] + 100,
            "expected bright blue hovered button fill, got {btn_px:?} vs corner {corner:?}"
        );
        // Label region ("PAUSED" inside [62, 54, 196, 32]) contains bright white glyph pixels.
        let mut bright_label_pixels = 0usize;
        for y in 54..86 {
            for x in 62..258 {
                let px = pixel(x, y);
                if px[0] > 180 && px[1] > 180 && px[2] > 180 {
                    bright_label_pixels += 1;
                }
            }
        }
        assert!(
            bright_label_pixels > 40,
            "expected rendered glyph pixels for 'PAUSED' label, found {bright_label_pixels}"
        );
    }
}
