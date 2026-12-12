//! Native workload runner with measured physics, update and redraw costs.

#[path = "physics_parallel_demo.rs"]
pub(crate) mod parallel;
#[path = "physics_ccd_scalability_demo.rs"]
pub(crate) mod scalability;
#[path = "physics_solver_demo.rs"]
pub(crate) mod solver;

use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
use gamorama5000_engine::physics::runtime::FixedStepScheduler;
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, BodyPatch2d, ClearancePolicy2d, ColliderDesc2d, ColliderId,
    MassProperties2d, PhysicsEdit2d, PhysicsError, PhysicsWorld2d, Pose2d, SensorTransition2d,
    Shape2d, StepConfig2d, StepReport, Velocity2d,
};
use gamorama5000_engine::presentation::{DrawLayer2d, PresentationConfig};
use gamorama5000_engine::text::{FontHandle, Fonts, HorizontalAlign, TextStyle};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, Transform2d, WindowConfig, run_presented,
};

const SIZE: [f64; 2] = [1180.0, 675.0];
const KEYS: [Key; 7] = [
    Key::Digit1,
    Key::Digit2,
    Key::Digit3,
    Key::Digit4,
    Key::Digit5,
    Key::Digit6,
    Key::Digit7,
];
const PRESETS: [&str; 7] = [
    "Discrete",
    "Translation CCD",
    "Rotation CCD",
    "Sensors",
    "Combined",
    "Query / edit",
    "Prediction",
];
const COUNTS: [usize; 4] = [32, 64, 128, 256];
const RATES: [u32; 3] = [60, 120, 240];
fn panel() -> Color {
    Color::rgba(0.065, 0.105, 0.149, 1.0)
}
fn field() -> Color {
    Color::rgba(0.038, 0.066, 0.100, 1.0)
}
fn text() -> Color {
    Color::rgba(0.72, 0.82, 0.89, 1.0)
}
fn green() -> Color {
    Color::rgba(0.39, 0.91, 0.76, 1.0)
}
fn amber() -> Color {
    Color::rgba(1.0, 0.73, 0.44, 1.0)
}
fn ink() -> Color {
    Color::rgba(0.025, 0.043, 0.066, 1.0)
}

fn disk(radius: f64) -> Shape2d {
    Shape2d::Circle { radius }
}

fn rect(x: f64, y: f64) -> Shape2d {
    Shape2d::Box {
        half_extents: [x, y],
    }
}

fn pose(position: [f64; 2]) -> Pose2d {
    Pose2d {
        position,
        angle: 0.0,
    }
}

fn add(
    w: &mut PhysicsWorld2d,
    position: [f64; 2],
    shape: Shape2d,
    mode: BodyMode2d,
    sensor: bool,
) -> (BodyId, ColliderId) {
    let body = w
        .create_body(BodyDesc2d {
            pose: pose(position),
            mode,
        })
        .unwrap();
    let mut desc = ColliderDesc2d::new(shape);
    desc.material.restitution = 0.58;
    desc.sensor = sensor;
    (body, w.attach_collider(body, desc).unwrap())
}

fn launch(w: &mut PhysicsWorld2d, position: [f64; 2], speed: f64) -> BodyId {
    add(
        w,
        position,
        disk(0.12),
        BodyMode2d::Dynamic {
            velocity: Velocity2d {
                linear: [speed, 0.0],
                angular: 0.0,
            },
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        },
        false,
    )
    .0
}

fn moving(linear: f64, angular: f64) -> BodyMode2d {
    BodyMode2d::Kinematic {
        velocity: Velocity2d {
            linear: [linear, 0.0],
            angular,
        },
    }
}

#[derive(Clone, Copy)]
struct Settings {
    preset: usize,
    count: usize,
    rate: usize,
    ccd: bool,
    sensors: bool,
    details: bool,
    dense: bool,
}

impl Settings {
    fn preset(preset: usize) -> Self {
        Self {
            preset,
            count: 0,
            rate: usize::from(preset != 0),
            ccd: matches!(preset, 1 | 2 | 4 | 6),
            sensors: matches!(preset, 3 | 4 | 6),
            details: preset == 6,
            dense: false,
        }
    }
}

