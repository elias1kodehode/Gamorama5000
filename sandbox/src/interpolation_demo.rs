use std::sync::Arc;
use std::time::{Duration, Instant};

use gamorama5000_engine::ecs::Entity;
use gamorama5000_engine::physics::runtime::{
    PhysicsRuntime2d, PoseSampling2d, PresentationScale2d,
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

#[cfg(feature = "profiling")]
mod validation;

const HZ: u32 = 30;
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

#[derive(Clone, Copy)]
struct Shape {
    entity: Entity,
    half_extents: [f32; 2],
    color: Color,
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
    runtime: PhysicsRuntime2d,
    probe: (Entity, BodyId),
    shapes: Vec<Shape>,
    extra: Option<Shape>,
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

fn actor(position: [f64; 2], mode: BodyMode2d) -> BodyDesc2d {
    BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    }
}

fn add_box(
    runtime: &mut PhysicsRuntime2d,
    body: BodyDesc2d,
    half_extents: [f64; 2],
    color: Color,
) -> Shape {
    let mut collider = ColliderDesc2d::new(Shape2d::Box { half_extents });
    collider.material.restitution = 0.65;
    let (entity, _) = runtime.spawn_bound(body, Some(collider)).unwrap();
    Shape {
        entity,
        half_extents: half_extents.map(|v| (v * UNITS) as f32),
        color,
    }
}

fn falling_box(position: [f64; 2], angular: f64) -> BodyDesc2d {
    actor(
        position,
        BodyMode2d::Dynamic {
            velocity: Velocity2d {
                linear: [0.0; 2],
                angular,
            },
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 0.3,
            },
        },
    )
}

