//! Native comparison of sensor observations and isolated physics branches.

use std::sync::Arc;
use std::time::Duration;

use gamorama5000_engine::physics::runtime::FixedStepScheduler;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError, PhysicsWorld2d,
    PhysicsWorldSnapshot2d, Pose2d, SensorObservation2d, SensorTransition2d, Shape2d, StepConfig2d,
    Velocity2d,
};
use gamorama5000_engine::presentation::{DrawLayer2d, PresentationConfig};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextStyle};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, Transform2d, WindowConfig, run_presented,
};

const SIZE: [f64; 2] = [1160.0, 650.0];
const SCALE: f64 = 63.0;
const MODES: [(Key, &str); 6] = [
    (Key::Digit1, "Pass-through"),
    (Key::Digit2, "Persistence"),
    (Key::Digit3, "Moving sensor"),
    (Key::Digit4, "Multiple"),
    (Key::Digit5, "Rebound"),
    (Key::Digit6, "World snapshot"),
];
const NOTES: [&str; 6] = [
    "The disk crosses the gate completely during one physics tick.",
    "Both worlds advance the same disk. The right gate reports one initial overlap.",
    "Relative translation accounts for a sensor and disk moving toward each other.",
    "Two gates report their own entry and exit fractions.",
    "The disk crosses the same gate twice after a physical CCD rebound.",
    "Capture the live world, restore the same inputs, or diverge the isolated branch.",
];

fn ink() -> Color {
    Color::rgba(0.026, 0.038, 0.065, 1.0)
}
fn panel() -> Color {
    Color::rgba(0.05, 0.074, 0.11, 1.0)
}
fn pale() -> Color {
    Color::rgba(0.60, 0.69, 0.81, 1.0)
}
fn green() -> Color {
    Color::rgba(0.27, 0.86, 0.69, 1.0)
}
fn amber() -> Color {
    Color::rgba(1.0, 0.68, 0.34, 1.0)
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}
fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}

fn dynamic(linear: [f64; 2]) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear,
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}

fn add(
    world: &mut PhysicsWorld2d,
    at: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
    sensor: bool,
    tracked: bool,
) -> Result<BodyId, PhysicsError> {
    let id = world.create_body(BodyDesc2d {
        pose: Pose2d {
            position: at,
            angle: 0.0,
        },
        mode,
    })?;
    let mut desc = ColliderDesc2d::new(shape);
    desc.sensor = sensor;
    desc.material.restitution = 1.0;
    desc.material.friction = 0.0;
    let collider = world.attach_collider(id, desc)?;
    if tracked {
        world.set_sensor_continuous(collider, true)?;
    }
    Ok(id)
}

struct Scene {
    world: PhysicsWorld2d,
    probe: BodyId,
    path: Vec<[f64; 2]>,
    marks: Vec<(SensorObservation2d, [f64; 2])>,
    active: usize,
    error: Option<PhysicsError>,
}

