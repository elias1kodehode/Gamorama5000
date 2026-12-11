//! Interactive views of the public transaction, sweep and sensor APIs.

use std::{f64::consts::TAU, sync::Arc, time::Duration};

use gamorama5000_engine::physics::query::{
    AngularSweepOutcome2d, AngularSweepResult2d, GeometryFilter2d, RotationalSweep2d,
};
use gamorama5000_engine::physics::runtime::FixedStepScheduler;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, BodyPatch2d, ClearancePolicy2d, ColliderDesc2d, ColliderId,
    ColliderPatch2d, MassProperties2d, PhysicsEdit2d, PhysicsWorld2d, PhysicsWorldSnapshot2d,
    Pose2d, SensorTransition2d, Shape2d, StepConfig2d, Velocity2d,
};
use gamorama5000_engine::presentation::{DrawLayer2d, PresentationConfig};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextStyle};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, Transform2d, WindowConfig, run_presented,
};

const SIZE: [f64; 2] = [1160.0, 660.0];
const SCALE: f64 = 90.0;
const CLEARANCE: ClearancePolicy2d = ClearancePolicy2d::Require {
    allow_touching: true,
    include_sensors: false,
    respect_filters: true,
};

fn ink() -> Color {
    Color::rgba(0.022, 0.032, 0.055, 1.0)
}
fn surface() -> Color {
    Color::rgba(0.050, 0.072, 0.109, 1.0)
}
fn pale() -> Color {
    Color::rgba(0.62, 0.73, 0.85, 1.0)
}
fn green() -> Color {
    Color::rgba(0.30, 0.89, 0.73, 1.0)
}
fn amber() -> Color {
    Color::rgba(1.0, 0.70, 0.38, 1.0)
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}
fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}
fn pose(position: [f64; 2], angle: f64) -> Pose2d {
    Pose2d { position, angle }
}
fn velocity(linear: [f64; 2], angular: f64) -> Velocity2d {
    Velocity2d { linear, angular }
}
fn dynamic(linear: [f64; 2], mass: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: velocity(linear, 0.0),
        mass: MassProperties2d {
            mass,
            bare_inertia: 1.0,
        },
    }
}
fn rotate(spin: f64) -> BodyMode2d {
    BodyMode2d::Kinematic {
        velocity: velocity([0.0; 2], spin),
    }
}
fn polar(r: f64, a: f64) -> [f64; 2] {
    [r * a.cos(), r * a.sin()]
}

