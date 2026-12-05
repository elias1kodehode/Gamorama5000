use std::ffi::{OsStr, OsString};
use std::process::ExitCode;
use std::time::Duration;

use gamorama5000_engine::physics::runtime::PoseSampling2d;
use gamorama5000_engine::presentation::{
    CompositePlacement, CompositeSampling, FixedWorldTarget, PresentationConfig,
    PresentationDraw2d, PresentationFrame, WorldRenderMode, WorldRenderSettingsError,
};
use gamorama5000_engine::ui::{ButtonResponse, UiState};
use gamorama5000_engine::viewport::{
    ContentRect, PhysicalRect, Pick2d, Visibility2d, WindowMetrics,
};
use gamorama5000_engine::{
    Camera2d, Color, InputState, Key, MouseButton, RedrawRate, TextureError, TextureFilter,
    TextureHandle, TextureRegistry, WindowConfig, run_presented_with_redraw,
};

mod panels;
mod scene;
#[cfg(test)]
mod tests;
#[cfg(feature = "profiling")]
mod validation;

use panels::{Action, Layout, Text, blue, dark, gold, ink, muted};
use scene::{HZ, MAX_DYNAMIC, Scene, Shape, UNITS, physics_point};

fn arena() -> Color {
    Color::rgba(0.036, 0.066, 0.104, 1.0)
}
const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunMode {
    Normal,
    Validate,
    Measure,
}

#[derive(Clone, Copy)]
struct Options {
    hz: u16,
    mode: RunMode,
    population: usize,
    fixed: bool,
    latest: bool,
    separate: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let mut opts = Self {
            hz: 120,
            mode: RunMode::Normal,
            population: 8,
            fixed: false,
            latest: false,
            separate: false,
        };
        while let Some(arg) = args.next() {
            match arg.to_str()? {
                "--redraw-hz" => {
                    opts.hz = args
                        .next()
                        .as_deref()
                        .and_then(OsStr::to_str)?
                        .parse()
                        .ok()?;
                    if !matches!(opts.hz, 30 | 60 | 120 | 240) {
                        return None;
                    }
                }
                "--validate" if cfg!(feature = "profiling") && opts.mode == RunMode::Normal => {
                    opts.mode = RunMode::Validate
                }
                "--measure" if cfg!(feature = "profiling") && opts.mode == RunMode::Normal => {
                    opts.mode = RunMode::Measure
                }
                "--dense" => opts.population = 32,
                "--fixed" => opts.fixed = true,
                "--latest" => opts.latest = true,
                "--separate" => opts.separate = true,
                _ => return None,
            }
        }
        if opts.mode != RunMode::Measure
            && (opts.population != 8 || opts.fixed || opts.latest || opts.separate)
        {
            return None;
        }
        Some(opts)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Raster {
    Direct,
    Low,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    raster: Raster,
    visibility: Visibility2d,
    filter: CompositeSampling,
    placement: CompositePlacement,
    center: [f64; 2],
    zoom: f64,
    follow: bool,
    poses: PoseSampling2d,
    separate: bool,
}

impl View {
    fn new(opts: Options) -> Self {
        Self {
            raster: if opts.fixed {
                Raster::Low
            } else {
                Raster::Direct
            },
            visibility: FIT,
            filter: CompositeSampling::Nearest,
            placement: CompositePlacement::ContinuousFit,
            center: [0.0; 2],
            zoom: 1.0,
            follow: false,
            poses: if opts.latest {
                PoseSampling2d::Latest
            } else {
                PoseSampling2d::Interpolated
            },
            separate: opts.separate,
        }
    }

    fn mode(self) -> Result<WorldRenderMode, WorldRenderSettingsError> {
        let size = match self.raster {
            Raster::Direct => return Ok(WorldRenderMode::Direct),
            Raster::Low => [400, 300],
            Raster::High => [800, 600],
        };
        FixedWorldTarget::new(size, self.filter, self.placement, arena())
            .map(WorldRenderMode::Fixed)
    }

    fn view_name(self) -> &'static str {
        match self.visibility {
            Visibility2d::Fit { .. } => "Fit",
            Visibility2d::FixedHeight { .. } => "Fixed height",
            Visibility2d::LegacyLogical => "Logical",
        }
    }
}

