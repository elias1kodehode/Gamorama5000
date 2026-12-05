use std::{ffi::OsStr, sync::Arc, time::Duration};

use gamorama5000_engine::presentation::{
    CompositePlacement, CompositeSampling, FixedWorldTarget, PresentationConfig, PresentationFrame,
    WorldRenderMode, WorldRenderReport,
};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextLayout, TextStyle};
use gamorama5000_engine::ui::{
    ButtonAppearance, ButtonId, ButtonStyle, PanelStyle, UiPainter, UiRect, UiScale, UiState,
};
use gamorama5000_engine::viewport::{Pick2d, Visibility2d};
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, MouseButton, TextureError, TextureFilter,
    TextureHandle, TextureRegistry, WindowConfig, run_presented_with_textures,
};

#[cfg(feature = "profiling")]
mod measure;

const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};
const MENU: ButtonId = ButtonId(1);
const START: [f64; 2] = [400.0, 300.0];

fn bar() -> Color {
    Color::rgba(0.015, 0.024, 0.042, 1.0)
}
fn arena() -> Color {
    Color::rgba(0.035, 0.065, 0.11, 1.0)
}
fn blue() -> Color {
    Color::rgba(0.12, 0.44, 0.88, 1.0)
}
fn gold() -> Color {
    Color::rgba(1.0, 0.68, 0.12, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mode {
    size: Option<[u32; 2]>,
    sampling: CompositeSampling,
    placement: CompositePlacement,
}

impl Mode {
    #[cfg(feature = "profiling")]
    const fn fixed(size: [u32; 2], sampling: CompositeSampling) -> Self {
        Self {
            size: Some(size),
            sampling,
            placement: CompositePlacement::ContinuousFit,
        }
    }
    const DIRECT: Self = Self {
        size: None,
        sampling: CompositeSampling::Nearest,
        placement: CompositePlacement::ContinuousFit,
    };
    fn selection(self) -> WorldRenderMode {
        self.size.map_or(WorldRenderMode::Direct, |size| {
            WorldRenderMode::Fixed(
                FixedWorldTarget::new(size, self.sampling, self.placement, arena()).unwrap(),
            )
        })
    }
    fn caption(self) -> String {
        self.size.map_or_else(
            || "Direct world".to_owned(),
            |[w, h]| format!("{w} x {h}   {:?}   {:?}", self.sampling, self.placement),
        )
    }
}

fn checker(registry: &mut TextureRegistry<'_>) -> Result<TextureHandle, TextureError> {
    registry.create_rgba8(
        [2, 2],
        &[
            25, 90, 210, 255, 232, 165, 48, 255, 232, 165, 48, 255, 25, 90, 210, 255,
        ],
        TextureFilter::Nearest,
    )
}

fn label(fonts: &mut Fonts, face: FontHandle, text: &str, size: f32) -> TextLayout {
    fonts
        .layout(
            face,
            text,
            TextStyle {
                size,
                line_align: HorizontalAlign::Start,
            },
        )
        .expect("fixture layout")
}

struct Demo {
    fonts: Fonts,
    face: FontHandle,
    world: TextLayout,
    title: TextLayout,
    guidance: TextLayout,
    status: TextLayout,
    open: TextLayout,
    close: TextLayout,
    modal: TextLayout,
    ui: UiState,
    menu: bool,
    mode: Mode,
    center: [f64; 2],
    angle: f64,
    zoom: f64,
    incompatible: bool,
    validation: bool,
    status_key: Option<(Mode, u64)>,
    marker: Option<[f64; 2]>,
    world_clicks: u32,
    last_report: Option<WorldRenderReport>,
    last_camera: Option<Camera2d>,
    last_metrics: Option<gamorama5000_engine::viewport::WindowMetrics>,
}

impl Demo {
    fn new(validation: bool) -> Self {
        let mut fonts = Fonts::new();
        let face = fonts
            .register(
                Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .unwrap();
        let mut make = |s, size| label(&mut fonts, face, s, size);
        Self {
            world: make("World grid · rasterized with the arena", 22.0),
            title: make("Native HUD", 25.0),
            guidance: make(
                "1 Direct   2 Full   3 Half   4 Small   N / L filter   I Integer",
                15.0,
            ),
            status: make("Direct world", 16.0),
            open: make("Menu", 16.0),
            close: make("Close", 16.0),
            modal: make("World clicks paused", 22.0),
            fonts,
            face,
            ui: UiState::default(),
            menu: false,
            mode: Mode::DIRECT,
            center: START,
            angle: 0.0,
            zoom: 1.0,
            incompatible: false,
            validation,
            status_key: None,
            marker: None,
            world_clicks: 0,
            last_report: None,
            last_camera: None,
            last_metrics: None,
        }
    }

    fn controls(&mut self, delta: Duration, input: &InputState) {
        for (key, size) in [
            (Key::Digit1, None),
            (Key::Digit2, Some([800, 600])),
            (Key::Digit3, Some([400, 300])),
            (Key::Digit4, Some([200, 150])),
        ] {
            if input.is_key_pressed(key) {
                self.mode.size = size;
                self.incompatible = false;
            }
        }
        if input.is_key_pressed(Key::N) {
            self.mode.sampling = CompositeSampling::Nearest;
            self.mode.placement = CompositePlacement::ContinuousFit;
        }
        if input.is_key_pressed(Key::L) {
            self.mode.sampling = CompositeSampling::Linear;
            self.mode.placement = CompositePlacement::ContinuousFit;
        }
        if input.is_key_pressed(Key::I) {
            self.mode.sampling = CompositeSampling::Nearest;
            self.mode.placement = CompositePlacement::IntegerFit;
        }
        if input.is_key_pressed(Key::V) {
            self.incompatible = !self.incompatible;
        }
        if input.is_key_pressed(Key::R) {
            (self.center, self.angle, self.zoom) = (START, 0.0, 1.0);
        }
        if self.validation && input.is_key_pressed(Key::C) {
            (self.center, self.angle, self.zoom) = ([455.0, 260.0], 0.3, 1.25);
        }
        if self.menu {
            return;
        }
        let axis = |positive, negative| {
            f64::from(input.is_key_down(positive)) - f64::from(input.is_key_down(negative))
        };
        let dt = delta.as_secs_f64();
        self.center[0] += 200.0 * dt * axis(Key::ArrowRight, Key::ArrowLeft);
        self.center[1] += 200.0 * dt * axis(Key::ArrowDown, Key::ArrowUp);
        self.angle += dt * axis(Key::E, Key::Q);
        self.zoom = (self.zoom * (dt * axis(Key::X, Key::Z)).exp()).clamp(0.25, 4.0);
    }

    fn camera(&self) -> Camera2d {
        Camera2d::new(self.center, self.angle, self.zoom).unwrap()
    }

    fn update(
        &mut self,
        texture: TextureHandle,
        delta: Duration,
        input: &InputState,
        frame: &mut PresentationFrame,
    ) {
        self.trace(frame);
        self.controls(delta, input);
        let camera = self.camera();
        frame.set_view(FIT, camera);
        frame
            .set_world_rendering(self.mode.selection())
            .expect("demo modes have a 4:3 target");
        if self.incompatible {
            frame.set_view(Visibility2d::FixedHeight { height: 600.0 }, camera);
        }

        let allocations = frame
            .world_render_report()
            .map_or(0, |r| r.attachments().allocations);
        if self.status_key != Some((self.mode, allocations)) {
            self.status_key = Some((self.mode, allocations));
            self.status = label(
                &mut self.fonts,
                self.face,
                &format!(
                    "{}  |  Targets allocated {allocations}",
                    self.mode.caption()
                ),
                16.0,
            );
        }

        let Some(window) = frame.metrics().and_then(UiRect::window) else {
            return;
        };
        let button = UiScale::ONE
            .place(
                window,
                [88.0, 34.0],
                [-14.0, 14.0],
                HorizontalAlign::End,
                gamorama5000_engine::text::VerticalAlign::Top,
            )
            .unwrap();
        let mut registration = self.ui.begin(u64::from(self.menu), self.menu);
        registration.button(MENU, button, true).unwrap();
        let routed = registration.resolve(frame, input);
        let response = routed.button(MENU).unwrap();
        for (i, event) in frame.pointer_button_events().iter().enumerate() {
            if self.validation {
                println!(
                    "route,{},{},{}",
                    self.menu,
                    event.pressed,
                    routed.world_available(i)
                );
            }
            if event.button == MouseButton::Left && event.pressed && routed.world_available(i) {
                match event.pick() {
                    Pick2d::Inside { world } => {
                        self.marker = Some(world);
                        self.world_clicks += 1;
                        if self.validation {
                            println!("pick,world,{},{},{}", self.world_clicks, world[0], world[1]);
                        }
                    }
                    pick if self.validation => println!("pick,{pick:?},{}", self.world_clicks),
                    _ => {}
                }
            }
        }

        self.draw_world(frame, texture, 0);
        self.draw_hud(frame, true);
        let mut painter = UiPainter::new(frame.overlay(), UiScale::ONE);
        if self.menu {
            painter
                .panel(
                    window,
                    PanelStyle {
                        background: Color::rgba(0.01, 0.02, 0.035, 0.65),
                        border: None,
                    },
                )
                .unwrap();
            let [_, _, w, h] = window.bounds();
            let rect = UiRect::new([w * 0.5 - 150.0, h * 0.5 - 42.0, 300.0, 84.0]).unwrap();
            painter
                .panel(
                    rect,
                    PanelStyle {
                        background: arena(),
                        border: Some((2.0, blue())),
                    },
                )
                .unwrap();
            painter
                .label_in(
                    &self.modal,
                    rect,
                    HorizontalAlign::Center,
                    gamorama5000_engine::text::VerticalAlign::Middle,
                    Color::WHITE,
                )
                .unwrap();
        }
        let appearance = |background, border| ButtonAppearance {
            panel: PanelStyle {
                background,
                border: Some((2.0, border)),
            },
            tint: Color::WHITE,
        };
        painter
            .button(
                response,
                if self.menu { &self.close } else { &self.open },
                ButtonStyle {
                    normal: appearance(arena(), blue()),
                    hovered: appearance(blue(), Color::WHITE),
                    pressed: appearance(arena(), gold()),
                    disabled: appearance(bar(), blue()),
                    padding: 4.0,
                },
            )
            .unwrap();
        if response.activations > 0 {
            self.menu = !self.menu;
            if self.validation {
                println!("menu,{},{}", self.menu, self.world_clicks);
            }
        }
    }

    fn trace(&mut self, frame: &PresentationFrame) {
        if !self.validation {
            return;
        }
        let Some(report) = frame.world_render_report() else {
            return;
        };
        let camera = frame.last_presented().map(|p| p.mapping.camera());
        let metrics = frame.metrics();
        let changed = self.last_report.is_none_or(|old| {
            old.mode() != report.mode()
                || old.outcome() != report.outcome()
                || old.displayed_destination() != report.displayed_destination()
                || old.attachments().allocations != report.attachments().allocations
                || old.attachments().retirement_completions
                    != report.attachments().retirement_completions
        }) || camera != self.last_camera
            || metrics != self.last_metrics;
        if changed {
            let (dims, sampler, placement) = match report.mode() {
                WorldRenderMode::Direct => (
                    [0, 0],
                    CompositeSampling::Nearest,
                    CompositePlacement::ContinuousFit,
                ),
                WorldRenderMode::Fixed(target) => {
                    (target.size(), target.sampling(), target.placement())
                }
            };
            let rect = |content: Option<gamorama5000_engine::viewport::ContentRect>| {
                content.map(|r| [r.min().0[0], r.min().0[1], r.size()[0], r.size()[1]])
            };
            let stats = report.attachments();
            let id = frame.last_presented().map_or(0, |p| p.identity.frame_id.0);
            println!(
                "view|{:?}|{dims:?}|{sampler:?}|{placement:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{id}|{}|{}|{}|{}|{}|{}|{}|{}",
                report.outcome(),
                metrics.map(|m| m.physical_size()),
                metrics.map(|m| m.logical_size()),
                metrics.map(|m| m.scale_factor()),
                rect(report.requested_destination()),
                rect(report.displayed_destination()),
                stats.allocations,
                stats.active_bytes,
                stats.retired_bytes,
                stats.peak_reserved_bytes,
                stats.retirements,
                stats.retirement_completions,
                stats.retired_last_use,
                stats.completed_last_use
            );
            println!("camera,{camera:?}");
        }
        self.last_report = Some(report);
        self.last_camera = camera;
        self.last_metrics = metrics;
    }

    fn draw_world(&self, frame: &mut PresentationFrame, texture: TextureHandle, extra: u32) {
        let mut world = frame.world();
        world.fill_rectangle(0.0, 0.0, 800.0, 600.0, arena());
        world.stroke_rectangle(2.0, 2.0, 796.0, 596.0, 2.0, blue());
        for x in (300..800).step_by(24) {
            world.fill_rectangle(
                x as f32,
                76.0,
                1.0,
                510.0,
                Color::rgba(0.07, 0.15, 0.25, 1.0),
            );
        }
        for y in (190..600).step_by(24) {
            world.fill_rectangle(
                16.0,
                y as f32,
                768.0,
                1.0,
                Color::rgba(0.07, 0.15, 0.25, 1.0),
            );
        }
        // Aligned four-world-unit calibration tile. At 400x300 this
        // occupies two by two internal texels.
        world.draw_sprite(texture, [80.0, 80.0, 4.0, 4.0], Color::WHITE);
        world.draw_sprite(texture, [50.0, 105.0, 96.0, 72.0], Color::WHITE);
        world.fill_rectangle(160.0, 72.0, 114.0, 96.0, Color::rgba(0.03, 0.21, 0.61, 1.0));
        world.fill_rectangle(180.0, 94.0, 74.0, 62.0, Color::rgba(0.97, 0.54, 0.08, 0.5));
        world.fill_circle(490.0, 333.0, 65.0, blue());
        world.fill_triangle(
            [540.0, 276.0],
            [615.0, 383.0],
            [500.0, 402.0],
            Color::rgba(1.0, 0.68, 0.12, 0.60),
        );
        for i in 0..(18 + extra) {
            let x = 180.0 + ((i * 37) % 580) as f32;
            let y = 414.0 + ((i * 11) % 142) as f32;
            world.draw_sprite(texture, [x, y, 16.0, 12.0], Color::WHITE);
        }
        world
            .draw_layout(&self.world, [55.0, 242.0], Color::WHITE)
            .unwrap();
        if let Some([x, y]) = self.marker {
            world.stroke_circle(x as f32, y as f32, 12.0, 2.0, gold());
        }
    }

    fn draw_hud(&self, frame: &mut PresentationFrame, status: bool) {
        let mut overlay = frame.overlay();
        overlay.fill_rectangle(12.0, 12.0, 520.0, 56.0, bar());
        overlay.fill_rectangle(12.0, 12.0, 3.0, 56.0, gold());
        overlay
            .draw_layout(&self.title, [22.0, 13.0], Color::WHITE)
            .unwrap();
        overlay
            .draw_layout(&self.guidance, [22.0, 44.0], Color::WHITE)
            .unwrap();
        if status {
            overlay.fill_rectangle(12.0, 550.0, 510.0, 28.0, bar());
            overlay
                .draw_layout(&self.status, [22.0, 551.0], gold())
                .unwrap();
        }
    }
}

pub(crate) fn run(
    mut config: WindowConfig,
    option: Option<&OsStr>,
) -> Result<(), ApplicationError> {
    config.title = "Gamorama5000 Offscreen Demo".into();
    config.width = 1000;
    config.height = 600;
    let settings = PresentationConfig {
        visibility: FIT,
        camera: Camera2d::new(START, 0.0, 1.0).unwrap(),
        background: bar(),
    };
    match option.and_then(OsStr::to_str) {
        #[cfg(feature = "profiling")]
        Some("--measure") => return measure::run(config, settings),
        None if option.is_none() => {}
        Some("--validate") => {}
        _ => {
            return Err(ApplicationError::EventLoopRun(
                "Use --offscreen-demo [--validate | --measure (profiling)]".into(),
            ));
        }
    }
    println!(
        "1 direct, 2 full, 3 half, 4 small, N nearest, L linear, I integer fit. Arrows pan, Q/E rotate, Z/X zoom, R reset. V toggles incompatible visibility for recovery testing."
    );
    let mut demo = Demo::new(option.is_some());
    run_presented_with_textures(
        config,
        settings,
        checker,
        move |texture, delta, input, frame| {
            demo.update(*texture, delta, input, frame);
        },
    )
}