struct Lab {
    settings: Settings,
    world: PhysicsWorld2d,
    clock: FixedStepScheduler,
    projectiles: Vec<BodyId>,
    edit: Option<BodyId>,
    playing: bool,
    attempted: u64,
    rejected: u64,
    dropped: u64,
    last_error: Option<String>,
    report: StepReport,
    gaps: usize,
    current: Duration,
    timings: VecDeque<f64>,
    auxiliary: Duration,
    query: Duration,
    auxiliary_status: String,
    forecast: Vec<[f64; 2]>,
}

impl Lab {
    fn new(settings: Settings, playing: bool) -> Self {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            frequency_hz: RATES[settings.rate],
            gravity: [0.0; 2],
            ..StepConfig2d::default()
        })
        .unwrap();
        world.set_detailed_contact_tracking(settings.details);
        let mut projectiles = Vec::new();
        let mut edit = None;
        if settings.preset == 5 {
            for i in 0..10_000 {
                let at = [
                    -7.0 + (i % 100) as f64 * 0.14,
                    -4.7 + (i / 100) as f64 * 0.093,
                ];
                add(&mut world, at, disk(0.016), BodyMode2d::Static, false);
            }
            edit = Some(
                add(
                    &mut world,
                    [0.0, 0.1],
                    disk(0.033),
                    BodyMode2d::Static,
                    false,
                )
                .0,
            );
            world
                .query_geometry(point([0.0, 0.1]), GeometryFilter2d::default())
                .unwrap();
        } else {
            let count = COUNTS[settings.count];
            let lanes = 4;
            let rotor = matches!(settings.preset, 2..=4 | 6);
            for lane in 0..lanes {
                let y = lane_y(lane);
                for x in [-7.25, 7.25] {
                    add(
                        &mut world,
                        [x, y],
                        rect(0.045, 1.02),
                        BodyMode2d::Static,
                        false,
                    );
                }
                for dy in [-1.06, 1.06] {
                    add(
                        &mut world,
                        [0.0, y + dy],
                        rect(7.25, 0.045),
                        BodyMode2d::Static,
                        false,
                    );
                }
                for (x, dy) in [(-3.0, 0.28), (0.4, -0.4), (4.5, 0.3)] {
                    add(
                        &mut world,
                        [x, y + dy],
                        disk(0.21),
                        BodyMode2d::Static,
                        false,
                    );
                }
                add(
                    &mut world,
                    [-0.9, y + 0.58],
                    disk(0.18),
                    moving(0.14, 0.0),
                    false,
                );
                if rotor {
                    add(
                        &mut world,
                        [2.6, y],
                        rect(0.73, 0.048),
                        moving(0.0, if settings.dense { 200.0 } else { 59.0 }),
                        false,
                    );
                }
                if matches!(settings.preset, 3 | 4 | 6) || settings.sensors {
                    for (x, spin, shape) in
                        [(-2.0, 0.0, rect(0.06, 0.87)), (5.6, 35.0, rect(0.60, 0.06))]
                    {
                        let (_, gate) = add(&mut world, [x, y], shape, moving(0.0, spin), true);
                        world.set_sensor_continuous(gate, settings.sensors).unwrap();
                    }
                }
            }
            for i in 0..count {
                let col = i / lanes % 16;
                let row = i / (lanes * 16);
                let id = launch(
                    &mut world,
                    [
                        -6.8 + col as f64 * 0.57,
                        lane_y(i % lanes) - 0.72 + row as f64 * 0.44,
                    ],
                    if settings.dense {
                        90.0
                    } else {
                        12.0 + (i % 11) as f64 * 2.4
                    },
                );
                world
                    .set_body_ccd(id, settings.ccd && (settings.dense || i.is_multiple_of(4)))
                    .unwrap();
                projectiles.push(id);
            }
        }
        println!(
            "performance-lab,select,preset={},rate={},projectiles={},ccd={},sensors={},details={},stress={}",
            settings.preset + 1,
            RATES[settings.rate],
            projectiles.len(),
            settings.ccd,
            settings.sensors,
            settings.details,
            settings.dense,
        );
        Self {
            settings,
            world,
            clock: FixedStepScheduler::new(RATES[settings.rate], 8).unwrap(),
            projectiles,
            edit,
            playing,
            attempted: 0,
            rejected: 0,
            dropped: 0,
            last_error: None,
            report: StepReport::default(),
            gaps: 0,
            current: Duration::ZERO,
            timings: VecDeque::with_capacity(180),
            auxiliary: Duration::ZERO,
            query: Duration::ZERO,
            auxiliary_status: String::new(),
            forecast: Vec::new(),
        }
    }

    fn tick(&mut self) -> Result<(), PhysicsError> {
        self.attempted += 1;
        let begin = Instant::now();
        let result = self.world.step();
        self.current = begin.elapsed();
        if self.timings.len() == 180 {
            self.timings.pop_front();
        }
        self.timings.push_back(self.current.as_secs_f64() * 1e3);
        let report = match result {
            Ok(report) => report,
            Err(error) => {
                self.last_error = Some(error.to_string());
                self.rejected += 1;
                return Err(error);
            }
        };
        self.report = report;
        self.last_error = None;
        self.gaps = self
            .world
            .sensor_observation_batches()
            .flat_map(|b| b.observations)
            .filter(|e| e.transition == SensorTransition2d::CoverageLost)
            .count();
        if let Some(id) = self.edit {
            self.edit_query(id);
        } else {
            if report.tick.is_multiple_of(15) {
                let slot = (report.tick as usize / 15) % self.projectiles.len();
                self.world.destroy_body(self.projectiles[slot])?;
                let id = launch(&mut self.world, [-7.0, lane_y(slot % 4) + 0.71], 43.0);
                self.world.set_body_ccd(
                    id,
                    self.settings.ccd && (self.settings.dense || slot.is_multiple_of(4)),
                )?;
                self.projectiles[slot] = id;
            }
            if self.settings.preset == 6 && (report.tick == 1 || report.tick.is_multiple_of(60)) {
                self.predict();
            }
        }
        Ok(())
    }

    fn edit_query(&mut self, id: BodyId) {
        let position = [
            0.07,
            if self.report.tick.is_multiple_of(2) {
                -0.016
            } else {
                0.031
            },
        ];
        let begin = Instant::now();
        self.world
            .query_geometry(point(position), GeometryFilter2d::default())
            .unwrap();
        self.query = begin.elapsed();
        let mut patch = BodyPatch2d::default();
        patch.pose = Some(pose(position));
        let begin = Instant::now();
        let result = self.world.apply_edits(
            &[PhysicsEdit2d::Body(id, patch)],
            ClearancePolicy2d::Require {
                allow_touching: true,
                include_sensors: false,
                respect_filters: true,
            },
        );
        self.auxiliary = begin.elapsed();
        self.auxiliary_status = match result {
            Ok(report) => format!("{} target checks", report.clearance_checks),
            Err(error) => error.to_string(),
        };
    }

    fn predict(&mut self) {
        let begin = Instant::now();
        let image = self.world.capture_snapshot().unwrap();
        let mut branch = image.fork().unwrap().world;
        let lookup = Instant::now();
        branch
            .query_geometry(point([-6.8, lane_y(0) + 0.72]), GeometryFilter2d::default())
            .unwrap();
        self.query = lookup.elapsed();
        let body = launch(&mut branch, [-6.8, lane_y(0) + 0.72], 38.0);
        branch.set_body_ccd(body, self.settings.ccd).unwrap();
        self.forecast.clear();
        for _ in 0..30 {
            if branch.step().is_err() {
                break;
            }
            self.forecast.push(branch.body(body).unwrap().pose.position);
        }
        drop(branch);
        drop(image);
        self.auxiliary = begin.elapsed();
        self.auxiliary_status = format!("{}/30 branch ticks", self.forecast.len());
    }

    fn update(&mut self, input: &InputState, dt: Duration) -> bool {
        let key = |k| input.is_key_pressed(k);
        let mut settings = self.settings;
        let selected = KEYS.iter().position(|&k| key(k));
        if let Some(preset) = selected {
            settings = Settings::preset(preset);
        }
        let mut reset = selected.is_some() || key(Key::R);
        for (button, flag) in [
            (Key::C, &mut settings.ccd),
            (Key::S, &mut settings.sensors),
            (Key::D, &mut settings.details),
            (Key::X, &mut settings.dense),
        ] {
            if key(button) {
                *flag = !*flag;
                reset = true;
            }
        }
        if key(Key::F) {
            settings.rate = (settings.rate + 1) % RATES.len();
            reset = true;
        }
        if key(Key::ArrowUp) || key(Key::ArrowDown) {
            settings.count = (settings.count + usize::from(key(Key::ArrowUp)))
                .saturating_sub(usize::from(key(Key::ArrowDown)))
                .min(COUNTS.len() - 1);
            reset = true;
        }
        if reset {
            *self = Self::new(settings, self.playing);
        }
        if key(Key::P) {
            self.playing = !self.playing;
            println!("performance-lab,pause,playing={}", self.playing);
        }
        self.clock.set_paused(!self.playing);
        let manual = key(Key::N) && !self.playing;
        let (plan, _) = self.clock.execute(dt, manual, || Ok::<_, ()>(())).unwrap();
        self.dropped += plan.discarded;
        for attempt in 0..plan.planned {
            if self.tick().is_err() {
                self.dropped += u64::from(plan.planned - attempt - 1);
                break;
            }
        }
        if manual {
            println!(
                "performance-lab,manual,tick={},rejected={}",
                self.world.completed_ticks(),
                self.rejected
            );
        }
        reset
    }

    fn stats(&self) -> (f64, f64) {
        let mut sorted = self.timings.iter().copied().collect::<Vec<_>>();
        sorted.sort_unstable_by(f64::total_cmp);
        let mean = sorted.iter().sum::<f64>() / sorted.len().max(1) as f64;
        let p95 = sorted
            .get((sorted.len() * 95).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or(0.0);
        (mean, p95)
    }
}