#[derive(Default)]
struct Diagnostics {
    updates: u64,
    activations: u64,
    world_presses: u64,
    ui_consumed_presses: u64,
    dropped: u64,
    last_pick: Option<Pick2d>,
    completed: u8,
    resets: u64,
    rate_interval: Duration,
    last_rate_frame: Option<u64>,
    observed_presents: Option<f64>,
    refresh: Duration,
    published_layout: Option<(WindowMetrics, PhysicalRect, ContentRect)>,
}

struct Lab {
    options: Options,
    scene: Scene,
    view: View,
    text: Text,
    sprite: TextureHandle,
    ui: UiState,
    layout: Option<Layout>,
    responses: [Option<ButtonResponse>; Action::COUNT],
    modal: bool,
    slow: bool,
    notice: String,
    diagnostics: Diagnostics,
}

impl Lab {
    fn new(
        options: Options,
        scene: Scene,
        registry: &mut TextureRegistry<'_>,
    ) -> Result<Self, TextureError> {
        Ok(Self {
            options,
            scene,
            view: View::new(options),
            text: Text::new(),
            sprite: marker_texture(registry)?,
            ui: UiState::default(),
            layout: None,
            responses: [None; Action::COUNT],
            modal: false,
            slow: false,
            notice: String::new(),
            diagnostics: Diagnostics {
                refresh: Duration::from_secs(1),
                ..Default::default()
            },
        })
    }

    fn enabled(&self, action: Action) -> bool {
        let fixed = self.view.raster != Raster::Direct;
        let runnable = self.scene.failure.is_none();
        let body = self.scene.selected.is_some();
        match action {
            Action::Low | Action::High => self.view.visibility == FIT,
            Action::Visibility => !fixed,
            Action::Placement => fixed && self.view.filter == CompositeSampling::Nearest,
            Action::Filter => fixed && self.view.placement == CompositePlacement::ContinuousFit,
            Action::Follow => body || self.view.follow,
            Action::Pause | Action::Speed => runnable,
            Action::Step => runnable && self.scene.runtime.is_paused(),
            Action::Impulse | Action::Teleport | Action::Remove => runnable && body,
            Action::Circle | Action::Crate => runnable && self.scene.dynamic_count() < MAX_DYNAMIC,
            _ => true,
        }
    }

    fn update(&mut self, delta: Duration, input: &InputState, frame: &PresentationFrame) {
        self.diagnostics.updates = self.diagnostics.updates.saturating_add(1);
        self.diagnostics.completed = 0;
        self.diagnostics.dropped = self
            .diagnostics
            .dropped
            .saturating_add(frame.dropped_pointer_button_events());
        self.layout = frame.metrics().map(Layout::new);
        let modal = self.modal;
        let actions: &[Action] = if modal {
            &Action::MODAL
        } else {
            &Action::NORMAL
        };
        let mut enabled = [false; Action::COUNT];
        for &action in actions {
            enabled[action as usize] = self.enabled(action);
        }
        let screen = u64::from(modal) | (u64::from(self.view.separate) << 1);
        let mut registration = self.ui.begin(screen, modal);
        self.responses = [None; Action::COUNT];
        if let Some(layout) = self.layout {
            if !modal {
                for rect in [layout.hud, layout.body, layout.settings] {
                    registration.block(rect).unwrap();
                }
            }
            for &action in actions {
                registration
                    .button(action.id(), layout.button(action), enabled[action as usize])
                    .unwrap();
            }
        }
        let ui = registration.resolve(frame, input);
        let mut pick = None;
        for (index, event) in frame.pointer_button_events().iter().enumerate() {
            if event.button == MouseButton::Left && event.pressed {
                if ui.world_available(index) && frame.dropped_pointer_button_events() == 0 {
                    self.diagnostics.world_presses =
                        self.diagnostics.world_presses.saturating_add(1);
                    pick = Some(event.pick());
                } else {
                    self.diagnostics.ui_consumed_presses =
                        self.diagnostics.ui_consumed_presses.saturating_add(1);
                }
            }
        }
        for &action in actions {
            self.responses[action as usize] = ui.button(action.id());
        }
        self.handle_pick(pick);

        let mut manual = false;
        let mut hold_admission = false;
        let before_scene = self.diagnostics.resets;
        let mut edited = pick.is_some();
        for &action in actions {
            if self.modal != modal {
                break;
            }
            let clicks = self.responses[action as usize].map_or(0, |response| response.activations);
            self.diagnostics.activations = self
                .diagnostics
                .activations
                .saturating_add(u64::from(clicks));
            let key = shortcut(action).is_some_and(|key| input.is_key_pressed(key));
            edited |= key || clicks > 0;
            for _ in 0..clicks.saturating_add(u8::from(key)) {
                if self.modal != modal {
                    break;
                }
                if self.enabled(action) {
                    manual |= action == Action::Step;
                    hold_admission |= action == Action::Pause;
                    self.notice.clear();
                    if let Err(error) = self.apply(action) {
                        self.notice = error.to_string();
                    }
                } else if key {
                    self.notice = match action {
                        Action::Low | Action::High => {
                            "Choose Fit on Direct before selecting a fixed target"
                        }
                        Action::Filter => {
                            "Linear sampling is available with Fixed and Continuous fit"
                        }
                        Action::Placement => "Integer placement requires Fixed and Nearest",
                        _ => "Control unavailable for current scene state",
                    }
                    .into();
                }
            }
        }
        if !modal && !self.modal {
            self.pan(delta, input);
            #[cfg(feature = "profiling")]
            self.inject_validation(input, frame);
        }
        if !modal && !self.modal && self.diagnostics.resets == before_scene && !hold_admission {
            let admitted = if self.slow { delta / 2 } else { delta };
            self.diagnostics.completed =
                self.scene
                    .advance(admitted, manual, self.options.mode == RunMode::Measure);
        }
        self.refresh(delta, frame, edited);
    }

