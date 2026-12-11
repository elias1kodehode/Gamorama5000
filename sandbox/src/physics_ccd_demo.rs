use std::sync::Arc;
use std::time::Duration;

use gamorama5000_engine::physics::ccd::{CcdImpact2d, CcdStats};
use gamorama5000_engine::physics::runtime::FixedStepScheduler;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, Shape2d, StepConfig2d, Velocity2d,
};
use gamorama5000_engine::presentation::{DrawLayer2d, PresentationConfig};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextStyle};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, Transform2d, WindowConfig, run_presented,
};

const SIZE: [f64; 2] = [1160.0, 660.0];
const SCALE: f64 = 54.0;
const PANEL_Y: f32 = 151.0;
const FRAME_H: f32 = 351.0;
const RATES: [u32; 4] = [30, 60, 120, 240];

fn ink() -> Color {
    Color::rgba(0.018, 0.032, 0.054, 1.0)
}
fn panel() -> Color {
    Color::rgba(0.039, 0.068, 0.108, 1.0)
}
fn grid() -> Color {
    Color::rgba(0.08, 0.13, 0.20, 1.0)
}
fn pale() -> Color {
    Color::rgba(0.50, 0.63, 0.76, 1.0)
}
fn teal() -> Color {
    Color::rgba(0.24, 0.83, 0.75, 1.0)
}
fn gold() -> Color {
    Color::rgba(1.0, 0.63, 0.25, 1.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Wall,
    Peg,
    HeadOn,
    Moving,
    Rebounds,
    Stack,
    Graze,
    Box,
    Rotation,
}

const MODES: [(Key, Scene, &str); 9] = [
    (Key::Digit1, Scene::Wall, "Thin wall"),
    (Key::Digit2, Scene::Peg, "Small peg"),
    (Key::Digit3, Scene::HeadOn, "Head-on"),
    (Key::Digit4, Scene::Moving, "Moving target"),
    (Key::Digit5, Scene::Rebounds, "Rebounds"),
    (Key::Digit6, Scene::Stack, "Stack"),
    (Key::Digit7, Scene::Graze, "Graze"),
    (Key::Digit8, Scene::Box, "Boxes"),
    (Key::Digit9, Scene::Rotation, "Rotation"),
];

impl Scene {
    fn index(self) -> usize {
        MODES
            .iter()
            .position(|(_, scene, _)| *scene == self)
            .unwrap()
    }

    fn description(self) -> &'static str {
        match self {
            Self::Wall => "A disk can cross a thin wall during one fixed tick.",
            Self::Peg => "A disk meets a peg much smaller than its travel distance.",
            Self::HeadOn => "Both disks translate. Only the launch disk requests CCD.",
            Self::Moving => "The kinematic target moves toward the launch disk.",
            Self::Rebounds => "Each hit changes the remaining path between the walls.",
            Self::Stack => "The impact solve reaches the touching bodies below the first hit.",
            Self::Graze => "An oblique small-peg hit redirects the disk.",
            Self::Box => "A translating box meets a thin box face.",
            Self::Rotation => {
                "Rotating rectangle pairs use discrete response and report an exclusion."
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Settings {
    scene: Scene,
    rate: usize,
    speed: f64,
    size: f64,
    bounce: f64,
    enabled: bool,
}

impl Settings {
    fn new(scene: Scene) -> Self {
        let speed = match scene {
            Scene::HeadOn => 180.0,
            Scene::Rebounds => 360.0,
            Scene::Stack => 240.0,
            _ => 270.0,
        };
        Self {
            scene,
            rate: 1,
            speed,
            size: 1.0,
            bounce: if scene == Scene::Stack { 0.0 } else { 1.0 },
            enabled: true,
        }
    }
}

fn circle(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}
fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}
fn velocity(linear: [f64; 2], angular: f64) -> Velocity2d {
    Velocity2d { linear, angular }
}
fn dynamic(linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: velocity(linear, 0.0),
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}

struct Side {
    world: PhysicsWorld2d,
    probe: BodyId,
    trace: Vec<[f64; 2]>,
    impacts: Vec<CcdImpact2d>,
    stats: CcdStats,
    failed: bool,
}

impl Side {
    fn new(config: Settings, ccd: bool) -> Result<Self, PhysicsError> {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            frequency_hz: RATES[config.rate],
            gravity: [0.0; 2],
            velocity_iterations: if matches!(config.scene, Scene::Stack | Scene::Box) {
                16
            } else {
                8
            },
            ..StepConfig2d::default()
        })?;
        let mut add = |position, shape, mode| {
            let id = world.create_body(BodyDesc2d {
                pose: Pose2d {
                    position,
                    angle: 0.0,
                },
                mode,
            })?;
            let mut desc = ColliderDesc2d::new(shape);
            desc.material.friction = 0.0;
            desc.material.restitution = config.bounce;
            world.attach_collider(id, desc)?;
            Ok::<_, PhysicsError>(id)
        };
        let fixed = BodyMode2d::Static;
        let thickness = 0.06 * config.size;
        let peg = 0.11 * config.size;
        let start = match config.scene {
            Scene::Rebounds => [0.0; 2],
            Scene::Stack => [0.0, 2.5],
            Scene::Graze => [-2.4, (peg + 0.17) * 0.965],
            _ => [-2.4, 0.0],
        };
        let speed = if config.scene == Scene::Stack {
            [0.0, -config.speed]
        } else {
            [config.speed, 0.0]
        };
        let shape = if config.scene == Scene::Box {
            rect(0.23, 0.2)
        } else {
            circle(0.17)
        };
        let probe = add(start, shape, dynamic(speed))?;
        match config.scene {
            Scene::Wall | Scene::Box => {
                add([0.0; 2], rect(thickness, 1.8), fixed)?;
            }
            Scene::Peg | Scene::Graze => {
                add([0.0; 2], circle(peg), fixed)?;
            }
            Scene::HeadOn => {
                add([2.0, 0.0], circle(0.25), dynamic([-config.speed, 0.0]))?;
            }
            Scene::Moving => {
                add(
                    [0.9, 0.0],
                    rect(thickness, 1.8),
                    BodyMode2d::Kinematic {
                        velocity: velocity([-75.0, 0.0], 0.0),
                    },
                )?;
            }
            Scene::Rebounds => {
                for x in [-1.1, 1.1] {
                    add([x, 0.0], rect(thickness, 1.8), fixed)?;
                }
            }
            Scene::Stack => {
                add([0.0, -1.95], rect(2.5, 0.25), fixed)?;
                for i in 0..3 {
                    add(
                        [0.0, -1.4 + f64::from(i) * 0.6],
                        rect(0.52, 0.3),
                        dynamic([0.0; 2]),
                    )?;
                }
            }
            Scene::Rotation => {
                add(
                    [0.0; 2],
                    rect(thickness, 1.8),
                    BodyMode2d::Kinematic {
                        velocity: velocity([0.0; 2], 36.0),
                    },
                )?;
            }
        }
        if ccd {
            world.set_body_ccd(probe, true)?;
        }
        Ok(Self {
            world,
            probe,
            trace: vec![start],
            impacts: Vec::new(),
            stats: CcdStats::default(),
            failed: false,
        })
    }

    fn tick(&mut self) {
        if self.failed {
            return;
        }
        match self.world.step() {
            Ok(report) => {
                self.stats = report.ccd;
                self.impacts.clear();
                if let Some(batch) = self.world.ccd_impact_batches().last() {
                    self.impacts.extend_from_slice(batch.impacts);
                }
                for hit in &self.impacts {
                    if let Some(i) = hit.bodies.iter().position(|&body| body == self.probe) {
                        self.trace.push(hit.poses[i].position);
                    }
                }
                self.trace
                    .push(self.world.body(self.probe).unwrap().pose.position);
            }
            Err(error) => {
                self.failed = true;
                eprintln!("ccd-demo rejected {error}");
            }
        }
    }
}

struct Demo {
    settings: Settings,
    sides: [Side; 2],
    clock: FixedStepScheduler,
    playing: bool,
}

impl Demo {
    fn new(settings: Settings) -> Self {
        Self {
            settings,
            sides: [
                Side::new(settings, false).unwrap(),
                Side::new(settings, settings.enabled).unwrap(),
            ],
            clock: FixedStepScheduler::new(RATES[settings.rate], 4).unwrap(),
            playing: false,
        }
    }

    fn input(&mut self, input: &InputState, delta: Duration) {
        let key = |k| input.is_key_pressed(k);
        let mut settings = self.settings;
        let mut reset = key(Key::R);
        for (k, scene, _) in MODES {
            if key(k) {
                settings = Settings::new(scene);
                reset = true;
            }
        }
        let mut adjust = |positive, negative| {
            let value = i8::from(key(positive)) - i8::from(key(negative));
            reset |= value != 0;
            f64::from(value)
        };
        settings.speed =
            (settings.speed + 25.0 * adjust(Key::ArrowUp, Key::ArrowDown)).clamp(25.0, 900.0);
        settings.size = (settings.size + 0.2 * adjust(Key::D, Key::A)).clamp(0.2, 2.6);
        settings.bounce = (settings.bounce + 0.1 * adjust(Key::E, Key::Q)).clamp(0.0, 1.0);
        if key(Key::F) {
            settings.rate = (settings.rate + 1) % RATES.len();
            reset = true;
        }
        if key(Key::C) {
            settings.enabled = !settings.enabled;
            reset = true;
        }
        if reset {
            *self = Self::new(settings);
        }
        if key(Key::P) {
            self.playing = !self.playing;
        }
        self.clock.set_paused(!self.playing);
        let manual = key(Key::N) && !self.playing;
        let mut ticked = false;
        self.clock
            .execute(delta.div_f64(6.0), manual, || {
                if self.sides[1].world.completed_ticks() < 12 && !self.sides[1].failed {
                    for side in &mut self.sides {
                        side.tick();
                    }
                    ticked = true;
                }
                Ok::<(), ()>(())
            })
            .unwrap();
        if ticked {
            let [a, b] = &self.sides;
            let x = [a, b].map(|s| s.world.body(s.probe).unwrap().pose.position[0]);
            println!(
                "ccd-demo,{},hz={},speed={:.0},size={:.2},bounce={:.2},enabled={},tick={},impacts={},advances={},rotating={},x={:.5}/{:.5}",
                self.settings.scene.index() + 1,
                RATES[self.settings.rate],
                self.settings.speed,
                self.settings.size,
                self.settings.bounce,
                self.settings.enabled,
                b.world.completed_ticks(),
                b.stats.impacts,
                b.stats.advances,
                b.stats.rotating_candidates,
                x[0],
                x[1]
            );
        }
    }
}

struct Hud {
    fonts: Fonts,
    font: FontHandle,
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
        Self { fonts, font }
    }

    fn label(
        &mut self,
        draw: &mut DrawLayer2d<'_>,
        at: [f32; 2],
        size: f32,
        tint: Color,
        label: &str,
    ) {
        let text = self
            .fonts
            .layout(
                self.font,
                label,
                TextStyle {
                    size,
                    line_align: HorizontalAlign::Start,
                },
            )
            .unwrap();
        draw.draw_layout(&text, at, tint).unwrap();
    }

    fn draw(&mut self, demo: &Demo, mut draw: DrawLayer2d<'_>) {
        self.label(
            &mut draw,
            [24.0, 17.0],
            29.0,
            Color::WHITE,
            "Continuous collision detection",
        );
        let config = demo.settings;
        self.label(
            &mut draw,
            [690.0, 29.0],
            17.0,
            teal(),
            &format!(
                "{:.0} m/s   ·   {} Hz   ·   e {:.2}   ·   size {:.1}x",
                config.speed, RATES[config.rate], config.bounce, config.size
            ),
        );
        for (i, (_, scene, name)) in MODES.into_iter().enumerate() {
            let x = 24.0 + 124.0 * i as f32;
            let active = scene == config.scene;
            draw.fill_rectangle(x, 67.0, 119.0, 33.0, if active { teal() } else { panel() });
            self.label(
                &mut draw,
                [x + 7.0, 75.0],
                13.0,
                if active { ink() } else { pale() },
                &format!("{}  {name}", i + 1),
            );
        }
        self.label(
            &mut draw,
            [24.0, 113.0],
            16.0,
            pale(),
            config.scene.description(),
        );
        for (i, side) in demo.sides.iter().enumerate() {
            self.side(&mut draw, side, i, config.enabled);
        }
        self.label(
            &mut draw,
            [24.0, 600.0],
            15.0,
            pale(),
            "Up/Down speed   ·   F tick rate   ·   A/D obstacle size   ·   Q/E restitution",
        );
        self.label(
            &mut draw,
            [24.0, 625.0],
            15.0,
            pale(),
            "C toggle CCD on right   ·   P slow play/pause   ·   N single step   ·   R reset",
        );
    }

    fn side(&mut self, draw: &mut DrawLayer2d<'_>, side: &Side, i: usize, ccd: bool) {
        let x = [24.0, 590.0][i];
        let project = |[px, py]: [f64; 2]| {
            [
                x + 273.0 + (px * SCALE) as f32,
                PANEL_Y + FRAME_H * 0.5 + 32.0 - (py * SCALE) as f32,
            ]
        };
        let visible = |[px, py]: [f32; 2]| {
            (x + 8.0..x + 538.0).contains(&px)
                && (PANEL_Y + 41.0..PANEL_Y + FRAME_H - 6.0).contains(&py)
        };
        draw.fill_rectangle(x, PANEL_Y, 546.0, FRAME_H, panel());
        for t in -4..=4 {
            let [px, _] = project([f64::from(t), 0.0]);
            draw.draw_line(
                [px, PANEL_Y + 42.0],
                [px, PANEL_Y + FRAME_H - 10.0],
                1.0,
                grid(),
            );
        }
        for t in -2..=2 {
            let [_, py] = project([0.0, f64::from(t)]);
            draw.draw_line([x + 10.0, py], [x + 536.0, py], 1.0, grid());
        }
        let tint = if i == 0 { pale() } else { teal() };
        let label = if i == 0 {
            "Discrete"
        } else if ccd {
            "Continuous"
        } else {
            "CCD disabled"
        };
        self.label(draw, [x + 15.0, PANEL_Y + 11.0], 20.0, tint, label);
        for segment in side.trace.windows(2) {
            let [p, q] = [project(segment[0]), project(segment[1])];
            if visible(p) && visible(q) {
                draw.draw_line(p, q, 2.0, tint);
            }
        }
        for (id, body) in side.world.bodies() {
            let collider = side.world.collider(body.collider.unwrap()).unwrap().desc;
            let p = project(body.pose.position);
            if !visible(p) {
                continue;
            }
            let color = if id == side.probe {
                tint
            } else if body.kind == BodyKind::Static {
                pale()
            } else {
                gold()
            };
            draw.set_transform(
                Transform2d::new(p.map(f64::from), -body.pose.angle, SCALE).unwrap(),
            );
            match collider.shape {
                Shape2d::Circle { radius } => draw.fill_circle(0.0, 0.0, radius as f32, color),
                Shape2d::Box {
                    half_extents: [a, b],
                } => draw.fill_rectangle(
                    -a as f32,
                    -b as f32,
                    (2.0 * a) as f32,
                    (2.0 * b) as f32,
                    color,
                ),
            }
            draw.reset_transform();
        }
        for hit in &side.impacts {
            let normal = hit.manifold.normal;
            for point in hit.manifold.points() {
                let p = project(point.witness_a);
                if visible(p) {
                    draw.stroke_circle(p[0], p[1], 6.0, 2.0, gold());
                    draw.draw_line(
                        p,
                        [
                            p[0] + normal[0] as f32 * 24.0,
                            p[1] - normal[1] as f32 * 24.0,
                        ],
                        2.0,
                        gold(),
                    );
                }
            }
        }
        let state = side.world.body(side.probe).unwrap();
        self.label(
            draw,
            [x + 12.0, 514.0],
            15.0,
            Color::WHITE,
            &format!(
                "Tick {}   ·   {} impacts   ·   {} candidates",
                side.world.completed_ticks(),
                side.stats.impacts,
                side.stats.candidates
            ),
        );
        let labels = side
            .impacts
            .iter()
            .take(6)
            .map(|hit| format!("{:.3}", hit.fraction))
            .collect::<Vec<_>>()
            .join("  ");
        let line = if side.failed {
            "Tick rejected. Press R to reset.".into()
        } else if !labels.is_empty() {
            format!("Impact fractions   {labels}")
        } else if side.stats.rotating_candidates > 0 {
            format!(
                "{} rotating candidates excluded",
                side.stats.rotating_candidates
            )
        } else {
            format!(
                "vx {:.1} m/s   ·   vy {:.1} m/s",
                state.velocity.linear[0], state.velocity.linear[1]
            )
        };
        self.label(draw, [x + 12.0, 543.0], 15.0, gold(), &line);
    }
}

pub fn run(mut window: WindowConfig) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Continuous Collision Detection".into();
    let presentation = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut demo = Demo::new(Settings::new(Scene::Wall));
    let mut hud = Hud::new();
    run_presented(window, presentation, move |delta, input, frame| {
        demo.input(input, delta);
        hud.draw(&demo, frame.world());
    })
}