impl Scene {
    fn new(mode: usize, tracked: bool) -> Result<Self, PhysicsError> {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            gravity: [0.0; 2],
            ..StepConfig2d::default()
        })?;
        let start = if mode == 1 { [0.0; 2] } else { [-2.1, 0.0] };
        let speed = if mode == 1 { 0.0 } else { 240.0 };
        let probe = add(
            &mut world,
            start,
            disk(0.16),
            dynamic([speed, 0.0]),
            false,
            false,
        )?;
        let fixed = BodyMode2d::Static;
        match mode {
            0 => {
                add(&mut world, [0.0; 2], rect(0.07, 1.2), fixed, true, tracked)?;
            }
            1 => {
                add(&mut world, [0.0; 2], rect(0.7, 0.95), fixed, true, tracked)?;
            }
            2 => {
                let velocity = Velocity2d {
                    linear: [-90.0, 0.0],
                    angular: 0.0,
                };
                add(
                    &mut world,
                    [1.0, 0.0],
                    disk(0.45),
                    BodyMode2d::Kinematic { velocity },
                    true,
                    tracked,
                )?;
            }
            3 => {
                add(
                    &mut world,
                    [-0.8, 0.0],
                    rect(0.07, 1.1),
                    fixed,
                    true,
                    tracked,
                )?;
                add(&mut world, [0.65, 0.0], disk(0.36), fixed, true, tracked)?;
            }
            4 => {
                add(
                    &mut world,
                    [-1.15, 0.0],
                    rect(0.08, 0.9),
                    fixed,
                    true,
                    tracked,
                )?;
                add(
                    &mut world,
                    [-0.03, 0.0],
                    rect(0.06, 1.35),
                    fixed,
                    false,
                    false,
                )?;
                world.set_body_ccd(probe, true)?;
            }
            5 => {
                add(
                    &mut world,
                    [-1.0, 0.0],
                    rect(0.07, 0.9),
                    fixed,
                    true,
                    tracked,
                )?;
                add(&mut world, [0.7, -0.25], disk(0.36), fixed, false, false)?;
                add(&mut world, [2.6, 0.0], rect(0.08, 1.4), fixed, false, false)?;
                let velocity = Velocity2d {
                    linear: [0.15, 0.0],
                    angular: 54.0,
                };
                add(
                    &mut world,
                    [0.0, 1.35],
                    rect(1.12, 0.055),
                    BodyMode2d::Kinematic { velocity },
                    false,
                    false,
                )?;
                world.set_body_ccd(probe, true)?;
            }
            _ => unreachable!("known lab scene"),
        }
        Ok(Self::from_world(world, probe))
    }

    fn from_world(world: PhysicsWorld2d, probe: BodyId) -> Self {
        let at = world.body(probe).unwrap().pose.position;
        Self {
            world,
            probe,
            path: vec![at],
            marks: Vec::new(),
            active: 0,
            error: None,
        }
    }

    fn tick(&mut self) {
        if self.error.is_some() {
            return;
        }
        let before = self.world.body(self.probe).unwrap().pose.position;
        let report = match self.world.step() {
            Ok(report) => report,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        self.active = report.sensors.active_pairs;
        let after = self.world.body(self.probe).unwrap().pose.position;
        let mut knots = vec![(0.0, before)];
        if let Some(batch) = self.world.ccd_impact_batches().last() {
            for hit in batch.impacts {
                if let Some(index) = hit.bodies.iter().position(|&id| id == self.probe) {
                    knots.push((hit.fraction, hit.poses[index].position));
                    self.path.push(hit.poses[index].position);
                }
            }
        }
        knots.push((1.0, after));
        self.path.push(after);
        self.marks.clear();
        if let Some(batch) = self.world.sensor_observation_batches().last() {
            for observation in batch.observations {
                let point = knots
                    .windows(2)
                    .find_map(|pair| {
                        let [(start, a), (end, b)] = [pair[0], pair[1]];
                        (end >= observation.fraction && end > start).then(|| {
                            let t =
                                ((observation.fraction - start) / (end - start)).clamp(0.0, 1.0);
                            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
                        })
                    })
                    .unwrap_or(after);
                self.marks.push((*observation, point));
            }
        }
        let keep = self.path.len().saturating_sub(64);
        self.path.drain(..keep);
    }

    fn digest(&self) -> u64 {
        let mut hash = 0xcbf29ce484222325_u64 ^ self.world.completed_ticks();
        for (_, body) in self.world.bodies() {
            for v in body
                .pose
                .position
                .into_iter()
                .chain([body.pose.angle])
                .chain(body.velocity.linear)
                .chain([body.velocity.angular])
            {
                hash = (hash ^ v.to_bits()).wrapping_mul(0x100000001b3);
            }
        }
        hash
    }
}

struct Lab {
    scene: usize,
    live: Scene,
    other: Scene,
    checkpoint: Option<(PhysicsWorldSnapshot2d, BodyId)>,
    clock: FixedStepScheduler,
    playing: bool,
    status: &'static str,
}

impl Lab {
    fn new(scene: usize) -> Self {
        Self {
            scene,
            live: Scene::new(scene, scene == 5).unwrap(),
            other: Scene::new(scene, true).unwrap(),
            checkpoint: None,
            clock: FixedStepScheduler::new(60, 4).unwrap(),
            playing: false,
            status: "Paused",
        }
    }