    fn handle_pick(&mut self, pick: Option<Pick2d>) {
        if let Some(pick) = pick {
            self.diagnostics.last_pick = Some(pick);
            if let Pick2d::Inside { world } = pick
                && let Err(error) = self.scene.pick(world)
            {
                self.notice = error.to_string();
            }
        }
    }

    fn pan(&mut self, delta: Duration, input: &InputState) {
        let speed = 210.0 * delta.as_secs_f64().min(0.05) / self.view.zoom;
        for (axis, lo, hi) in [
            (0, Key::ArrowLeft, Key::ArrowRight),
            (1, Key::ArrowUp, Key::ArrowDown),
        ] {
            let direction = i8::from(input.is_key_down(hi)) - i8::from(input.is_key_down(lo));
            if direction != 0 {
                self.view.follow = false;
                self.view.center[axis] =
                    (self.view.center[axis] + f64::from(direction) * speed).clamp(-680.0, 680.0);
            }
        }
        let zoom = i8::from(input.is_key_pressed(Key::E)) - i8::from(input.is_key_pressed(Key::Q));
        self.view.zoom = (self.view.zoom * 1.18_f64.powi(i32::from(zoom))).clamp(0.45, 3.0);
    }

    fn apply(&mut self, action: Action) -> Result<(), Box<dyn std::error::Error>> {
        match action {
            Action::Direct => self.view.raster = Raster::Direct,
            Action::Low => self.view.raster = Raster::Low,
            Action::High => self.view.raster = Raster::High,
            Action::Visibility => {
                self.view.visibility = match self.view.visibility {
                    Visibility2d::Fit { .. } => Visibility2d::FixedHeight { height: 600.0 },
                    Visibility2d::FixedHeight { .. } => Visibility2d::LegacyLogical,
                    Visibility2d::LegacyLogical => FIT,
                }
            }
            Action::Filter => {
                self.view.filter = if self.view.filter == CompositeSampling::Nearest {
                    CompositeSampling::Linear
                } else {
                    CompositeSampling::Nearest
                }
            }
            Action::Placement => {
                self.view.placement = if self.view.placement == CompositePlacement::ContinuousFit {
                    CompositePlacement::IntegerFit
                } else {
                    CompositePlacement::ContinuousFit
                }
            }
            Action::Sampling => {
                self.view.poses = if self.view.poses == PoseSampling2d::Latest {
                    PoseSampling2d::Interpolated
                } else {
                    PoseSampling2d::Latest
                }
            }
            Action::Follow => self.view.follow = !self.view.follow,
            Action::Pause => self
                .scene
                .runtime
                .set_paused(!self.scene.runtime.is_paused()),
            Action::Speed => {
                self.slow = !self.slow;
                self.scene.runtime.reset_pose_history();
            }
            Action::Circle => self.scene.spawn(Shape::Circle)?,
            Action::Crate => self.scene.spawn(Shape::Crate)?,
            Action::Impulse => self.scene.impulse()?,
            Action::Teleport => self.scene.teleport()?,
            Action::Remove => self.scene.remove_selected()?,
            Action::Camera => {
                self.view.center = [0.0; 2];
                self.view.zoom = 1.0;
                self.view.follow = false;
            }
            Action::Reset => self.modal = true,
            Action::Panel => self.view.separate = !self.view.separate,
            Action::ApplyReset => {
                self.scene = Scene::new(self.options.population)?;
                self.diagnostics.resets = self.diagnostics.resets.saturating_add(1);
                self.modal = false;
            }
            Action::Cancel => self.modal = false,
            Action::Step => {} // Applied once by the scheduler below.
        }
        Ok(())
    }

