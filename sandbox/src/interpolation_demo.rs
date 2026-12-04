use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{error::Error, fmt};

use gamorama5000_engine::ecs::Entity;
use gamorama5000_engine::physics::runtime::{
    PhysicsRuntime2d, PoseSampling2d, PresentationScale2d, RuntimeError, TickFailure,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, Pose2d, Shape2d,
    StepConfig2d, Velocity2d,
};
use gamorama5000_engine::presentation::{
    CompositePlacement, CompositeSampling, FixedWorldTarget, PresentationConfig,
    PresentationDraw2d, PresentationFrame, WorldRenderMode,
};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextLayout, TextStyle};
use gamorama5000_engine::ui::{
    ButtonAppearance, ButtonId, ButtonResponse, ButtonStyle, PanelStyle, UiPainter, UiRect,
    UiScale, UiState,
};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, DrawObservation, InputState, Key, RedrawRate, Transform2d,
    WindowConfig, run_presented_with_redraw,
};

mod scene;
#[cfg(feature = "profiling")]
mod validation;
use scene::{Scene, SceneConfig};
#[cfg(test)]
mod tests;
const REQUEST_CEILING: u16 = 240;
const UNITS: f64 = 40.0;
const START: [f64; 2] = [2.0, -5.5];
const PROBE_SPEED: f64 = 6.0;
const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};
const MODE_BUTTON: ButtonId = ButtonId(1);
const TEXT: TextStyle = TextStyle {
    size: 15.0,
    line_align: HorizontalAlign::Start,
};

fn blue() -> Color {
    Color::rgba(0.15, 0.55, 1.0, 1.0)
}
fn gold() -> Color {
    Color::rgba(1.0, 0.63, 0.10, 1.0)
}
fn dark() -> Color {
    Color::rgba(0.025, 0.045, 0.075, 1.0)
}
fn grid() -> Color {
    Color::rgba(0.09, 0.15, 0.22, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Raster {
    Direct,
    Fixed,
    Strict,
}

impl Raster {
    fn world_mode(self) -> WorldRenderMode {
        let (size, placement) = match self {
            Self::Direct => return WorldRenderMode::Direct,
            Self::Fixed => ([400, 300], CompositePlacement::ContinuousFit),
            Self::Strict => ([800, 600], CompositePlacement::IntegerFit),
        };
        WorldRenderMode::Fixed(
            FixedWorldTarget::new(size, CompositeSampling::Nearest, placement, dark()).unwrap(),
        )
    }
}

struct Demo {
    scene: Scene,
    config: SceneConfig,
    failure: Option<Failure>,
    restore_error: Option<Box<dyn Error>>,
    escaped: u64,
    scene_resets: u64,
    ui: UiState,
    mode_button: Option<ButtonResponse>,
    mode: PoseSampling2d,
    raster: Raster,
    follow: bool,
    slow: bool,
    previous: Pose2d,
    ticks_this_update: u8,
    collision_begins: u64,
    clicks: u64,
    reset_count: u64,
    reset_reason: &'static str,
    elapsed: Duration,
    admitted: Duration,
}

#[derive(Debug)]
enum Failure {
    Tick { attempted: u128, error: TickFailure },
    Runtime(RuntimeError),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tick { attempted, error } => {
                write!(f, "Tick {attempted} attempt failed\n{error}")
            }
            Self::Runtime(error) => write!(f, "Runtime rejected the update or edit\n{error}"),
        }
    }
}

impl Demo {
    fn new(config: SceneConfig, slow: bool) -> Self {
        Self {
            scene: Scene::new(config).expect("valid demonstration scene"),
            config,
            failure: None,
            restore_error: None,
            escaped: 0,
            scene_resets: 0,
            ui: UiState::default(),
            mode_button: None,
            mode: PoseSampling2d::Interpolated,
            raster: Raster::Direct,
            follow: false,
            slow,
            previous: Pose2d {
                position: START,
                angle: 0.0,
            },
            ticks_this_update: 0,
            collision_begins: 0,
            clicks: 0,
            reset_count: 0,
            reset_reason: "initial",
            elapsed: Duration::ZERO,
            admitted: Duration::ZERO,
        }
    }

    fn reset_reference(&mut self, reason: &'static str) {
        self.previous = self
            .scene
            .runtime
            .physics()
            .body(self.scene.probe.1)
            .unwrap()
            .pose;
        self.reset_count += 1;
        self.reset_reason = reason;
    }