    fn actions(&mut self, input: &InputState, dt: Duration) -> Result<(), PhysicsError> {
        let key = |k| input.is_key_pressed(k);
        for (scene, &(k, _)) in MODES.iter().enumerate() {
            if key(k) {
                *self = Self::new(scene);
            }
        }
        if key(Key::R) {
            *self = Self::new(self.scene);
        }
        if self.scene == 5 {
            if key(Key::C) {
                self.checkpoint = Some((self.live.world.capture_snapshot()?, self.live.probe));
                self.status = "Captured the live world";
                self.log("capture");
            }
            if key(Key::T)
                && let Some((snapshot, probe)) = &self.checkpoint
            {
                let fork = snapshot.fork()?;
                let handles = self.live.world.restore_snapshot(snapshot)?;
                self.live.probe = handles.body(*probe)?;
                self.live.path = vec![self.live.world.body(self.live.probe)?.pose.position];
                self.live.marks.clear();
                let id = fork.handles.body(*probe)?;
                self.other = Scene::from_world(fork.world, id);
                self.playing = false;
                self.status = "Restored both worlds from the capture";
                self.log("restore");
            }
            if key(Key::B) {
                let fork = self.live.world.fork()?;
                let id = fork.handles.body(self.live.probe)?;
                self.other = Scene::from_world(fork.world, id);
                self.status = "Created an independent branch";
                self.log("fork");
            }
            if key(Key::I) {
                self.other
                    .world
                    .apply_impulse(self.other.probe, [0.0, -24.0])?;
                self.status = "Applied a branch-only impulse";
                self.log("impulse");
            }
            if key(Key::H) {
                let id = add(
                    &mut self.other.world,
                    [-2.4, -0.6],
                    disk(0.12),
                    dynamic([170.0, 18.0]),
                    false,
                    false,
                )?;
                self.other.world.set_body_ccd(id, true)?;
                self.other.probe = id;
                self.other.path = vec![[-2.4, -0.6]];
                self.status = "Launched a hypothetical disk in the branch";
                self.log("launch");
            }
        }
        if key(Key::P) {
            self.playing = !self.playing;
        }
        self.clock.set_paused(!self.playing);
        let mut stepped = false;
        self.clock
            .execute(dt.div_f64(6.0), key(Key::N) && !self.playing, || {
                if self.live.world.completed_ticks() < 160 {
                    self.live.tick();
                    self.other.tick();
                    stepped = true;
                }
                Ok::<(), ()>(())
            })
            .unwrap();
        if stepped {
            self.log("step");
        }
        Ok(())
    }