    fn center(&self) -> [f64; 2] {
        if self.view.follow
            && let Some(actor) = self.scene.selected_actor()
            && let Some(pose) = self
                .scene
                .runtime
                .presentation_sampler(self.view.poses)
                .pose(actor.entity)
        {
            pose.position()
        } else {
            self.view.center
        }
    }

    fn refresh(&mut self, delta: Duration, frame: &PresentationFrame, dirty: bool) {
        let shown = frame.last_presented();
        let present = shown.map(|p| p.identity.frame_id.0);
        self.diagnostics.rate_interval = self.diagnostics.rate_interval.saturating_add(delta);
        if self.diagnostics.last_rate_frame.is_none() {
            self.diagnostics.last_rate_frame = present;
        }
        if self.diagnostics.rate_interval >= Duration::from_secs(1) {
            if let (Some(last), Some(now)) = (self.diagnostics.last_rate_frame, present) {
                self.diagnostics.observed_presents = Some(
                    now.saturating_sub(last) as f64 / self.diagnostics.rate_interval.as_secs_f64(),
                );
            }
            self.diagnostics.last_rate_frame = present;
            self.diagnostics.rate_interval = Duration::ZERO;
        }
        self.diagnostics.refresh = self.diagnostics.refresh.saturating_add(delta);
        let published_layout =
            shown.map(|p| (p.mapping.metrics(), p.mapping.panel(), p.mapping.content()));
        let layout_changed = self.diagnostics.published_layout != published_layout;
        self.diagnostics.published_layout = published_layout;
        if !dirty && !layout_changed && self.diagnostics.refresh < Duration::from_millis(220) {
            return;
        }
        self.diagnostics.refresh = Duration::ZERO;
        let mode = match self.view.raster {
            Raster::Direct => "Direct",
            Raster::Low => "Fixed 400 x 300",
            Raster::High => "Fixed 800 x 600",
        };
        let [x, y] = self.center();
        let stats = shown.map_or_else(|| "Awaiting presentation".into(), |p| {
            let [w, h] = p.mapping.metrics().physical_size();
            let [lw, lh] = p.mapping.metrics().logical_size();
            let d = p.mapping.metrics().scale_factor();
            let panel = p.mapping.panel();
            let rect = p.mapping.content();
            let [cx, cy] = rect.min().0;
            let [cw, ch] = rect.size();
            let [px, py] = panel.origin;
            let [pw, ph] = panel.size;
            format!("Client {lw:.0}x{lh:.0} logical / {w}x{h} px / DPI {d:.2} / Panel {px},{py} {pw}x{ph} / Content {cx:.1},{cy:.1} {cw:.1}x{ch:.1}")
        });
        let rate = self
            .diagnostics
            .observed_presents
            .map_or("-".into(), |n| format!("{n:.0}"));
        let alpha = self
            .scene
            .runtime
            .presentation_sampler(self.view.poses)
            .alpha()
            .map_or("-".into(), |n| format!("{n:.3}"));
        let view = format!(
            "{mode} / {} panel / {} / {:?}/{:?} / Camera {x:.0},{y:.0} x{:.2} / {:?} alpha {alpha}",
            if self.view.separate {
                "Separate"
            } else {
                "Full"
            },
            self.view.view_name(),
            self.view.filter,
            self.view.placement,
            self.view.zoom,
            self.view.poses
        );
        let simulation = format!(
            "{HZ} Hz solver / Tick {} / {}x / Redraw {} Hz requested / {rate} presents/s / Bodies {}/{}",
            self.scene.runtime.physics().completed_ticks(),
            if self.slow { "0.5" } else { "1" },
            self.options.hz,
            self.scene.dynamic_count(),
            MAX_DYNAMIC
        );
        let status = if let Some(error) = &self.scene.failure {
            format!("{error} / R then Enter to reset")
        } else if !self.notice.is_empty() {
            self.notice.clone()
        } else if frame.world_render_report().is_some_and(|r| {
            !matches!(
                r.outcome(),
                gamorama5000_engine::presentation::WorldRenderOutcome::Presented
            )
        }) {
            format!(
                "{:?} / P restores full panel / 1 selects Direct",
                frame.world_render_report().unwrap().outcome()
            )
        } else {
            format!(
                "{} / Contact begins {} / Points {} / Escaped {} / Dropped input {}",
                if self.scene.runtime.is_paused() {
                    "Paused"
                } else {
                    "Running"
                },
                self.scene.collision_begins,
                self.scene.last_points,
                self.scene.escaped,
                self.diagnostics.dropped
            )
        };
        let selected = self.scene.selected_actor().and_then(|actor| {
            let body = self.scene.runtime.physics().body(actor.id).ok()?;
            let shown = self.scene.runtime.presentation_sampler(self.view.poses).pose(actor.entity)?;
            let [ax, ay] = body.pose.position;
            let [bx, by] = physics_point(shown.position());
            Some(format!("{:?} / physics ({ax:.2}, {ay:.2}, {:.2} rad) / shown ({bx:.2}, {by:.2}, {:.2} rad)", actor.shape, body.pose.angle, -shown.angle()))
        }).unwrap_or_else(|| "Click a dynamic body in the world to select it.".into());
        self.text.update([
            stats,
            view,
            simulation,
            status,
            selected,
            "Arrows pan / Q/E zoom / C camera / P panel / R reset / Space pause / N step".into(),
        ]);
    }

