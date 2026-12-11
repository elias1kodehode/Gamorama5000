use std::sync::Arc;

use gamorama5000_engine::physics::runtime::FixedStepScheduler;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError, PhysicsWorld2d,
    Pose2d, RestitutionCombine2d, Shape2d, StepConfig2d, Velocity2d,
};
use gamorama5000_engine::presentation::{DrawLayer2d, PresentationConfig};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextStyle};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, Transform2d, WindowConfig, run_presented,
};

const SIZE: [f64; 2] = [1160.0, 660.0];
fn bg() -> Color {
    Color::rgba(0.025, 0.04, 0.065, 1.0)
}
fn panel() -> Color {
    Color::rgba(0.046, 0.075, 0.115, 1.0)
}
fn grid() -> Color {
    Color::rgba(0.10, 0.16, 0.23, 1.0)
}
fn pale() -> Color {
    Color::rgba(0.55, 0.67, 0.78, 1.0)
}
fn teal() -> Color {
    Color::rgba(0.31, 0.88, 0.77, 1.0)
}
fn gold() -> Color {
    Color::rgba(1.0, 0.69, 0.30, 1.0)
}
const PEGS: [f64; 4] = [0.0, 0.4, 0.86, 1.0];
const SPEED: f64 = 4.0;
const START_Y: f64 = 2.8;
const BALL_RADIUS: f64 = 0.29;
const PEG_RADIUS: f64 = 0.48;
const BOX_HALF: [f64; 2] = [0.43, 0.33];
const BOUNCE_TICKS: u64 = 58;
const IMPULSE_TICKS: u64 = 40;
const POLICIES: [(RestitutionCombine2d, &str, &str); 4] = [
    (RestitutionCombine2d::Maximum, "Maximum", "max(a, b)"),
    (RestitutionCombine2d::Minimum, "Minimum", "min(a, b)"),
    (RestitutionCombine2d::Average, "Average", "(a + b) / 2"),
    (RestitutionCombine2d::Multiply, "Multiply", "a * b"),
];
const IMPULSE: [f64; 2] = [2.0, 0.0];
const LEVER_Y: f64 = -0.30;
const ANGULAR_IMPULSE: f64 = 0.6;

fn world() -> Result<PhysicsWorld2d, PhysicsError> {
    PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        ..StepConfig2d::default()
    })
}

fn dynamic(mass: f64, linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass,
            bare_inertia: 1.0,
        },
    }
}

fn spawn(
    world: &mut PhysicsWorld2d,
    position: [f64; 2],
    mode: BodyMode2d,
    shape: Shape2d,
    restitution: f64,
) -> Result<BodyId, PhysicsError> {
    let id = world.create_body(BodyDesc2d {
        pose: Pose2d {
            position,
            angle: 0.0,
        },
        mode,
    })?;
    let mut desc = ColliderDesc2d::new(shape);
    desc.material.friction = 0.0;
    desc.material.restitution = restitution;
    world.attach_collider(id, desc)?;
    Ok(id)
}

struct Lane {
    world: PhysicsWorld2d,
    marble: BodyId,
    rebound: Option<f64>,
}

impl Lane {
    fn new(
        rule: RestitutionCombine2d,
        marble: f64,
        peg: f64,
        running: bool,
    ) -> Result<Self, PhysicsError> {
        let mut world = world()?;
        world.set_restitution_combine(rule);
        spawn(
            &mut world,
            [0.0; 2],
            BodyMode2d::Static,
            Shape2d::Circle { radius: PEG_RADIUS },
            peg,
        )?;
        let marble = spawn(
            &mut world,
            [0.0, START_Y],
            dynamic(1.0, [0.0, if running { -SPEED } else { 0.0 }]),
            Shape2d::Circle {
                radius: BALL_RADIUS,
            },
            marble,
        )?;
        Ok(Self {
            world,
            marble,
            rebound: None,
        })
    }

