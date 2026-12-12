//! Release-native exercise of the engine's interaction and lifecycle APIs.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gamorama5000_engine::physics::{PhysicsWorld2d, runtime::FixedStepScheduler};
use gamorama5000_engine::presentation::DrawLayer2d;
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, LayoutError, TextStyle};
use gamorama5000_engine::viewport::LogicalPoint;
use gamorama5000_engine::{
    CaptureChange, Color, InputEvent, InputOrigin, InputState, Key, KeyTransition, MouseButton,
    PointerLocation, Transform2d, WheelDelta, WheelEvent, WheelPosition, WindowConfig,
    WindowControl, run_presented_interactive,
};

const SIZE: [f64; 2] = [1180., 700.];
const CANVAS_ORIGIN: [f64; 2] = [24., 131.];
const CANVAS_SIZE: [f64; 2] = [658., 345.];
fn background() -> Color {
    Color::rgba(0.044, 0.070, 0.094, 1.)
}
fn panel() -> Color {
    Color::rgba(0.078, 0.115, 0.15, 1.)
}
fn muted() -> Color {
    Color::rgba(0.67, 0.78, 0.85, 1.)
}
fn teal() -> Color {
    Color::rgba(0.34, 0.92, 0.76, 1.)
}
fn gold() -> Color {
    Color::rgba(1., 0.74, 0.38, 1.)
}

pub(crate) fn launch(mut config: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut trace = false;
    for arg in args {
        if arg == "--trace" {
            trace = true;
        } else {
            eprintln!("Use --native-input [--trace]");
            return ExitCode::FAILURE;
        }
    }
    config.title = "Gamorama5000 | Native input laboratory".into();
    config.width = 1180;
    config.height = 700;
    let mut lab = Lab::new(trace);
    let mut fonts = Fonts::new();
    let font = fonts
        .register(
            Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    let result = run_presented_interactive(
        config,
        Default::default(),
        |elapsed, input, frame, window| {
            let scale = frame.metrics().map_or(1., |m| {
                let [w, h] = m.logical_size();
                (w / SIZE[0]).min(h / SIZE[1])
            });
            lab.update(elapsed, input, window, scale);
            if frame.metrics().is_some() {
                let framebuffer = frame
                    .last_presented()
                    .map(|f| f.mapping.metrics().physical_size());
                lab.draw(
                    input,
                    frame.overlay(),
                    (&mut fonts, font),
                    scale,
                    framebuffer,
                );
            }
        },
    );
    if trace {
        println!("native-input,exit,ok={}", result.is_ok());
    }
    crate::exit_with(result)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Drag,
    Rectangle,
    Freehand,
    Name,
    Number,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Drag => "Object drag",
            Self::Rectangle => "Rectangle selection",
            Self::Freehand => "Freehand selection",
            Self::Name => "Unicode name",
            Self::Number => "Numerical property",
        }
    }

    fn text(self) -> bool {
        matches!(self, Self::Name | Self::Number)
    }
}

struct Gesture {
    start: [f64; 2],
    now: [f64; 2],
    object: Option<usize>,
    path: Vec<[f64; 2]>,
}

struct Lab {
    mode: Mode,
    objects: [[f64; 2]; 5],
    selected: [bool; 5],
    zoom: f64,
    view: [f64; 2],
    gesture: Option<Gesture>,
    name: String,
    number: String,
    composition: String,
    clipboard: String,
    recent: VecDeque<String>,
    lifecycle: String,
    wheel: String,
    horizontal: f64,
    vertical: f64,
    trace: bool,
    events: usize,
    repeats: usize,
    lost: usize,
    max_queue: usize,
    update_ns: u128,
    worst_update_interval: Duration,
    span: Duration,
    updates: u32,
    intervals_ns: Vec<u128>,
    last_update: Option<Instant>,
    scheduler: FixedStepScheduler,
    physics: PhysicsWorld2d,
}