    fn log(&self, action: &str) {
        let [a, b] = [&self.live, &self.other];
        println!(
            "sensor-lab,mode={},action={action},tick={},branch_tick={},events={},active={},live={:016x},branch={:016x},failed={}",
            self.scene + 1,
            a.world.completed_ticks(),
            b.world.completed_ticks(),
            b.marks.len(),
            b.active,
            a.digest(),
            b.digest(),
            a.error.is_some() || b.error.is_some()
        );
        if action == "step" {
            for (observation, point) in &b.marks {
                println!(
                    "sensor-lab-event,tick={},sequence={},transition={:?},fraction={:.12},origin={:?},position={point:?}",
                    b.world.completed_ticks(),
                    observation.sequence,
                    observation.transition,
                    observation.fraction,
                    observation.origin
                );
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

    fn label(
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

    fn draw(&mut self, lab: &Lab, mut draw: DrawLayer2d<'_>) {
        let title = if lab.scene == 5 {
            "Physics snapshots and branches"
        } else {
            "Continuous sensor laboratory"
        };
        self.label(&mut draw, [24.0, 17.0], 29.0, Color::WHITE, title);
        for (i, &(_, name)) in MODES.iter().enumerate() {
            let x = 24.0 + 186.0 * i as f32;
            let selected = i == lab.scene;
            draw.fill_rectangle(
                x,
                65.0,
                178.0,
                34.0,
                if selected { green() } else { panel() },
            );
            self.label(
                &mut draw,
                [x + 10.0, 73.0],
                15.0,
                if selected { ink() } else { pale() },
                &format!("{}  {name}", i + 1),
            );
        }
        self.label(&mut draw, [24.0, 113.0], 16.0, pale(), NOTES[lab.scene]);
        let names = if lab.scene == 5 {
            ["Live world", "Independent branch"]
        } else {
            ["Sensor tracking off", "Continuous sensor tracking"]
        };
        self.side(&mut draw, &lab.live, names[0], 24.0, pale());
        self.side(&mut draw, &lab.other, names[1], 590.0, green());
        if lab.scene == 5 {
            self.label(&mut draw, [24.0, 563.0], 15.0, amber(), lab.status);
            self.label(&mut draw, [24.0, 594.0], 15.0, pale(),
                "C capture   ·   T restore   ·   B fork live   ·   I branch impulse   ·   H hypothetical launch");
        } else {
            self.label(&mut draw, [24.0, 563.0], 15.0, amber(),
                "Circles mark entry   ·   Squares mark exit   ·   Labels give fractions of the tick");
        }
        self.label(
            &mut draw,
            [24.0, 621.0],
            15.0,
            pale(),
            "P slow playback / pause   ·   N single step   ·   R reset",
        );
    }

    fn side(
        &mut self,
        draw: &mut DrawLayer2d<'_>,
        scene: &Scene,
        title: &str,
        x: f32,
        tint: Color,
    ) {
        let project =
            |[wx, wy]: [f64; 2]| [x + 273.0 + (wx * SCALE) as f32, 338.0 - (wy * SCALE) as f32];
        let visible = |[px, py]: [f32; 2]| {
            (x + 18.0..x + 528.0).contains(&px) && (199.0..478.0).contains(&py)
        };
        draw.fill_rectangle(x, 150.0, 546.0, 336.0, panel());
        self.label(draw, [x + 15.0, 162.0], 20.0, tint, title);
        for y in -2..=2 {
            let [_, y] = project([0.0, f64::from(y)]);
            draw.draw_line(
                [x + 17.0, y],
                [x + 529.0, y],
                1.0,
                Color::rgba(0.12, 0.16, 0.24, 1.0),
            );
        }
        for points in scene.path.windows(2) {
            let [a, b] = [project(points[0]), project(points[1])];
            if visible(a) && visible(b) {
                draw.draw_line(a, b, 2.0, tint);
            }
        }
        for (id, body) in scene.world.bodies() {
            let Some(collider) = body.collider else {
                continue;
            };
            let desc = scene.world.collider(collider).unwrap().desc;
            let point = project(body.pose.position);
            if !visible(point) {
                continue;
            }
            draw.set_transform(
                Transform2d::new(point.map(f64::from), -body.pose.angle, SCALE).unwrap(),
            );
            let color = if id == scene.probe { tint } else { pale() };
            match (desc.shape, desc.sensor) {
                (Shape2d::Circle { radius }, true) => {
                    draw.stroke_circle(0.0, 0.0, radius as f32, 0.023, green())
                }
                (Shape2d::Circle { radius }, false) => {
                    draw.fill_circle(0.0, 0.0, radius as f32, color)
                }
                (
                    Shape2d::Box {
                        half_extents: [w, h],
                    },
                    true,
                ) => draw.stroke_rectangle(
                    -w as f32,
                    -h as f32,
                    (2.0 * w) as f32,
                    (2.0 * h) as f32,
                    0.023,
                    green(),
                ),
                (
                    Shape2d::Box {
                        half_extents: [w, h],
                    },
                    false,
                ) => draw.fill_rectangle(
                    -w as f32,
                    -h as f32,
                    (2.0 * w) as f32,
                    (2.0 * h) as f32,
                    color,
                ),
            }
            draw.reset_transform();
        }
        for (i, (event, at)) in scene.marks.iter().enumerate() {
            let [x, y] = project(*at);
            if !visible([x, y]) {
                continue;
            }
            match event.transition {
                SensorTransition2d::Enter => draw.stroke_circle(x, y, 5.5, 2.0, amber()),
                _ => draw.stroke_rectangle(x - 4.0, y - 4.0, 8.0, 8.0, 2.0, amber()),
            }
            let label_y = (y - 45.0).clamp(206.0, 359.0) + (i.min(7) as f32) * 16.0;
            draw.draw_line([x, y], [x + 14.0, label_y + 8.0], 1.0, amber());
            self.label(
                draw,
                [x + 17.0, label_y],
                12.0,
                amber(),
                &format!("{:.3}", event.fraction),
            );
        }
        if let Some(error) = &scene.error {
            self.label(draw, [x + 5.0, 504.0], 14.0, amber(), &error.to_string());
        } else {
            self.label(
                draw,
                [x + 5.0, 504.0],
                15.0,
                Color::WHITE,
                &format!(
                    "Tick {}   ·   {} transitions   ·   {} overlaps",
                    scene.world.completed_ticks(),
                    scene.marks.len(),
                    scene.active
                ),
            );
            self.label(
                draw,
                [x + 5.0, 531.0],
                14.0,
                pale(),
                &format!("State digest {:016x}", scene.digest()),
            );
        }
    }
}

pub fn run(mut window: WindowConfig) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Sensors and snapshots".into();
    let presentation = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut lab = Lab::new(0);
    let mut hud = Hud::new();
    run_presented(window, presentation, move |delta, input, frame| {
        if let Err(error) = lab.actions(input, delta) {
            eprintln!("sensor-lab action failed: {error}");
        }
        hud.draw(&lab, frame.world());
    })
}