    fn step(&mut self) -> Result<(), PhysicsError> {
        let report = self.world.step()?;
        if self.rebound.is_none() && report.detected.physical_manifolds > 0 {
            let v = self.world.body(self.marble)?.velocity.linear[1];
            self.rebound = Some(if v == 0.0 { 0.0 } else { v });
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Shot {
    Center,
    Offset,
    Angular,
}

impl Shot {
    fn label(self) -> &'static str {
        match self {
            Self::Center => "Center shot · J = 2 N·s right through the center",
            Self::Offset => "Offset shot · J = 2 N·s right, 0.30 m below the center",
            Self::Angular => "Angular shot · L = +0.60 N·m·s counterclockwise",
        }
    }
}

struct Impulses {
    world: PhysicsWorld2d,
    ids: [BodyId; 2],
    shot: Option<Shot>,
}

impl Impulses {
    fn new(shot: Option<Shot>) -> Result<Self, PhysicsError> {
        let mut world = world()?;
        let make = |world: &mut PhysicsWorld2d, i, mass| {
            spawn(
                world,
                [i, 0.0],
                dynamic(mass, [0.0; 2]),
                Shape2d::Box {
                    half_extents: BOX_HALF,
                },
                0.0,
            )
        };
        let ids = [make(&mut world, 0.0, 1.0)?, make(&mut world, 6.0, 3.0)?];
        if let Some(shot) = shot {
            for id in ids {
                match shot {
                    Shot::Center => world.apply_impulse(id, IMPULSE)?,
                    Shot::Offset => {
                        let [x, y] = world.body(id)?.pose.position;
                        world.apply_impulse_at_point(id, IMPULSE, [x, y + LEVER_Y])?;
                    }
                    Shot::Angular => world.apply_angular_impulse(id, ANGULAR_IMPULSE)?,
                }
            }
        }
        Ok(Self { world, ids, shot })
    }
}

struct Demo {
    lanes: Vec<Lane>,
    running: bool,
    marble: f64,
    peg: f64,
    impulses: Impulses,
    error: Option<String>,
}

impl Demo {
    fn new() -> Result<Self, PhysicsError> {
        let marble = 0.86;
        let peg = 0.4;
        Ok(Self {
            lanes: Self::lanes(marble, peg, false)?,
            running: false,
            marble,
            peg,
            impulses: Impulses::new(None)?,
            error: None,
        })
    }

    fn lanes(marble: f64, peg: f64, running: bool) -> Result<Vec<Lane>, PhysicsError> {
        POLICIES
            .into_iter()
            .map(|(rule, _, _)| Lane::new(rule, marble, peg, running))
            .collect()
    }

    fn controls(&mut self, input: &InputState) -> Result<(), PhysicsError> {
        let pressed = |key| input.is_key_pressed(key);
        if pressed(Key::R) {
            *self = Self::new()?;
            println!("materials reset");
        }
        let adjustment =
            |up, down| 0.05 * f64::from(i8::from(pressed(up)) - i8::from(pressed(down)));
        let marble = (self.marble + adjustment(Key::ArrowUp, Key::ArrowDown)).clamp(0.0, 1.0);
        let peg = [Key::Digit1, Key::Digit2, Key::Digit3, Key::Digit4]
            .into_iter()
            .zip(PEGS)
            .find_map(|(key, coefficient)| pressed(key).then_some(coefficient))
            .unwrap_or_else(|| {
                (self.peg + adjustment(Key::ArrowRight, Key::ArrowLeft)).clamp(0.0, 1.0)
            });
        let launch = pressed(Key::Space);
        if launch || marble != self.marble || peg != self.peg {
            self.lanes = Self::lanes(marble, peg, launch)?;
            self.marble = marble;
            self.peg = peg;
            self.running = launch;
        }
        for (key, shot) in [
            (Key::C, Shot::Center),
            (Key::O, Shot::Offset),
            (Key::T, Shot::Angular),
        ] {
            if pressed(key) {
                self.impulses = Impulses::new(Some(shot))?;
            }
        }
        Ok(())
    }

    fn step(&mut self) -> Result<(), PhysicsError> {
        if self.running {
            for lane in &mut self.lanes {
                lane.step()?;
            }
            if self.lanes[0].world.completed_ticks() == BOUNCE_TICKS {
                self.running = false;
                let rebounds = self
                    .lanes
                    .iter()
                    .map(|lane| lane.rebound.unwrap_or_default())
                    .collect::<Vec<_>>();
                println!(
                    "materials bounce {:.2} {:.2} {rebounds:?}",
                    self.marble, self.peg
                );
            }
        }
        if let Some(shot) = self.impulses.shot
            && self.impulses.world.completed_ticks() < IMPULSE_TICKS
        {
            self.impulses.world.step()?;
            if self.impulses.world.completed_ticks() == IMPULSE_TICKS {
                let [a, b] = self.impulses.ids.map(|id| {
                    self.impulses
                        .world
                        .body(id)
                        .expect("live shot body")
                        .velocity
                });
                println!(
                    "materials shot {} {} {} {} {}",
                    shot.label().split_whitespace().next().unwrap(),
                    a.linear[0],
                    a.angular,
                    b.linear[0],
                    b.angular
                );
            }
        }
        Ok(())
    }
}

struct Labels {
    fonts: Fonts,
    font: FontHandle,
}

impl Labels {
    fn new() -> Self {
        let mut fonts = Fonts::new();
        let font = fonts
            .register(
                Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .expect("sandbox font");
        Self { fonts, font }
    }

    fn text(
        &mut self,
        draw: &mut DrawLayer2d<'_>,
        pos: [f32; 2],
        size: f32,
        color: Color,
        text: &str,
    ) {
        let layout = self
            .fonts
            .layout(
                self.font,
                text,
                TextStyle {
                    size,
                    line_align: HorizontalAlign::Start,
                },
            )
            .expect("sandbox text layout");
        draw.draw_layout(&layout, pos, color)
            .expect("sandbox text budget");
    }

    fn draw(&mut self, demo: &Demo, mut draw: DrawLayer2d<'_>) {
        self.text(
            &mut draw,
            [32.0, 17.0],
            30.0,
            Color::WHITE,
            "Material restitution",
        );
        self.text(
            &mut draw,
            [32.0, 59.0],
            17.0,
            teal(),
            &format!(
                "Marble a = {:.2}     Peg b = {:.2}     Incoming speed 4.00 m/s",
                demo.marble, demo.peg
            ),
        );
        self.text(
            &mut draw,
            [32.0, 85.0],
            15.0,
            pale(),
            "Space launch   ·   Up/Down marble   ·   Left/Right peg   ·   1-4 peg presets (0, 0.4, 0.86, 1)",
        );
        for (i, (lane, (_, name, formula))) in demo.lanes.iter().zip(POLICIES).enumerate() {
            let x = 32.0 + i as f32 * 278.0;
            draw.fill_rectangle(x, 118.0, 262.0, 264.0, panel());
            self.text(&mut draw, [x + 16.0, 128.0], 20.0, Color::WHITE, name);
            self.text(&mut draw, [x + 16.0, 156.0], 15.0, pale(), formula);
            let cx = x + 131.0;
            for y in [205.0, 240.0, 275.0, 310.0] {
                draw.draw_line([x + 22.0, y], [x + 240.0, y], 1.0, grid());
            }
            let height = lane
                .world
                .body(lane.marble)
                .expect("live marble")
                .pose
                .position[1];
            draw.stroke_circle(
                cx,
                310.0 - START_Y as f32 * 35.0,
                BALL_RADIUS as f32 * 35.0,
                1.0,
                pale(),
            );
            draw.fill_circle(cx, 310.0, PEG_RADIUS as f32 * 35.0, gold());
            draw.fill_circle(
                cx,
                310.0 - height as f32 * 35.0,
                BALL_RADIUS as f32 * 35.0,
                teal(),
            );
            let readout = lane.rebound.map_or_else(
                || {
                    if demo.running {
                        "Awaiting contact".into()
                    } else {
                        "Ready to launch".into()
                    }
                },
                |v| format!("Outgoing  {v:.2} m/s"),
            );
            self.text(&mut draw, [x + 16.0, 344.0], 17.0, teal(), &readout);
        }
        self.text(
            &mut draw,
            [32.0, 399.0],
            25.0,
            Color::WHITE,
            "Impulse response",
        );
        self.text(
            &mut draw,
            [32.0, 436.0],
            15.0,
            pale(),
            "C center   ·   O off-center   ·   T angular   ·   R reset",
        );
        if let Some(shot) = demo.impulses.shot {
            self.text(&mut draw, [450.0, 435.0], 16.0, teal(), shot.label());
        }
        for (i, id) in demo.impulses.ids.into_iter().enumerate() {
            let x = 32.0 + 556.0 * i as f32;
            let body = demo.impulses.world.body(id).expect("live shot body");
            let mass = body.mass.expect("dynamic shot body").mass;
            draw.fill_rectangle(x, 470.0, 540.0, 156.0, panel());
            self.text(
                &mut draw,
                [x + 16.0, 480.0],
                18.0,
                Color::WHITE,
                &format!("{mass:.0} kg  ·  I {:.3} kg m^2", body.inertia),
            );
            let origin = x + 112.0;
            draw.draw_line([origin, 552.0], [x + 490.0, 552.0], 1.0, grid());
            draw.stroke_rectangle(origin - 21.5, 535.5, 43.0, 33.0, 1.0, pale());
            let offset = (body.pose.position[0] - i as f64 * 6.0) as f32 * 145.0;
            let tint = [teal(), gold()][i];
            draw.set_transform(
                Transform2d::new([f64::from(origin + offset), 552.0], -body.pose.angle, 1.0)
                    .unwrap(),
            );
            draw.fill_rectangle(-21.5, -16.5, 43.0, 33.0, tint);
            draw.draw_line([0.0, 0.0], [17.0, 0.0], 2.5, bg());
            draw.fill_circle(0.0, 0.0, 3.0, bg());
            draw.reset_transform();
            let v = body.velocity;
            self.text(
                &mut draw,
                [x + 16.0, 596.0],
                17.0,
                tint,
                &format!("vx {:.2} m/s     spin {:.2} rad/s", v.linear[0], v.angular),
            );
        }
        if let Some(error) = &demo.error {
            self.text(&mut draw, [32.0, 633.0], 15.0, gold(), error);
        }
    }
}

pub fn run(mut window: WindowConfig) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Materials and Impulses".into();
    let presentation = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: bg(),
    };
    let mut demo = Demo::new().expect("valid demo fixtures");
    let mut labels = Labels::new();
    let mut clock = FixedStepScheduler::default();
    run_presented(window, presentation, move |elapsed, input, frame| {
        let result = demo.controls(input);
        if let Err(error) = result {
            demo.error = Some(error.to_string());
        }
        if demo.error.is_none() {
            let (_, error) = clock
                .execute(elapsed, false, || demo.step())
                .expect("bounded frame time");
            demo.error = error.map(|e| e.to_string());
        }
        labels.draw(&demo, frame.world());
    })
}