    /// Stage a complete fresh scene before replacing the live runtime.
    fn restore(&mut self) {
        match Scene::new(self.config) {
            Ok(scene) => {
                self.scene = scene;
                self.failure = None;
                self.restore_error = None;
                self.escaped = 0;
                self.collision_begins = 0;
                self.scene_resets += 1;
                self.reset_reference("scene reset");
            }
            Err(error) => self.restore_error = Some(error),
        }
    }

    fn update(&mut self, elapsed: Duration, input: &InputState, frame: &PresentationFrame) {
        self.elapsed = elapsed;
        self.admitted = Duration::ZERO;
        self.ticks_this_update = 0;
        let mut ui = self.ui.begin(1, false);
        ui.button(
            MODE_BUTTON,
            UiRect::new([16.0, 16.0, 138.0, 30.0]).unwrap(),
            true,
        )
        .unwrap();
        self.mode_button = ui.resolve(frame, input).button(MODE_BUTTON);
        let clicks = self.mode_button.map_or(0, |button| button.activations);
        self.clicks += u64::from(clicks);
        if input.is_key_pressed(Key::I) ^ !clicks.is_multiple_of(2) {
            self.mode = match self.mode {
                PoseSampling2d::Latest => PoseSampling2d::Interpolated,
                PoseSampling2d::Interpolated => PoseSampling2d::Latest,
            };
        }
        if input.is_key_pressed(Key::C) {
            self.follow = !self.follow;
        }
        if input.is_key_pressed(Key::Digit1) {
            self.raster = Raster::Direct;
        }
        if input.is_key_pressed(Key::Digit2) {
            self.raster = Raster::Fixed;
        }
        if input.is_key_pressed(Key::Digit3) {
            self.raster = Raster::Strict;
        }
        if input.is_key_pressed(Key::R) {
            // The reset update admits no elapsed time. The next update starts
            // with a new scheduler and the application's next delivered delta.
            self.restore();
            return;
        }
        if self.failure.is_some() {
            return;
        }
        if input.is_key_pressed(Key::Space) {
            let paused = !self.scene.runtime.is_paused();
            self.scene.runtime.set_paused(paused);
            self.reset_reference(if paused { "pause" } else { "resume" });
        }
        if input.is_key_pressed(Key::S) {
            self.slow = !self.slow;
            self.scene.runtime.reset_pose_history();
            self.reset_reference("time-scale");
        }
        if input.is_key_pressed(Key::B)
            && let Err(error) = self.scene.toggle_extra(self.config)
        {
            self.failure = Some(Failure::Runtime(error));
            return;
        }
        self.advance(
            elapsed,
            input.is_key_pressed(Key::N),
            input.is_key_pressed(Key::T),
        );
    }

    fn advance(&mut self, elapsed: Duration, step: bool, teleport: bool) {
        self.admitted = Duration::ZERO;
        self.ticks_this_update = 0;
        if self.failure.is_some() {
            return;
        }
        if let Err(error) = self.scene.remove_escaped(&mut self.escaped) {
            self.failure = Some(Failure::Runtime(error));
            return;
        }
        self.advance_ticks(elapsed, step, teleport);
        if self.failure.is_none()
            && let Err(error) = self.scene.remove_escaped(&mut self.escaped)
        {
            self.failure = Some(Failure::Runtime(error));
        }
    }

    fn advance_ticks(&mut self, elapsed: Duration, step: bool, teleport: bool) {
        let probe = self.scene.probe.1;
        if teleport
            || self
                .scene
                .runtime
                .physics()
                .body(probe)
                .unwrap()
                .pose
                .position[0]
                >= 17.0
        {
            if let Err(error) = self.scene.runtime.teleport(
                probe,
                Pose2d {
                    position: START,
                    angle: 0.0,
                },
            ) {
                self.failure = Some(Failure::Runtime(RuntimeError::Physics(error)));
                return;
            }
            self.reset_reference(if teleport { "teleport" } else { "loop" });
        }

        let manual = self.scene.runtime.is_paused() && step;
        let admitted = if self.slow { elapsed / 2 } else { elapsed };
        let mut previous = self.previous;
        let report = match self.scene.runtime.update(admitted, manual, |tick| {
            // The trace compares this independent tick-entry reference with the sampler.
            previous = tick.body(probe)?.pose;
            Ok(())
        }) {
            Ok(report) => report,
            Err(error) => {
                self.failure = Some(Failure::Runtime(error));
                return;
            }
        };
        self.admitted = report.schedule.admitted;
        self.ticks_this_update = report.schedule.completed;
        self.previous = previous;
        if report.event_batches > 0 {
            self.collision_begins += self
                .scene
                .runtime
                .contact_batches()
                .flat_map(|batch| batch.events)
                .filter(|event| {
                    event.transition
                        == gamorama5000_engine::physics::events::ContactTransition::PhysicalBegin
                })
                .count() as u64;
        }
        if let Some(error) = report.failure {
            let attempted = u128::from(self.scene.runtime.physics().completed_ticks()) + 1;
            self.failure = Some(Failure::Tick { attempted, error });
            self.reset_reference("failure");
        } else if report.schedule.discarded > 0 || manual {
            self.reset_reference(if manual { "manual" } else { "discard" });
        }
    }