impl Lab {
    fn new(trace: bool) -> Self {
        Self {
            mode: Mode::Drag,
            objects: [
                [114., 105.],
                [284., 90.],
                [450., 190.],
                [220., 242.],
                [526., 79.],
            ],
            selected: [false; 5],
            zoom: 1.,
            view: [0.; 2],
            gesture: None,
            name: String::new(),
            number: String::new(),
            composition: String::new(),
            clipboard: String::new(),
            recent: VecDeque::with_capacity(6),
            lifecycle: "Window open".into(),
            wheel: "Move the wheel over the canvas".into(),
            horizontal: 0.,
            vertical: 0.,
            trace,
            events: 0,
            repeats: 0,
            lost: 0,
            max_queue: 0,
            update_ns: 0,
            worst_update_interval: Duration::ZERO,
            span: Duration::ZERO,
            updates: 0,
            intervals_ns: Vec::with_capacity(90),
            last_update: None,
            scheduler: FixedStepScheduler::new(60, 4).unwrap(),
            physics: PhysicsWorld2d::new().unwrap(),
        }
    }

    fn transform(&self, screen: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| self.view[i] + (screen[i] - CANVAS_ORIGIN[i]) / self.zoom)
    }

    fn project(&self, world: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| CANVAS_ORIGIN[i] + (world[i] - self.view[i]) * self.zoom)
    }

    fn update(
        &mut self,
        elapsed: Duration,
        input: &InputState,
        control: &mut WindowControl<'_>,
        scale: f64,
    ) {
        let started = Instant::now();
        let interval = self
            .last_update
            .replace(started)
            .map_or(elapsed, |last| started - last);
        let ui = |p: PointerLocation| p.logical.0.map(|v| v / scale);
        for event in input.events() {
            match event {
                InputEvent::Key {
                    key, transition, ..
                } => {
                    self.repeats += usize::from(*transition == KeyTransition::Repeated);
                    self.key(*key, *transition, control, scale);
                }
                InputEvent::TextCommitted(text) => self.append_text(text),
                InputEvent::TextComposition { text, .. } => self.composition.clone_from(text),
                InputEvent::Wheel(wheel) => self.scroll(*wheel, scale),
                InputEvent::Button {
                    button: MouseButton::Left,
                    pressed,
                    position,
                    origin,
                    ..
                } => {
                    if *origin != InputOrigin::Native {
                        self.gesture = None;
                    } else if *pressed {
                        if let Some(screen) = position.map(ui).filter(|p| inside(*p)) {
                            self.start_gesture(screen);
                        }
                    } else if self.gesture.is_some() {
                        if let Some(point) = position.map(ui) {
                            self.move_gesture(point);
                        }
                        self.end_gesture();
                    }
                }
                InputEvent::PointerMoved(p) if self.gesture.is_some() => self.move_gesture(ui(*p)),
                InputEvent::FocusChanged(false) => {
                    self.gesture = None;
                    self.composition.clear();
                }
                InputEvent::CaptureChanged(CaptureChange::Lost) => self.gesture = None,
                InputEvent::CloseRequested(request)
                    if control
                        .close_request()
                        .is_some_and(|active| active.id == request.id) =>
                {
                    self.lifecycle = format!(
                        "Close #{} · {} attempt(s) · deferred",
                        request.id, request.attempts
                    );
                    control.defer_close();
                }
                _ => {}
            }
            if self.trace {
                println!("native-input,event,{event:?}");
            }
            if !matches!(event, InputEvent::PointerMoved(_)) {
                if self.recent.len() == 6 {
                    self.recent.pop_front();
                }
                self.recent.push_back(short_event(event));
            }
        }
        if self.gesture.is_some() && !input.is_mouse_button_down(MouseButton::Left) {
            self.end_gesture();
        }
        let diagnostics = input.diagnostics();
        if diagnostics.malformed_utf16_units != 0 {
            self.log(&format!(
                "utf16,malformed={}",
                diagnostics.malformed_utf16_units
            ));
        }
        self.events += input.events().len();
        self.lost += diagnostics.dropped_events;
        self.max_queue = self.max_queue.max(diagnostics.high_water);
        let manual = self.scheduler.is_paused() && input.is_key_pressed(Key::F12);
        let (_, failure) = self
            .scheduler
            .execute(elapsed, manual, || self.physics.step().map(|_| ()))
            .unwrap();
        if let Some(error) = failure {
            self.lifecycle = error.to_string();
        }
        self.update_ns += started.elapsed().as_nanos();
        self.worst_update_interval = self.worst_update_interval.max(interval);
        self.intervals_ns.push(interval.as_nanos());
        self.span += interval;
        self.updates += 1;
        if self.span >= Duration::from_secs(1) {
            if self.trace {
                self.intervals_ns.sort_unstable();
                let p95 = self.intervals_ns[(self.intervals_ns.len() * 95).div_ceil(100) - 1];
                println!(
                    "native-input,window,updates={},events={},dropped={},high={},capacity={},mean_update_ns={},max_update_interval_ns={},p95_update_interval_ns={},physics={},paused={},focused={},captured={}",
                    self.updates,
                    self.events,
                    self.lost,
                    self.max_queue,
                    diagnostics.reserved_events,
                    self.update_ns / u128::from(self.updates),
                    self.worst_update_interval.as_nanos(),
                    p95,
                    self.physics.completed_ticks(),
                    self.scheduler.is_paused(),
                    input.is_focused(),
                    input.has_pointer_capture()
                );
            }
            self.span = Duration::ZERO;
            self.events = 0;
            self.lost = 0;
            self.max_queue = 0;
            self.update_ns = 0;
            self.updates = 0;
            self.worst_update_interval = Duration::ZERO;
            self.intervals_ns.clear();
        }
    }

    fn key(
        &mut self,
        key: Key,
        transition: KeyTransition,
        control: &mut WindowControl<'_>,
        scale: f64,
    ) {
        if transition != KeyTransition::Released && key == Key::Backspace && self.mode.text() {
            if self.mode == Mode::Name {
                self.name.pop();
            } else {
                self.number.pop();
            }
        }
        if transition != KeyTransition::Pressed {
            return;
        }
        let select = match key {
            Key::F2 => Some(Mode::Drag),
            Key::F3 => Some(Mode::Rectangle),
            Key::F4 => Some(Mode::Freehand),
            Key::F5 => Some(Mode::Name),
            Key::F6 => Some(Mode::Number),
            _ => None,
        };
        if let Some(mode) = select {
            self.mode = mode;
            self.gesture = None;
            control.set_text_input_enabled(mode.text());
            if mode.text() {
                control.set_ime_cursor_area(
                    LogicalPoint([44. * scale, 538. * scale]),
                    [560. * scale, 30. * scale],
                );
            }
            self.log(&format!("mode,{mode}", mode = mode.label()));
        }
        match key {
            Key::F1 => self.scheduler.set_paused(!self.scheduler.is_paused()),
            Key::F7 if self.mode.text() => {
                let value = if self.mode == Mode::Name {
                    &self.name
                } else {
                    &self.number
                };
                self.clipboard = match control.write_clipboard_text(value) {
                    Ok(()) => format!("Copied {} characters", value.chars().count()),
                    Err(error) => error.to_string(),
                };
                self.log("clipboard,copy requested");
            }
            Key::F8 if self.mode.text() => {
                self.clipboard = match control.read_clipboard_text() {
                    Ok(Some(text)) => {
                        self.append_text(&text);
                        format!("Pasted {} characters", text.chars().count())
                    }
                    Ok(None) => "Clipboard is empty".into(),
                    Err(error) => error.to_string(),
                };
                self.log("clipboard,paste requested");
            }
            Key::F9 if control.close_request().is_some() => {
                self.lifecycle = "Close accepted".into();
                self.log("close,accept");
                control.request_exit();
            }
            Key::F10 if control.close_request().is_some() => {
                self.lifecycle = "Close cancelled".into();
                self.log("close,cancel");
                control.cancel_close();
            }
            Key::F11 if control.close_request().is_some() => {
                control.defer_close();
                self.log("close,defer");
            }
            Key::Escape if self.gesture.is_some() => {
                self.gesture = None;
                control.cancel_pointer_drag();
                self.log("drag,cancel");
            }
            _ => {}
        }
    }

    fn log(&self, message: &str) {
        if self.trace {
            println!("native-input,{message}");
        }
    }

    fn append_text(&mut self, text: &str) {
        match self.mode {
            Mode::Name => self.name.extend(
                text.chars()
                    .take(64_usize.saturating_sub(self.name.chars().count())),
            ),
            Mode::Number => {
                for c in text.chars() {
                    if self.number.len() < 22
                        && (c.is_ascii_digit() || matches!(c, '-' | '.' | ','))
                    {
                        self.number.push(c);
                    }
                }
            }
            _ => {}
        }
    }

    fn scroll(&mut self, event: WheelEvent, scale: f64) {
        let (delta, factor, units) = match event.delta {
            WheelDelta::Lines(delta) => (delta, 0.13, "lines"),
            WheelDelta::Pixels(delta) => (delta, 0.006, "pixels"),
        };
        self.horizontal += delta[0];
        self.vertical += delta[1];
        self.wheel = format!("{:+.3}, {:+.3} {units}", delta[0], delta[1]);
        let Some(pos) = event.position else {
            return;
        };
        let (WheelPosition::AtMessage(p) | WheelPosition::LastMotion(p)) = pos else {
            return;
        };
        let screen = p.logical.0.map(|v| v / scale);
        if inside(screen) {
            let world = self.transform(screen);
            self.zoom = (self.zoom * (delta[1] * factor).exp()).clamp(0.35, 5.);
            self.view =
                std::array::from_fn(|i| world[i] - (screen[i] - CANVAS_ORIGIN[i]) / self.zoom);
            let after = self.transform(screen);
            self.log(&format!(
                "zoom,scale={:.4},anchor_error={:.9}",
                self.zoom,
                (world[0] - after[0]).hypot(world[1] - after[1])
            ));
        }
    }

    fn start_gesture(&mut self, point: [f64; 2]) {
        if self.mode.text() {
            return;
        }
        let world = self.transform(point);
        let object = (self.mode == Mode::Drag)
            .then(|| {
                self.objects
                    .iter()
                    .position(|&obj| (obj[0] - world[0]).hypot(obj[1] - world[1]) < 24. / self.zoom)
            })
            .flatten();
        self.gesture = Some(Gesture {
            start: world,
            now: world,
            object,
            path: vec![world],
        });
        self.log("drag,start");
    }

    fn move_gesture(&mut self, point: [f64; 2]) {
        let world = self.transform(point);
        let Some(gesture) = &mut self.gesture else {
            return;
        };
        if let Some(i) = gesture.object {
            for n in 0..2 {
                self.objects[i][n] += world[n] - gesture.now[n];
            }
        } else if self.mode == Mode::Freehand && gesture.path.len() < 256 {
            gesture.path.push(world);
        }
        gesture.now = world;
        if !inside(point) {
            self.log("drag,outside");
        }
    }

    fn end_gesture(&mut self) {
        if let Some(gesture) = self.gesture.take() {
            for (i, p) in self.objects.iter().enumerate() {
                self.selected[i] = match self.mode {
                    Mode::Drag => gesture.object == Some(i),
                    Mode::Rectangle => (0..2).all(|j| {
                        (gesture.start[j].min(gesture.now[j])
                            ..=gesture.start[j].max(gesture.now[j]))
                            .contains(&p[j])
                    }),
                    Mode::Freehand => polygon_contains(&gesture.path, *p),
                    _ => false,
                };
            }
            self.log(&format!(
                "drag,end,selected={}",
                self.selected.iter().filter(|p| **p).count()
            ));
        }
    }

    fn draw(
        &self,
        input: &InputState,
        mut d: DrawLayer2d<'_>,
        (fonts, font): (&mut Fonts, FontHandle),
        scale: f64,
        framebuffer: Option<[u32; 2]>,
    ) {
        d.set_transform(Transform2d::new([0.; 2], 0., scale).unwrap());
        d.fill_rectangle(0., 0., SIZE[0] as f32, SIZE[1] as f32, background());
        d.fill_rectangle(24., 106., 658., 370., panel());
        d.fill_rectangle(24., 489., 658., 152., panel());
        d.fill_rectangle(700., 106., 456., 535., panel());
        for j in 0..12 {
            let off = (j as f64 * 56. - self.view[0].rem_euclid(56.)) as f32;
            if off >= 0. {
                d.draw_line(
                    [24. + off, 131.],
                    [24. + off, 476.],
                    0.7,
                    Color::rgba(0.13, 0.19, 0.23, 1.),
                );
            }
        }
        for j in 0..7 {
            let off = (j as f64 * 56. - self.view[1].rem_euclid(56.)) as f32;
            if (0. ..345.).contains(&off) {
                d.draw_line(
                    [24., 131. + off],
                    [682., 131. + off],
                    0.7,
                    Color::rgba(0.13, 0.19, 0.23, 1.),
                );
            }
        }
        for (i, obj) in self.objects.iter().enumerate() {
            let at = self.project(*obj);
            if inside(at) {
                d.fill_circle(
                    at[0] as f32,
                    at[1] as f32,
                    16.,
                    if self.selected[i] { gold() } else { teal() },
                );
            }
        }
        if let Some(gesture) = &self.gesture {
            let clip = |world| {
                let xy = self.project(world);
                std::array::from_fn(|i| {
                    xy[i].clamp(CANVAS_ORIGIN[i], CANVAS_ORIGIN[i] + CANVAS_SIZE[i]) as f32
                })
            };
            let [x, y] = clip(gesture.start);
            let [u, v] = clip(gesture.now);
            if self.mode == Mode::Rectangle {
                d.stroke_rectangle(
                    x.min(u),
                    y.min(v),
                    (x - u).abs(),
                    (y - v).abs(),
                    1.5,
                    gold(),
                );
            } else if self.mode == Mode::Freehand {
                for edge in gesture.path.windows(2) {
                    d.draw_line(clip(edge[0]), clip(edge[1]), 1.5, gold());
                }
            }
        }

        let mut text = |at, size, color, label: &str| {
            let style = TextStyle {
                size,
                line_align: HorizontalAlign::Start,
            };
            let mut display = std::borrow::Cow::Borrowed(label);
            loop {
                match fonts.layout(font, &display, style) {
                    Ok(layout) => {
                        let _ = d.draw_layout(&layout, at, color);
                        break;
                    }
                    Err(LayoutError::UnsupportedCharacter { byte, character })
                        if character != '?' =>
                    {
                        // Preserve the original text and its code points. Substitute only in the display.
                        display
                            .to_mut()
                            .replace_range(byte..byte + character.len_utf8(), "?");
                    }
                    Err(_) => break,
                }
            }
        };
        text([24., 16.], 31., Color::WHITE, "Native input laboratory");
        text(
            [24., 62.],
            16.,
            muted(),
            "F2 Drag  ·  F3 Rectangle  ·  F4 Freehand  ·  F5 Name  ·  F6 Number",
        );
        text(
            [42., 110.],
            15.,
            teal(),
            &format!(
                "{}   /   Zoom {:.2}x   /   Selection {}",
                self.mode.label(),
                self.zoom,
                self.selected.iter().filter(|p| **p).count()
            ),
        );
        text([42., 501.], 17., Color::WHITE, "Text entry");
        text([237., 503.], 14., muted(), "F7 Copy   F8 Paste");
        text(
            [382., 503.],
            14.,
            muted(),
            &self.clipboard.chars().take(38).collect::<String>(),
        );
        text(
            [42., 530.],
            15.,
            if self.mode == Mode::Name {
                teal()
            } else {
                muted()
            },
            &format!("Name  {}", self.name),
        );
        let number = self
            .number
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .map_or_else(|| "—".into(), |n| format!("{n:.3}"));
        text(
            [42., 555.],
            15.,
            if self.mode == Mode::Number {
                teal()
            } else {
                muted()
            },
            &format!("Number  {}   =  {number}", self.number),
        );
        let codes = self
            .name
            .chars()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|c| format!("U+{:04X}", c as u32))
            .collect::<Vec<_>>()
            .join(" ");
        text([42., 580.], 14., muted(), &format!("Code points  {codes}"));
        text(
            [42., 606.],
            14.,
            muted(),
            &format!(
                "Preedit  {}",
                self.composition.chars().take(48).collect::<String>()
            ),
        );
        let modifiers = input.modifiers();
        let mut keys: Vec<_> = input.held_keys().collect();
        keys.sort_unstable();
        let mut buttons: Vec<_> = input.held_mouse_buttons().collect();
        buttons.sort_unstable();
        text([720., 120.], 17., Color::WHITE, "Keyboard & pointer");
        text(
            [720., 149.],
            14.,
            muted(),
            &format!(
                "Held {keys:?}  ·  Shift={} Ctrl={} Alt={} Super={}",
                modifiers.shift, modifiers.control, modifiers.alt, modifiers.super_key
            ),
        );
        let point = input.pointer().map_or_else(
            || "—".into(),
            |p| {
                format!(
                    "{:.1}, {:.1} logical{}",
                    p.logical.0[0],
                    p.logical.0[1],
                    if p.in_client { "" } else { " outside" }
                )
            },
        );
        text(
            [720., 175.],
            14.,
            muted(),
            &format!(
                "{point}   /   {buttons:?}   /   Capture {}",
                input.has_pointer_capture()
            ),
        );
        text(
            [720., 200.],
            14.,
            muted(),
            &format!(
                "Wheel {}   /   Total {:.2}, {:.2}",
                self.wheel, self.horizontal, self.vertical
            ),
        );
        text([720., 239.], 17., Color::WHITE, "Window & lifecycle");
        if let Some(w) = input.window_state() {
            text(
                [720., 268.],
                14.,
                muted(),
                &format!(
                    "Client {:?}  ·  DPI {:.2}x  ·  Focus {}",
                    w.physical_size, w.scale_factor, w.focused
                ),
            );
            text(
                [720., 293.],
                14.,
                muted(),
                &format!(
                    "Frame {}  ·  Minimized {}  ·  Maximized {}",
                    framebuffer
                        .map_or_else(|| "—".into(), |[width, height]| format!("{width}x{height}")),
                    w.minimized.map_or("unknown", yes_no),
                    yes_no(w.maximized)
                ),
            );
        }
        text([720., 318.], 15., teal(), &self.lifecycle);
        text(
            [720., 343.],
            14.,
            muted(),
            "F9 Accept   F10 Cancel   F11 Defer",
        );
        text([720., 380.], 17., Color::WHITE, "Ordered events");
        text(
            [720., 409.],
            14.,
            muted(),
            &format!(
                "{} retained   /   {} dropped   /   {} coalesced",
                input.events().len(),
                input.diagnostics().dropped_events,
                input.diagnostics().coalesced_moves
            ),
        );
        for (i, line) in self.recent.iter().rev().enumerate() {
            let visible: String = line.chars().take(56).collect();
            text([720., 437. + i as f32 * 28.], 14., muted(), &visible);
        }
        text(
            [24., 658.],
            14.,
            muted(),
            &format!(
                "F1 Pause   F12 Step   Esc Cancel drag     /     Physics tick {}   ·   {}",
                self.physics.completed_ticks(),
                if self.scheduler.is_paused() {
                    "Paused"
                } else {
                    "Running"
                }
            ),
        );
    }
}

fn inside(p: [f64; 2]) -> bool {
    (0..2).all(|i| (CANVAS_ORIGIN[i]..CANVAS_ORIGIN[i] + CANVAS_SIZE[i]).contains(&p[i]))
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn polygon_contains(polygon: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    let mut hit = false;
    for (&a, &b) in polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .take(polygon.len())
    {
        if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            hit = !hit;
        }
    }
    hit
}

fn short_event(event: &InputEvent) -> String {
    match event {
        InputEvent::Key {
            key, transition, ..
        } => format!("{key:?} {transition:?}"),
        InputEvent::Button {
            button,
            pressed,
            origin,
            ..
        } => format!(
            "{button:?} {} ({origin:?})",
            if *pressed { "pressed" } else { "released" }
        ),
        InputEvent::Wheel(wheel) => format!("Wheel {:?}", wheel.delta),
        InputEvent::Window { change, .. } => format!("Window {change:?}"),
        _ => format!("{event:?}"),
    }
}