    fn draw(&self, frame: &mut PresentationDraw2d<'_>) -> Result<(), WorldRenderSettingsError> {
        let camera = Camera2d::new(self.center(), 0.0, self.view.zoom).unwrap();
        frame.set_background(Color::rgba(0.012, 0.022, 0.043, 1.0));
        frame.set_view(self.view.visibility, camera);
        let panel = if self.view.separate {
            frame
                .metrics()
                .map(|metrics| Layout::new(metrics).world_panel())
        } else {
            None
        };
        frame.set_world_panel(panel);
        frame.set_world_rendering(self.view.mode()?)?;
        {
            let mut world = frame.world();
            world.fill_rectangle(-370.0, -240.0, 740.0, 448.0, arena());
            world.stroke_rectangle(
                -370.0,
                -240.0,
                740.0,
                448.0,
                2.0,
                Color::rgba(0.15, 0.26, 0.39, 1.0),
            );
            for x in (-320..=320).step_by(40) {
                world.draw_line([x as f32, -128.0], [x as f32, 168.0], 1.0, dark());
            }
            for y in (-128..=168).step_by(40) {
                world.draw_line([-354.0, y as f32], [354.0, y as f32], 1.0, dark());
            }
            world.fill_rectangle(-331.0, -170.0, 45.0, 44.0, dark());
            let _ = world.draw_sprite(self.sprite, [-326.0, -165.0, 35.0, 34.0], Color::WHITE);
            let _ = world.draw_layout(&self.text.world_title, [-274.0, -178.0], ink());
            let _ = world.draw_layout(&self.text.world_note, [-273.0, -144.0], muted());
            let sampler = self.scene.runtime.presentation_sampler(self.view.poses);
            for actor in &self.scene.actors {
                let Some(pose) = sampler.pose(actor.entity) else {
                    continue;
                };
                world.set_transform(pose.transform());
                let [x, y] = actor.shape.dimensions().map(|v| v * UNITS as f32);
                let selected = self.scene.selected == Some(actor.id);
                match actor.shape {
                    Shape::Circle => {
                        world.fill_circle(0.0, 0.0, x, blue());
                        if selected {
                            world.stroke_circle(0.0, 0.0, x + 3.0, 2.0, gold());
                        }
                        world.draw_line([0.0; 2], [x - 3.0, 0.0], 2.0, dark());
                    }
                    shape => {
                        let color = match shape {
                            Shape::Crate => Color::rgba(0.79, 0.48, 0.12, 1.0),
                            Shape::Platform => Color::rgba(0.33, 0.63, 0.82, 1.0),
                            _ => Color::rgba(0.17, 0.26, 0.38, 1.0),
                        };
                        world.fill_rectangle(-x, -y, x * 2.0, y * 2.0, color);
                        if matches!(shape, Shape::Platform | Shape::Crate) {
                            let _ = world.draw_sprite(
                                self.sprite,
                                [-y + 2.0, -y + 2.0, y * 2.0 - 4.0, y * 2.0 - 4.0],
                                Color::WHITE,
                            );
                        }
                        if selected {
                            world.stroke_rectangle(
                                -x - 3.0,
                                -y - 3.0,
                                2.0 * x + 6.0,
                                2.0 * y + 6.0,
                                2.0,
                                gold(),
                            );
                        }
                    }
                }
            }
            world.reset_transform();
        }
        if let Some(layout) = self
            .layout
            .filter(|layout| Some(layout.metrics) == frame.metrics())
        {
            self.text
                .paint(frame.overlay(), layout, &self.responses, self.modal);
        }
        Ok(())
    }
}