    fn simulation_status(&self) -> &'static str {
        if self.failure.is_some() {
            "Latched / awaiting reset"
        } else if self.scene.runtime.is_paused() {
            "Paused"
        } else {
            "Running"
        }
    }
}

#[derive(Clone, Copy)]
struct Displayed {
    position: [f64; 2],
    angle: f64,
    alpha: Option<f64>,
    current: Pose2d,
    camera_x: f64,
}

struct Hud {
    fonts: Fonts,
    font: FontHandle,
    controls: TextLayout,
    button: TextLayout,
    legend: TextLayout,
    rate_since: Option<(Instant, u64)>,
    observed_hz: f64,
}

impl Hud {
    fn new() -> Self {
        let mut fonts = Fonts::new();
        let font = fonts
            .register(
                Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .unwrap();
        let mut layout = |text| fonts.layout(font, text, TEXT).unwrap();
        let controls = layout(
            "I Mode   Space Pause   N Step   T Teleport   S Speed   B Body   C Follow   R Reset   1 Direct   2 Fixed",
        );
        let button = layout("Toggle mode [I]");
        let legend = layout("Gold cross  /  authoritative pose");
        Self {
            fonts,
            font,
            controls,
            button,
            legend,
            rate_since: None,
            observed_hz: 0.0,
        }
    }

    fn draw(
        &mut self,
        demo: &Demo,
        obs: DrawObservation,
        frame: &mut PresentationDraw2d<'_>,
    ) -> Displayed {
        if let Some(shown) = frame.last_presented() {
            let id = shown.identity.frame_id.0;
            let (since, first) = *self.rate_since.get_or_insert((obs.started_at, id));
            let seconds = obs.started_at.duration_since(since).as_secs_f64();
            if seconds >= 0.25 {
                self.observed_hz = id.saturating_sub(first) as f64 / seconds;
                self.rate_since = Some((obs.started_at, id));
            }
        }
        let sampler = demo.scene.runtime.presentation_sampler(demo.mode);
        let visible = sampler.pose(demo.scene.probe.0).unwrap();
        let current = demo
            .scene
            .runtime
            .physics()
            .body(demo.scene.probe.1)
            .unwrap()
            .pose;
        let [x, y] = visible.position();
        let camera_x = if demo.follow {
            x.clamp(240.0, 560.0)
        } else {
            400.0
        };
        let displayed = Displayed {
            position: [x, y],
            angle: visible.angle(),
            alpha: sampler.alpha(),
            current,
            camera_x,
        };
        frame.set_view(
            FIT,
            Camera2d::new([displayed.camera_x, 300.0], 0.0, 1.0).unwrap(),
        );
        frame.set_world_rendering(demo.raster.world_mode()).unwrap();
        let mut world = frame.world();
        world.fill_rectangle(-800.0, 0.0, 2400.0, 600.0, dark());
        for x in (0..=800).step_by(40) {
            world.draw_line([x as f32, 160.0], [x as f32, 555.0], 1.0, grid());
        }
        world.draw_line([38.0, y as f32], [762.0, y as f32], 2.0, grid());
        for shape in demo.scene.shapes() {
            let [w, h] = shape.half_extents;
            world.set_transform(sampler.pose(shape.entity).unwrap().transform());
            world.fill_rectangle(-w, -h, 2.0 * w, 2.0 * h, shape.color);
            world.draw_line([0.0, 0.0], [w, 0.0], 2.0, dark());
        }
        world.set_transform(Transform2d::new(displayed.position, displayed.angle, 1.0).unwrap());
        world.fill_rectangle(-20.0, -12.0, 40.0, 24.0, blue());
        world.draw_line([2.0, 0.0], [22.0, 0.0], 3.0, Color::WHITE);
        world.reset_transform();
        let [px, py] = displayed.current.position;
        let [cx, cy] = [(px * UNITS) as f32, (-py * UNITS) as f32];
        world.stroke_circle(cx, cy, 24.0, 2.0, gold());
        world.draw_line([cx - 29.0, cy], [cx + 29.0, cy], 2.0, gold());
        world.draw_line([cx, cy - 30.0], [cx, cy + 30.0], 2.0, gold());

        let phase = displayed
            .alpha
            .map_or_else(|| "latest".into(), |a| format!("{a:.3}"));
        let speed = if demo.slow {
            "0.5x reduced simulation speed"
        } else {
            "1x simulation speed"
        };
        let status = format!(
            "{:?} / {:?}    {} Hz solver    {:.1} observed presents/s\n{speed} / {}",
            demo.mode,
            demo.raster,
            demo.config.hz,
            self.observed_hz,
            demo.simulation_status(),
        );
        let status = self.fonts.layout(self.font, &status, TEXT).unwrap();
        let details = format!(
            "Tick {}   alpha {phase}   contacts {}   escaped {}   history {} ({})\nPrevious ({:.1}, {:.1})   Current ({:.1}, {:.1})   Shown ({x:.1}, {y:.1})",
            demo.scene.runtime.physics().completed_ticks(),
            demo.collision_begins,
            demo.escaped,
            demo.reset_count,
            demo.reset_reason,
            demo.previous.position[0] * UNITS,
            -demo.previous.position[1] * UNITS,
            current.position[0] * UNITS,
            -current.position[1] * UNITS,
        );
        let details = self.fonts.layout(self.font, &details, TEXT).unwrap();
        let width = frame
            .metrics()
            .map_or(800.0, |m| m.logical_size()[0] as f32);
        let mut overlay = frame.overlay();
        let extra_height = f32::from(u8::from(demo.failure.is_some())) * 54.0
            + f32::from(u8::from(demo.restore_error.is_some())) * 22.0;
        overlay.fill_rectangle(
            0.0,
            0.0,
            width,
            127.0 + extra_height,
            Color::rgba(0.05, 0.085, 0.13, 0.96),
        );
        let mut diagnostics_y = 126.0;
        if let Some(failure) = &demo.failure {
            let text = format!("{failure}\nPress R to restore and resume");
            let layout = self.fonts.layout(self.font, &text, TEXT).unwrap();
            overlay
                .draw_layout(&layout, [16.0, diagnostics_y], gold())
                .unwrap();
            diagnostics_y += 54.0;
        }
        if let Some(error) = &demo.restore_error {
            let line = format!("Reset failed: {error}");
            let layout = self.fonts.layout(self.font, &line, TEXT).unwrap();
            overlay
                .draw_layout(&layout, [16.0, diagnostics_y], gold())
                .unwrap();
        }
        overlay
            .draw_layout(&status, [166.0, 16.0], Color::WHITE)
            .unwrap();
        overlay
            .draw_layout(&details, [16.0, 51.0], Color::WHITE)
            .unwrap();
        overlay
            .draw_layout(&self.controls, [16.0, 89.0], Color::WHITE)
            .unwrap();
        overlay
            .draw_layout(&self.legend, [16.0, 105.0], gold())
            .unwrap();
        if let Some(response) = demo.mode_button {
            let appearance = |background| ButtonAppearance {
                panel: PanelStyle {
                    background,
                    border: None,
                },
                tint: Color::WHITE,
            };
            UiPainter::new(overlay, UiScale::new(1.0).unwrap())
                .button(
                    response,
                    &self.button,
                    ButtonStyle {
                        normal: appearance(grid()),
                        hovered: appearance(blue()),
                        pressed: appearance(dark()),
                        disabled: appearance(grid()),
                        padding: 4.0,
                    },
                )
                .unwrap();
        }
        displayed
    }
}

#[derive(Clone, Copy)]
pub enum ValidationMode {
    Short,
    Lifecycle,
}

pub fn run(
    mut window: WindowConfig,
    validate: Option<ValidationMode>,
) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 — Fixed-step interpolation".into();
    let presentation = PresentationConfig {
        visibility: FIT,
        camera: Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap(),
        background: dark(),
    };
    #[cfg(feature = "profiling")]
    if let Some(mode) = validate {
        return validation::run(window, presentation, mode);
    }
    debug_assert!(validate.is_none());
    let mut hud = Hud::new();
    run_presented_with_redraw(
        window,
        presentation,
        RedrawRate::new(REQUEST_CEILING).unwrap(),
        |_| Ok(Demo::new(SceneConfig::default(), false)),
        Demo::update,
        move |demo, obs, frame| {
            hud.draw(demo, obs, frame);
        },
    )
}