fn point(at: [f64; 2]) -> GeometryQuery2d {
    GeometryQuery2d::Point {
        position: at,
        mode: QueryMode2d::Closest,
    }
}

fn lane_y(lane: usize) -> f64 {
    3.6 - lane as f64 * 2.4
}

fn project([x, y]: [f64; 2]) -> [f32; 2] {
    [413.0 + (x * 52.0) as f32, 372.0 - (y * 52.0) as f32]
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
            .unwrap();
        draw.draw_layout(&layout, at, color).unwrap();
    }

    fn render(&mut self, lab: &Lab, native: &NativeTiming, mut d: DrawLayer2d<'_>) {
        self.text(
            &mut d,
            [24.0, 15.0],
            29.0,
            Color::WHITE,
            "Physics performance lab",
        );
        self.text(
            &mut d,
            [850.0, 24.0],
            16.0,
            text(),
            &format!(
                "{}   ·   {} Hz   ·   {} projectiles",
                if lab.playing { "Running" } else { "Paused" },
                RATES[lab.settings.rate],
                lab.projectiles.len()
            ),
        );
        for (i, label) in PRESETS.iter().enumerate() {
            let x = 24.0 + i as f32 * 163.0;
            let active = lab.settings.preset == i;
            d.fill_rectangle(x, 64.0, 153.0, 38.0, if active { green() } else { panel() });
            self.text(
                &mut d,
                [x + 10.0, 73.0],
                15.0,
                if active { ink() } else { text() },
                &format!("{}  {label}", i + 1),
            );
        }
        d.fill_rectangle(24.0, 115.0, 778.0, 512.0, field());
        d.fill_rectangle(814.0, 115.0, 342.0, 512.0, panel());
        self.scene(lab, &mut d);
        let (mean, p95) = lab.stats();
        let current = lab.current.as_secs_f64() * 1e3;
        let budget = 1000.0 / f64::from(RATES[lab.settings.rate]);
        self.text(&mut d, [832.0, 130.0], 15.0, text(), "PHYSICS STEP");
        self.text(
            &mut d,
            [832.0, 154.0],
            31.0,
            Color::WHITE,
            &format!("{current:.3} ms"),
        );
        self.text(
            &mut d,
            [832.0, 203.0],
            15.0,
            text(),
            &format!(
                "Mean {mean:.3}   P95 {p95:.3} ms   ·   {:.0}% budget",
                p95 / budget * 100.0
            ),
        );
        let scale = budget.max(lab.timings.iter().copied().fold(0.0, f64::max));
        let y = |v: f64| 279.0 - (v / scale).min(1.0) as f32 * 47.0;
        d.draw_line([834.0, y(budget)], [1137.0, y(budget)], 1.0, amber());
        let samples = lab.timings.iter().copied();
        for (i, (a, b)) in samples.clone().zip(samples.skip(1)).enumerate() {
            let x = 835.0 + i as f32 * 1.68;
            d.draw_line([x, y(a)], [x + 1.68, y(b)], 1.6, green());
        }
        let r = lab.report;
        let lines = [
            format!(
                "Bodies {}    Impacts {}",
                lab.world.body_count(),
                r.ccd.impacts
            ),
            format!(
                "Sensor transitions {}    Coverage gaps {}",
                r.sensors.transitions, lab.gaps
            ),
            format!(
                "Angular samples {}    Candidates {}",
                r.ccd.angular_samples + r.sensors.angular_samples,
                r.detected.candidates + r.ccd.candidates + r.sensors.candidates
            ),
            format!(
                "Rejected {}    Scheduler dropped {}",
                lab.rejected, lab.dropped
            ),
            format!(
                "CCD {}    Sensors {}    Details {}",
                on(lab.settings.ccd),
                on(lab.settings.sensors),
                on(lab.settings.details)
            ),
            format!(
                "Frame {:.2} ms   ·   {:.1} committed ticks/s",
                native.frame_ms, native.achieved
            ),
            format!(
                "Update {:.2} ms    Draw submit {:.2} ms",
                native.update_ms, native.draw_ms
            ),
        ];
        for (i, line) in lines.iter().enumerate() {
            self.text(&mut d, [832.0, 301.0 + i as f32 * 28.0], 15.0, text(), line);
        }
        if let Some(error) = &lab.last_error {
            self.text(&mut d, [832.0, 500.0], 13.0, amber(), error);
        }
        if !lab.auxiliary_status.is_empty() {
            let label = if lab.edit.is_some() {
                "Clearance edit"
            } else {
                "Snapshot + prediction"
            };
            self.text(
                &mut d,
                [832.0, 535.0],
                15.0,
                green(),
                &format!("{label} {:.3} ms", lab.auxiliary.as_secs_f64() * 1e3),
            );
            self.text(
                &mut d,
                [832.0, 563.0],
                14.0,
                text(),
                &format!(
                    "Query {:.3} ms   ·   {}",
                    lab.query.as_secs_f64() * 1e3,
                    lab.auxiliary_status
                ),
            );
        }
        self.text(&mut d, [24.0, 642.0], 14.0, text(),
            "Up/Down Projectiles   F Frequency   C CCD   S Sensors   D Details   X Stress   P Pause   N Step   R Reset");
    }

    fn scene(&self, lab: &Lab, d: &mut DrawLayer2d<'_>) {
        for (i, (id, body)) in lab.world.bodies().enumerate() {
            if lab.edit.is_some() && !i.is_multiple_of(12) && Some(id) != lab.edit {
                continue;
            }
            let desc = lab.world.collider(body.collider.unwrap()).unwrap().desc;
            let at = project(body.pose.position);
            if !(29.0..797.0).contains(&at[0]) || !(120.0..623.0).contains(&at[1]) {
                continue;
            }
            let color = if desc.sensor {
                green()
            } else if lab.world.body_ccd_enabled(id).unwrap() {
                amber()
            } else if lab.projectiles.contains(&id) || Some(id) == lab.edit {
                Color::WHITE
            } else {
                Color::rgba(0.30, 0.46, 0.60, 1.0)
            };
            d.set_transform(Transform2d::new(at.map(f64::from), -body.pose.angle, 52.0).unwrap());
            match (desc.shape, desc.sensor) {
                (Shape2d::Circle { radius }, _) => d.fill_circle(0.0, 0.0, radius as f32, color),
                (
                    Shape2d::Box {
                        half_extents: [x, y],
                    },
                    true,
                ) => d.stroke_rectangle(
                    -x as f32,
                    -y as f32,
                    (2.0 * x) as f32,
                    (2.0 * y) as f32,
                    0.025,
                    color,
                ),
                (
                    Shape2d::Box {
                        half_extents: [x, y],
                    },
                    false,
                ) => d.fill_rectangle(
                    -x as f32,
                    -y as f32,
                    (2.0 * x) as f32,
                    (2.0 * y) as f32,
                    color,
                ),
            }
            d.reset_transform();
        }
        for pair in lab.forecast.windows(2) {
            d.draw_line(project(pair[0]), project(pair[1]), 2.3, green());
        }
    }
}