fn shortcut(action: Action) -> Option<Key> {
    Some(match action {
        Action::Direct => Key::Digit1,
        Action::Low => Key::Digit2,
        Action::High => Key::Digit3,
        Action::Visibility => Key::V,
        Action::Filter => Key::L,
        Action::Placement => Key::J,
        Action::Sampling => Key::I,
        Action::Follow => Key::F,
        Action::Pause => Key::Space,
        Action::Step => Key::N,
        Action::Speed => Key::S,
        Action::Circle => Key::B,
        Action::Crate => Key::X,
        Action::Impulse => Key::G,
        Action::Teleport => Key::T,
        Action::Remove => Key::Delete,
        Action::Camera => Key::C,
        Action::Reset => Key::R,
        Action::Panel => Key::P,
        Action::ApplyReset => Key::Enter,
        Action::Cancel => Key::Escape,
    })
}

fn marker_texture(registry: &mut TextureRegistry<'_>) -> Result<TextureHandle, TextureError> {
    let mut data = [0; 16 * 16 * 4];
    for (index, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = index % 16;
        let y = index / 16;
        let color = if x.abs_diff(7) + y.abs_diff(7) < 5 {
            [242, 180, 70, 255]
        } else if (x / 4 + y / 4).is_multiple_of(2) {
            [30, 80, 151, 255]
        } else {
            [16, 46, 92, 255]
        };
        *pixel = color;
    }
    registry.create_rgba8([16, 16], &data, TextureFilter::Nearest)
}

pub(super) fn launch(mut window: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(options) = Options::parse(args) else {
        eprintln!(
            "Usage: --presentation-lab [--redraw-hz 30|60|120|240] [--validate | --measure [--dense] [--fixed] [--latest] [--separate]] (validation and measurement need profiling)"
        );
        return ExitCode::FAILURE;
    };
    let scene = match Scene::new(options.population) {
        Ok(scene) => scene,
        Err(error) => {
            eprintln!("Laboratory scene initialization failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    window.title = "Gamorama5000 Presentation Laboratory".into();
    window.width = 1190;
    window.height = 760;
    let presentation = PresentationConfig {
        visibility: FIT,
        camera: Camera2d::new([0.0; 2], 0.0, 1.0).unwrap(),
        background: dark(),
    };
    let rate = RedrawRate::new(options.hz).unwrap();
    #[cfg(feature = "profiling")]
    if options.mode != RunMode::Normal {
        return super::exit_with(validation::run(window, presentation, rate, options, scene));
    }
    super::exit_with(run_presented_with_redraw(
        window,
        presentation,
        rate,
        move |registry| Lab::new(options, scene, registry),
        Lab::update,
        |lab, _, frame| {
            let _ = lab.draw(frame);
        },
    ))
}