impl Demo {
    fn new(slow: bool) -> Self {
        let mut runtime = PhysicsRuntime2d::new(
            StepConfig2d {
                frequency_hz: HZ,
                ..StepConfig2d::default()
            },
            PresentationScale2d::new(UNITS).unwrap(),
            4,
        )
        .unwrap();
        runtime.set_pose_history_enabled(true).unwrap();
        runtime.set_contact_tracking(true);
        let probe = runtime
            .spawn_bound(
                actor(
                    START,
                    BodyMode2d::Kinematic {
                        velocity: Velocity2d {
                            linear: [PROBE_SPEED, 0.0],
                            angular: 2.0,
                        },
                    },
                ),
                None,
            )
            .unwrap();
        let shapes = vec![
            add_box(
                &mut runtime,
                actor([10.0, -13.6], BodyMode2d::Static),
                [9.6, 0.30],
                grid(),
            ),
            add_box(
                &mut runtime,
                falling_box([10.0, -9.5], 2.25),
                [0.55, 0.45],
                Color::rgba(0.18, 0.82, 0.74, 1.0),
            ),
            add_box(
                &mut runtime,
                falling_box([14.0, -9.0], -1.9),
                [0.65, 0.40],
                Color::rgba(0.77, 0.49, 0.91, 1.0),
            ),
        ];
        Self {
            runtime,
            probe,
            shapes,
            extra: None,
            ui: UiState::default(),
            mode_button: None,
            mode: PoseSampling2d::Interpolated,
            raster: Raster::Direct,
            follow: false,
            slow,
            previous: actor(START, BodyMode2d::Static).pose,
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
        self.previous = self.runtime.physics().body(self.probe.1).unwrap().pose;
        self.reset_count += 1;
        self.reset_reason = reason;
    }

    fn update(&mut self, elapsed: Duration, input: &InputState, frame: &PresentationFrame) {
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
        if input.is_key_pressed(Key::Space) {
            self.runtime.set_paused(!self.runtime.is_paused());
            self.reset_reference(if self.runtime.is_paused() {
                "pause"
            } else {
                "resume"
            });
        }
        if input.is_key_pressed(Key::S) {
            self.slow = !self.slow;
            self.runtime.reset_pose_history();
            self.reset_reference("time-scale");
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
        if input.is_key_pressed(Key::B) {
            if let Some(shape) = self.extra.take() {
                self.runtime.despawn(shape.entity).unwrap();
            } else {
                self.extra = Some(add_box(
                    &mut self.runtime,
                    falling_box([7.0, -7.5], 3.5),
                    [0.46; 2],
                    gold(),
                ));
            }
        }
        let keyboard_teleport = input.is_key_pressed(Key::T);
        if keyboard_teleport
            || self
                .runtime
                .physics()
                .body(self.probe.1)
                .unwrap()
                .pose
                .position[0]
                >= 17.0
        {
            self.runtime
                .teleport(
                    self.probe.1,
                    Pose2d {
                        position: START,
                        angle: 0.0,
                    },
                )
                .unwrap();
            self.reset_reference(if keyboard_teleport {
                "teleport"
            } else {
                "loop"
            });
        }

        let manual = self.runtime.is_paused() && input.is_key_pressed(Key::N);
        self.elapsed = elapsed;
        let admitted = if self.slow { elapsed / 2 } else { elapsed };
        let mut previous = self.previous;
        let report = self
            .runtime
            .update(admitted, manual, |tick| {
                // An independent reference for this probe. This reads the solver
                // at tick entry so the trace can check the production sampler.
                previous = tick.body(self.probe.1)?.pose;
                Ok(())
            })
            .unwrap();
        self.admitted = report.schedule.admitted;
        self.ticks_this_update = report.schedule.completed;
        self.previous = previous;
        if report.failure.is_some() || report.schedule.discarded > 0 || manual {
            let reason = if report.failure.is_some() {
                "failure"
            } else if manual {
                "manual"
            } else {
                "discard"
            };
            self.reset_reference(reason);
        }
        if report.event_batches > 0 {
            self.collision_begins += self
                .runtime
                .contact_batches()
                .flat_map(|batch| batch.events)
                .filter(|event| {
                    event.transition
                        == gamorama5000_engine::physics::events::ContactTransition::PhysicalBegin
                })
                .count() as u64;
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
            "I Mode   Space Pause   N Step   T Teleport   S Speed   B Body   C Follow   1 Direct   2 Fixed",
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
        let sampler = demo.runtime.presentation_sampler(demo.mode);
        let visible = sampler.pose(demo.probe.0).unwrap();
        let current = demo.runtime.physics().body(demo.probe.1).unwrap().pose;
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
        for shape in demo.shapes.iter().chain(demo.extra.iter()) {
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
        let pause = if demo.runtime.is_paused() {
            " / paused"
        } else {
            ""
        };
        let status = format!(
            "{:?} / {:?}    {HZ} Hz solver    {:.1} observed presents/s\n{speed}{pause}",
            demo.mode, demo.raster, self.observed_hz,
        );
        let status = self.fonts.layout(self.font, &status, TEXT).unwrap();
        let details = format!(
            "Tick {}   alpha {phase}   contact begins {}   history {} ({})\nPrevious ({:.1}, {:.1})   Current ({:.1}, {:.1})   Shown ({x:.1}, {y:.1})",
            demo.runtime.physics().completed_ticks(),
            demo.collision_begins,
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
        overlay.fill_rectangle(0.0, 0.0, width, 127.0, Color::rgba(0.05, 0.085, 0.13, 0.96));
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

pub fn run(mut window: WindowConfig, validate: bool) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 — Fixed-step interpolation".into();
    let presentation = PresentationConfig {
        visibility: FIT,
        camera: Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap(),
        background: dark(),
    };
    #[cfg(feature = "profiling")]
    if validate {
        return validation::run(window, presentation);
    }
    debug_assert!(!validate);
    let mut hud = Hud::new();
    run_presented_with_redraw(
        window,
        presentation,
        RedrawRate::new(REQUEST_CEILING).unwrap(),
        |_| Ok(Demo::new(false)),
        Demo::update,
        move |demo, obs, frame| {
            hud.draw(demo, obs, frame);
        },
    )
}