#[derive(Default)]
struct NativeTiming {
    elapsed: Duration,
    update: Duration,
    draw: Duration,
    frames: u64,
    previous_ticks: u64,
    frame_ms: f64,
    update_ms: f64,
    draw_ms: f64,
    achieved: f64,
}

impl NativeTiming {
    fn sample(&mut self, lab: &Lab, frame: Duration, update: Duration, draw: Duration) {
        self.elapsed += frame;
        self.update += update;
        self.draw += draw;
        self.frames += 1;
        if self.elapsed < Duration::from_secs(1) {
            return;
        }
        let n = self.frames as f64;
        self.frame_ms = self.elapsed.as_secs_f64() * 1e3 / n;
        self.update_ms = self.update.as_secs_f64() * 1e3 / n;
        self.draw_ms = self.draw.as_secs_f64() * 1e3 / n;
        let ticks = lab.world.completed_ticks();
        self.achieved =
            ticks.saturating_sub(self.previous_ticks) as f64 / self.elapsed.as_secs_f64();
        self.previous_ticks = ticks;
        let (mean, p95) = lab.stats();
        let r = lab.report;
        println!(
            "performance-lab,window,preset={},rate={},frames={},frame_ms={:.4},update_ms={:.4},draw_cpu_ms={:.4},achieved_hz={:.3},tick={},physics_mean_ms={mean:.5},physics_p95_ms={p95:.5},attempted={},rejected={},dropped={},bodies={},impacts={},transitions={},angular_samples={},candidates={},gaps={},aux_us={:.3},query_us={:.3}",
            lab.settings.preset + 1,
            RATES[lab.settings.rate],
            self.frames,
            self.frame_ms,
            self.update_ms,
            self.draw_ms,
            self.achieved,
            ticks,
            lab.attempted,
            lab.rejected,
            lab.dropped,
            lab.world.body_count(),
            r.ccd.impacts,
            r.sensors.transitions,
            r.ccd.angular_samples + r.sensors.angular_samples,
            r.detected.candidates + r.ccd.candidates + r.sensors.candidates,
            lab.gaps,
            lab.auxiliary.as_secs_f64() * 1e6,
            lab.query.as_secs_f64() * 1e6,
        );
        self.elapsed = Duration::ZERO;
        self.update = Duration::ZERO;
        self.draw = Duration::ZERO;
        self.frames = 0;
    }
}

fn on(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

pub fn run(mut window: WindowConfig) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Physics performance lab".into();
    let presentation = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut lab = Lab::new(Settings::preset(0), true);
    let mut native = NativeTiming::default();
    let mut hud = Hud::new();
    run_presented(window, presentation, move |dt, input, frame| {
        let begin = Instant::now();
        let reset = lab.update(input, dt);
        let after_update = Instant::now();
        hud.render(&lab, &native, frame.world());
        if reset {
            native = NativeTiming {
                previous_ticks: lab.world.completed_ticks(),
                ..NativeTiming::default()
            };
        } else {
            native.sample(&lab, dt, after_update - begin, after_update.elapsed());
        }
    })
}