fn add(
    w: &mut PhysicsWorld2d,
    position: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
    e: f64,
    sensor: bool,
) -> (BodyId, ColliderId) {
    let id = w
        .create_body(BodyDesc2d {
            pose: pose(position, 0.0),
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.material.restitution = e;
    desc.material.friction = 0.0;
    desc.sensor = sensor;
    let collider = w.attach_collider(id, desc).unwrap();
    if sensor {
        w.set_sensor_continuous(collider, true).unwrap();
    }
    (id, collider)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Edit,
    Sweep,
    Sensor,
}
const MODES: [(Key, Mode, &str); 3] = [
    (Key::Digit1, Mode::Edit, "Atomic transformation"),
    (Key::Digit2, Mode::Sweep, "Rotational clearance"),
    (Key::Digit3, Mode::Sensor, "Angular sensor gate"),
];

#[derive(Clone, Copy)]
enum Gate {
    Revolve,
    Multi,
    Observed,
    Persistent,
    Impact,
    Budget,
}

struct Lab {
    mode: Mode,
    gate: Gate,
    world: PhysicsWorld2d,
    main: BodyId,
    main_shape: ColliderId,
    other: BodyId,
    other_shape: ColliderId,
    snapshot: Option<PhysicsWorldSnapshot2d>,
    status: String,
    readings: [String; 3],
    sweep: RotationalSweep2d,
    query: Option<AngularSweepResult2d>,
    exclude: bool,
    events: Vec<(SensorTransition2d, f64)>,
    samples: usize,
    impacts: usize,
    gaps: usize,
    clock: FixedStepScheduler,
    playing: bool,
}

impl Lab {
    fn new(mode: Mode, gate: Gate) -> Self {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            gravity: [0.0; 2],
            velocity_iterations: 16,
            ..Default::default()
        })
        .unwrap();
        let fixed = BodyMode2d::Static;
        let [main, other] = match mode {
            Mode::Edit => {
                let obj = add(
                    &mut world,
                    [-1.2, 0.0],
                    disk(0.32),
                    dynamic([0.0; 2], 1.0),
                    0.25,
                    false,
                );
                let companion = add(
                    &mut world,
                    [-2.5, 0.82],
                    rect(0.32, 0.22),
                    dynamic([0.0; 2], 2.0),
                    0.38,
                    false,
                );
                add(&mut world, [0.0, 0.0], rect(0.09, 1.2), fixed, 0.25, false);
                [obj, companion]
            }
            Mode::Sweep => {
                let target = add(&mut world, polar(1.23, 0.8), disk(0.09), fixed, 1.0, false);
                let box_target = add(
                    &mut world,
                    [-0.55, -1.15],
                    rect(0.12, 0.19),
                    fixed,
                    1.0,
                    false,
                );
                [target, box_target]
            }
            Mode::Sensor => {
                if matches!(gate, Gate::Impact) {
                    let shot = add(
                        &mut world,
                        [-2.0, 0.3],
                        disk(0.25),
                        dynamic([240.0, 0.0], 1.0),
                        0.5,
                        false,
                    );
                    let rotor = add(
                        &mut world,
                        [0.0; 2],
                        rect(0.4, 0.6),
                        dynamic([0.0; 2], 2.0),
                        0.5,
                        false,
                    );
                    add(&mut world, [0.8, 0.60], disk(0.07), fixed, 0.5, true);
                    world.set_body_ccd(shot.0, true).unwrap();
                    [rotor, shot]
                } else {
                    let turn = if matches!(gate, Gate::Multi) {
                        3.0 * TAU
                    } else {
                        TAU
                    };
                    let observed = matches!(gate, Gate::Observed);
                    let rotor = add(
                        &mut world,
                        [0.0; 2],
                        rect(1.8, 0.035),
                        rotate(turn * 60.0),
                        1.0,
                        !observed,
                    );
                    let at = if matches!(gate, Gate::Persistent) {
                        [0.0; 2]
                    } else {
                        polar(1.25, 0.8)
                    };
                    let target = add(&mut world, at, disk(0.09), fixed, 1.0, observed);
                    if matches!(gate, Gate::Budget) {
                        let mut config = world.continuous_sensor_config();
                        config.max_angular_samples_per_tick = 1;
                        world.set_continuous_sensor_config(config).unwrap();
                    }
                    [rotor, target]
                }
            }
        };
        let mut lab = Self {
            mode,
            gate,
            world,
            main: main.0,
            main_shape: main.1,
            other: other.0,
            other_shape: other.1,
            snapshot: None,
            status: "Ready".into(),
            readings: std::array::from_fn(|_| String::new()),
            sweep: RotationalSweep2d::new(Pose2d::default(), rect(1.8, 0.035), [0.0; 2], TAU),
            query: None,
            exclude: false,
            events: Vec::new(),
            samples: 0,
            impacts: 0,
            gaps: 0,
            clock: FixedStepScheduler::new(60, 4).unwrap(),
            playing: false,
        };
        if mode == Mode::Edit {
            lab.readings[0] = lab.state_line();
            lab.readings[2] = lab.readings[0].clone();
        }
        if mode == Mode::Sweep {
            lab.query();
        }
        lab
    }

    fn state_line(&self) -> String {
        let body = self.world.body(self.main).unwrap();
        let desc = self.world.collider(self.main_shape).unwrap().desc;
        let Shape2d::Circle { radius } = desc.shape else {
            unreachable!()
        };
        format!(
            "r {:.2} m   ·   mass {:.2} kg   ·   inertia {:.3}   ·   e {:.2}   ·   friction {:.2}",
            radius,
            body.mass.unwrap().mass,
            body.inertia,
            desc.material.restitution,
            desc.material.friction
        )
    }

    fn apply(&mut self, radius: f64, multi: bool) {
        self.readings[0] = self.state_line();
        self.readings[1] = format!(
            "r {radius:.2} m   ·   mass 3.20 kg   ·   inertia {:.3}   ·   e 0.80   ·   friction 0.45",
            1.6 * radius * radius
        );
        let mut p = BodyPatch2d::default();
        p.mass = Some(MassProperties2d {
            mass: 3.2,
            bare_inertia: 1.0,
        });
        let mut q = ColliderPatch2d::default();
        let mut desc = self.world.collider(self.main_shape).unwrap().desc;
        desc.shape = disk(radius);
        desc.material.restitution = 0.8;
        desc.material.friction = 0.45;
        q.desc = Some(desc);
        let mut edits = vec![
            PhysicsEdit2d::Body(self.main, p),
            PhysicsEdit2d::Collider(self.main_shape, q),
        ];
        if multi {
            let mut p = BodyPatch2d::default();
            p.pose = Some(pose([-2.4, -0.9], 0.4));
            edits.push(PhysicsEdit2d::Body(self.other, p));
        }
        let result = self.world.apply_edits(&edits, CLEARANCE);
        self.readings[2] = self.state_line();
        let action = match result {
            Ok(report) => {
                self.status = format!(
                    "Committed {} body and {} collider changes. The original handles still resolve.",
                    report.changed_bodies, report.changed_colliders
                );
                "commit"
            }
            Err(_) => {
                self.status =
                    "Clearance blocked the proposed growth. The world kept its prior state.".into();
                "blocked"
            }
        };
        println!(
            "angular-lab,mode=edit,action={action},radius={radius:.2},before={:?},after={:?}",
            self.readings[0], self.readings[2]
        );
    }

    fn query(&mut self) {
        let filter = GeometryFilter2d {
            exclude_collider: self.exclude.then_some(self.main_shape),
            ..Default::default()
        };
        let result = self
            .world
            .query_rotational_sweep(self.sweep, filter)
            .unwrap();
        let (status, fraction) = match result.outcome {
            AngularSweepOutcome2d::Clear => ("clear", None),
            AngularSweepOutcome2d::Impact(h) => ("impact", Some(h.fraction)),
            AngularSweepOutcome2d::InitialOverlap(h) => ("initial", Some(h.fraction)),
            _ => ("inconclusive", None),
        };
        self.status = match result.outcome {
            AngularSweepOutcome2d::Inconclusive {
                earliest_possible_fraction,
                issue,
                ..
            } => {
                format!("Inconclusive at fraction {earliest_possible_fraction:.6}   ·   {issue:?}")
            }
            _ => format!(
                "{}   ·   {} candidates   ·   {} angular samples",
                match status {
                    "clear" => "Clear sweep",
                    "impact" => "Confirmed closest impact",
                    _ => "Initially overlapping",
                },
                result.stats.narrow_tests,
                result.angular_samples
            ),
        };
        println!(
            "angular-lab,mode=sweep,action={status},fraction={},samples={},excluded={}",
            fraction.unwrap_or(-1.0),
            result.angular_samples,
            self.exclude
        );
        self.query = Some(result);
    }

    fn tick(&mut self) {
        match self.world.step() {
            Ok(report) => {
                self.samples = report.sensors.angular_samples;
                self.gaps = report.sensors.inconclusive_angular_pairs;
                self.impacts = report.ccd.impacts;
                self.events = self
                    .world
                    .sensor_observation_batches()
                    .last()
                    .into_iter()
                    .flat_map(|b| b.observations)
                    .map(|e| (e.transition, e.fraction))
                    .collect();
                self.status = format!(
                    "Tick {}   ·   {} transitions   ·   {} active pairs",
                    report.tick,
                    self.events.len(),
                    report.sensors.active_pairs
                );
                println!(
                    "angular-lab,mode=sensor,action=step,tick={},events={},samples={},gaps={},impacts={}",
                    report.tick,
                    self.events.len(),
                    self.samples,
                    self.gaps,
                    self.impacts
                );
                println!("angular-lab-events,{:?}", self.events);
            }
            Err(error) => {
                self.status = error.to_string();
                self.playing = false;
            }
        }
    }

    fn actions(&mut self, input: &InputState, delta: Duration) {
        let key = |k| input.is_key_pressed(k);
        for &(k, mode, _) in &MODES {
            if key(k) {
                *self = Self::new(mode, Gate::Revolve);
            }
        }
        if key(Key::R) {
            *self = Self::new(self.mode, self.gate);
        }
        match self.mode {
            Mode::Edit => {
                if key(Key::A) {
                    self.apply(0.68, false);
                }
                if key(Key::X) {
                    self.apply(1.50, false);
                }
                if key(Key::M) {
                    self.apply(0.56, true);
                }
                if key(Key::C) {
                    self.snapshot = Some(self.world.capture_snapshot().unwrap());
                    self.status = "Captured the current world".into();
                    println!("angular-lab,mode=edit,action=capture");
                }
                if key(Key::T)
                    && let Some(snapshot) = &self.snapshot
                {
                    let handles = self.world.restore_snapshot(snapshot).unwrap();
                    [self.main, self.other] =
                        [self.main, self.other].map(|id| handles.body(id).unwrap());
                    [self.main_shape, self.other_shape] =
                        [self.main_shape, self.other_shape].map(|id| handles.collider(id).unwrap());
                    self.readings[2] = self.state_line();
                    self.status = "Restored the image and mapped its handles".into();
                    println!(
                        "angular-lab,mode=edit,action=restore,after={:?}",
                        self.readings[2]
                    );
                    self.snapshot = None;
                }
            }
            Mode::Sweep => {
                let mut changed = false;
                for (k, turn, angle) in
                    [(Key::H, TAU, 0.0), (Key::G, 0.03, 0.0), (Key::O, TAU, 0.8)]
                {
                    if key(k) {
                        self.sweep.rotation = turn;
                        self.sweep.pose.angle = angle;
                        self.sweep.max_angular_samples = 262_144;
                        self.sweep.translation = [0.0; 2];
                        self.exclude = false;
                        changed = true;
                    }
                }
                if key(Key::U) {
                    self.sweep.max_angular_samples = 2;
                    changed = true;
                }
                if key(Key::F) {
                    self.exclude = !self.exclude;
                    changed = true;
                }
                let turn = f64::from(i8::from(key(Key::E)) - i8::from(key(Key::Q)));
                let shift =
                    f64::from(i8::from(key(Key::ArrowRight)) - i8::from(key(Key::ArrowLeft)));
                self.sweep.rotation =
                    (self.sweep.rotation + 0.25 * turn).clamp(-4.0 * TAU, 4.0 * TAU);
                self.sweep.translation[0] =
                    (self.sweep.translation[0] + 0.25 * shift).clamp(-1.5, 1.5);
                if changed || turn != 0.0 || shift != 0.0 {
                    self.query();
                }
            }
            Mode::Sensor => {
                for (k, gate) in [
                    (Key::V, Gate::Revolve),
                    (Key::M, Gate::Multi),
                    (Key::O, Gate::Observed),
                    (Key::K, Gate::Persistent),
                    (Key::B, Gate::Impact),
                    (Key::U, Gate::Budget),
                ] {
                    if key(k) {
                        *self = Self::new(Mode::Sensor, gate);
                        println!(
                            "angular-lab,mode=sensor,action=select,preset={gate}",
                            gate = gate as u8
                        );
                    }
                }
                if key(Key::P) {
                    self.playing = !self.playing;
                }
                self.clock.set_paused(!self.playing);
                let mut n = 0;
                self.clock
                    .execute(delta.div_f64(6.0), key(Key::N) && !self.playing, || {
                        n += 1;
                        Ok::<(), ()>(())
                    })
                    .unwrap();
                for _ in 0..n {
                    self.tick();
                }
            }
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
    fn text(
        &mut self,
        draw: &mut DrawLayer2d<'_>,
        at: [f32; 2],
        size: f32,
        color: Color,
        text: &str,
    ) {
        let text = self
            .fonts
            .layout(
                self.font,
                text,
                TextStyle {
                    size,
                    line_align: HorizontalAlign::Start,
                },
            )
            .unwrap();
        draw.draw_layout(&text, at, color).unwrap();
    }
    fn render(&mut self, lab: &Lab, mut draw: DrawLayer2d<'_>) {
        self.text(
            &mut draw,
            [24.0, 17.0],
            29.0,
            Color::WHITE,
            "Physics editing and angular motion",
        );
        for (i, &(_, mode, label)) in MODES.iter().enumerate() {
            let x = 24.0 + 370.0 * i as f32;
            let current = mode == lab.mode;
            draw.fill_rectangle(
                x,
                66.0,
                358.0,
                36.0,
                if current { green() } else { surface() },
            );
            self.text(
                &mut draw,
                [x + 12.0, 75.0],
                15.0,
                if current { ink() } else { pale() },
                &format!("{}  {label}", i + 1),
            );
        }
        draw.fill_rectangle(24.0, 122.0, 1112.0, 361.0, surface());
        for y in -1..=1 {
            let [_, py] = project([0.0, f64::from(y)]);
            draw.draw_line(
                [36.0, py],
                [1124.0, py],
                1.0,
                Color::rgba(0.12, 0.16, 0.23, 1.0),
            );
        }
        for (id, body) in lab.world.bodies() {
            let desc = lab.world.collider(body.collider.unwrap()).unwrap().desc;
            let tint = if desc.sensor || id == lab.main {
                green()
            } else {
                pale()
            };
            shape(&mut draw, desc.shape, body.pose, tint, desc.sensor);
        }
        if let Some(query) = lab.query {
            let [a, b] = [project(query.bounds.min), project(query.bounds.max)];
            draw.stroke_rectangle(a[0], b[1], b[0] - a[0], a[1] - b[1], 1.0, pale());
            shape(&mut draw, lab.sweep.shape, lab.sweep.pose, pale(), true);
            if let AngularSweepOutcome2d::Impact(hit) | AngularSweepOutcome2d::InitialOverlap(hit) =
                query.outcome
            {
                shape(&mut draw, lab.sweep.shape, hit.pose, amber(), true);
                if let Some(w) = hit.witnesses.into_iter().flatten().next() {
                    let p = project(w);
                    draw.stroke_circle(p[0], p[1], 6.0, 2.0, amber());
                    if let Some(n) = hit.normal {
                        let q = project([w[0] + 0.34 * n[0], w[1] + 0.34 * n[1]]);
                        draw.draw_line(p, q, 2.0, amber());
                    }
                }
                self.text(
                    &mut draw,
                    [39.0, 142.0],
                    15.0,
                    amber(),
                    &format!(
                        "Impact fraction {:.8}   ·   Orientation {:.5} rad",
                        hit.fraction, hit.pose.angle
                    ),
                );
            }
            self.text(
                &mut draw,
                [825.0, 142.0],
                14.0,
                pale(),
                &format!(
                    "Turn {:.2} rad   ·   Travel {:.2} m",
                    lab.sweep.rotation, lab.sweep.translation[0]
                ),
            );
        }
        if lab.mode == Mode::Edit {
            for (i, label) in ["Before", "Proposed", "Committed"].iter().enumerate() {
                self.text(
                    &mut draw,
                    [40.0, 137.0 + i as f32 * 27.0],
                    15.0,
                    if i == 2 { green() } else { pale() },
                    &format!("{label}   {}", lab.readings[i]),
                );
            }
        }
        if lab.mode == Mode::Sensor {
            self.text(
                &mut draw,
                [40.0, 141.0],
                15.0,
                pale(),
                &format!(
                    "{} angular samples   ·   {} coverage gaps   ·   {} physical impacts",
                    lab.samples, lab.gaps, lab.impacts
                ),
            );
            for (i, (transition, fraction)) in lab.events.iter().take(12).enumerate() {
                let label = match transition {
                    SensorTransition2d::Enter => "Enter",
                    SensorTransition2d::Exit => "Exit",
                    SensorTransition2d::CoverageLost => "Coverage lost",
                };
                let x = 40.0 + 181.0 * (i / 4) as f32;
                self.text(
                    &mut draw,
                    [x, 180.0 + 20.0 * (i % 4) as f32],
                    13.0,
                    amber(),
                    &format!("{}  {label}   {fraction:.6}", i + 1),
                );
            }
        }
        self.text(&mut draw, [24.0, 509.0], 16.0, Color::WHITE, &lab.status);
        let controls = match lab.mode {
            Mode::Edit => [
                "A apply clear recipe   ·   X try blocked growth   ·   M edit two bodies",
                "C capture   ·   T restore snapshot   ·   R reset",
            ],
            Mode::Sweep => [
                "H full turn   ·   G clear   ·   O initial overlap   ·   U sample limit   ·   F filter target",
                "Q/E turn   ·   Left/Right translation   ·   R reset",
            ],
            Mode::Sensor => [
                "V rotating sensor   ·   O rotating body   ·   M multiple turns   ·   K persistent",
                "B impact-generated spin   ·   U coverage limit   ·   N step   ·   P play/pause   ·   R reset",
            ],
        };
        self.text(&mut draw, [24.0, 570.0], 15.0, pale(), controls[0]);
        self.text(&mut draw, [24.0, 601.0], 15.0, pale(), controls[1]);
    }
}

fn project([x, y]: [f64; 2]) -> [f32; 2] {
    [580.0 + (x * SCALE) as f32, 314.0 - (y * SCALE) as f32]
}
fn shape(draw: &mut DrawLayer2d<'_>, shape: Shape2d, pose: Pose2d, color: Color, outline: bool) {
    draw.set_transform(
        Transform2d::new(project(pose.position).map(f64::from), -pose.angle, SCALE).unwrap(),
    );
    match (shape, outline) {
        (Shape2d::Circle { radius }, true) => {
            draw.stroke_circle(0.0, 0.0, radius as f32, 0.024, color)
        }
        (Shape2d::Circle { radius }, false) => draw.fill_circle(0.0, 0.0, radius as f32, color),
        (
            Shape2d::Box {
                half_extents: [a, b],
            },
            true,
        ) => draw.stroke_rectangle(
            -a as f32,
            -b as f32,
            (2.0 * a) as f32,
            (2.0 * b) as f32,
            0.018,
            color,
        ),
        (
            Shape2d::Box {
                half_extents: [a, b],
            },
            false,
        ) => draw.fill_rectangle(
            -a as f32,
            -b as f32,
            (2.0 * a) as f32,
            (2.0 * b) as f32,
            color,
        ),
    }
    draw.reset_transform();
}

pub fn run(mut window: WindowConfig) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Physics editing and angular motion".into();
    let settings = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut lab = Lab::new(Mode::Edit, Gate::Revolve);
    let mut hud = Hud::new();
    run_presented(window, settings, move |dt, input, frame| {
        lab.actions(input, dt);
        hud.render(&lab, frame.world());
    })
}
