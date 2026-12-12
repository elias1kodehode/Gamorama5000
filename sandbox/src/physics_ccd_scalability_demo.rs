//! Interactive comparison of the chronological CCD budget policies.

use std::ffi::OsString;
use std::process::ExitCode;

use gamorama5000_engine::physics::BodyKind;
use gamorama5000_engine::physics::ccd::{CcdAdvancement2d, CcdStats};

use super::{
    ApplicationError, BodyId, BodyMode2d, Camera2d, Color, DrawLayer2d, Duration,
    FixedStepScheduler, Hud, InputState, Instant, Key, PhysicsWorld2d, PresentationConfig, SIZE,
    SensorTransition2d, Shape2d, StepConfig2d, StepReport, Transform2d, VecDeque, Visibility2d,
    WindowConfig, add, amber, disk, field, green, ink, lane_y, launch as shot, moving, on, panel,
    project, rect, run_presented, text,
};

const PRESETS: [(Key, &str); 9] = [
    (Key::Digit1, "Lanes"),
    (Key::Digit2, "Shared wall"),
    (Key::Digit3, "Dynamic bridge"),
    (Key::Digit4, "Rebound"),
    (Key::Digit5, "Spin transfer"),
    (Key::Digit6, "Rotors"),
    (Key::Digit7, "Factory"),
    (Key::Digit8, "Sensor factory"),
    (Key::Digit9, "Budget test"),
];
const RATES: [u32; 4] = [30, 60, 120, 240];
const COUNTS: [usize; 4] = [32, 64, 128, 256];
const RATIOS: [usize; 7] = [0, 4, 8, 25, 50, 75, 100];

#[derive(Clone, Copy)]
struct Settings {
    preset: usize,
    rate: usize,
    count: usize,
    ratio: usize,
    causal: bool,
    sensors: bool,
    details: bool,
    stress: bool,
}

impl Settings {
    fn preset(preset: usize) -> Self {
        Self {
            preset,
            rate: if matches!(preset, 0 | 1 | 6 | 7 | 8) {
                3
            } else {
                1
            },
            count: 0,
            ratio: 6,
            causal: true,
            sensors: preset == 7,
            details: false,
            stress: false,
        }
    }

    fn parse(args: impl Iterator<Item = OsString>) -> Option<Self> {
        let mut settings = Self::preset(0);
        for arg in args {
            let arg = arg.to_str()?;
            if let Some(preset) = arg.strip_prefix("--preset=") {
                settings = Self::preset(preset.parse::<usize>().ok()?.checked_sub(1)?);
                if settings.preset >= PRESETS.len() {
                    return None;
                }
            } else if let Some(count) = arg.strip_prefix("--count=") {
                settings.count = COUNTS.iter().position(|n| n.to_string() == count)?;
            } else if let Some(rate) = arg.strip_prefix("--hz=") {
                settings.rate = RATES.iter().position(|n| n.to_string() == rate)?;
            } else if let Some(ratio) = arg.strip_prefix("--ccd=") {
                settings.ratio = RATIOS.iter().position(|n| n.to_string() == ratio)?;
            } else {
                match arg {
                    "--global" => settings.causal = false,
                    "--causal" => settings.causal = true,
                    "--stress" => settings.stress = true,
                    "--sensors" => settings.sensors = true,
                    "--details" => settings.details = true,
                    _ => return None,
                }
            }
        }
        Some(settings)
    }

    fn dynamic_at(
        self,
        world: &mut PhysicsWorld2d,
        at: [f64; 2],
        speed: f64,
        slot: usize,
    ) -> BodyId {
        let id = shot(world, at, speed);
        world
            .set_body_ccd(id, slot * 37 % 100 < RATIOS[self.ratio])
            .unwrap();
        id
    }
}

struct Lab {
    settings: Settings,
    world: PhysicsWorld2d,
    clock: FixedStepScheduler,
    projectiles: Vec<BodyId>,
    reset_motion: Vec<(BodyId, super::Pose2d, super::Velocity2d)>,
    playing: bool,
    attempted: u64,
    rejected: u64,
    consecutive: u64,
    recovered: u64,
    error: Option<String>,
    report: StepReport,
    work: CcdStats,
    peak_groups: usize,
    largest_group: usize,
    last_hits: Vec<[f64; 2]>,
    gaps: usize,
    last: f64,
    samples: VecDeque<f64>,
    frames: WindowSample,
}

impl Lab {
    fn new(settings: Settings, playing: bool) -> Self {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            frequency_hz: RATES[settings.rate],
            gravity: [0.0; 2],
            ..StepConfig2d::default()
        })
        .unwrap();
        let mut config = world.ccd_config();
        if settings.causal {
            config.advancement = CcdAdvancement2d::CausalGroups;
        }
        if settings.preset == 8 {
            config.max_advances = 4;
        }
        world.set_ccd_config(config).unwrap();
        world.set_detailed_contact_tracking(settings.details);
        let projectiles = match settings.preset {
            0 | 1 | 8 => lanes(&mut world, settings),
            2..=4 => interactions(&mut world, settings),
            _ => factory(&mut world, settings),
        };
        if settings.sensors && (settings.preset < 5 || settings.preset == 8) {
            let (_, gate) = add(
                &mut world,
                [-1.6, 0.55],
                rect(0.06, 0.28),
                moving(0.0, 14.0),
                true,
            );
            world.set_sensor_continuous(gate, true).unwrap();
        }
        let reset_motion = if settings.preset < 5 || settings.preset == 8 {
            world
                .bodies()
                .filter(|(_, body)| body.kind != BodyKind::Static)
                .map(|(id, body)| (id, body.pose, body.velocity))
                .collect()
        } else {
            Vec::new()
        };
        println!(
            "scalability-lab,select,preset={},hz={},projectiles={},ccd={},causal={},sensors={},details={},stress={}",
            settings.preset + 1,
            RATES[settings.rate],
            projectiles.len(),
            RATIOS[settings.ratio],
            settings.causal,
            settings.sensors,
            settings.details,
            settings.stress,
        );
        Self {
            settings,
            world,
            clock: FixedStepScheduler::new(RATES[settings.rate], 8).unwrap(),
            projectiles,
            reset_motion,
            playing,
            attempted: 0,
            rejected: 0,
            consecutive: 0,
            recovered: 0,
            error: None,
            report: StepReport::default(),
            work: CcdStats::default(),
            peak_groups: 0,
            largest_group: 0,
            last_hits: Vec::new(),
            gaps: 0,
            last: 0.0,
            samples: VecDeque::with_capacity(180),
            frames: WindowSample::default(),
        }
    }

    fn tick(&mut self) -> bool {
        self.attempted += 1;
        let start = Instant::now();
        let result = self.world.step();
        self.last = start.elapsed().as_secs_f64() * 1000.0;
        if self.samples.len() == 180 {
            self.samples.pop_front();
        }
        self.samples.push_back(self.last);
        match result {
            Ok(report) => {
                self.consecutive = 0;
                self.error = None;
                self.report = report;
                self.work = report.ccd;
                self.peak_groups = self.peak_groups.max(report.ccd.causal_groups);
                self.largest_group = self.largest_group.max(report.ccd.largest_causal_group);
                if report.ccd.impacts != 0 {
                    self.last_hits.clear();
                    self.last_hits.extend(
                        self.world
                            .ccd_impact_batches()
                            .flat_map(|batch| batch.impacts)
                            .flat_map(|hit| hit.poses.map(|pose| pose.position)),
                    );
                }
                self.recovered += u64::from(report.ccd.advances_after_global_budget > 0);
                self.gaps = self
                    .world
                    .sensor_observation_batches()
                    .flat_map(|b| b.observations)
                    .filter(|o| o.transition == SensorTransition2d::CoverageLost)
                    .count();
                if report.tick.is_multiple_of(12) {
                    for &(body, pose, velocity) in &self.reset_motion {
                        self.world.teleport(body, pose).unwrap();
                        self.world.set_velocity(body, velocity).unwrap();
                    }
                }
                if self.settings.preset >= 5
                    && self.settings.preset < 8
                    && report.tick.is_multiple_of(15)
                {
                    let slot = (report.tick as usize / 15) % self.projectiles.len();
                    self.world.destroy_body(self.projectiles[slot]).unwrap();
                    self.projectiles[slot] = self.settings.dynamic_at(
                        &mut self.world,
                        [-6.65, lane_y(slot % 4) + 0.69],
                        32.0,
                        slot,
                    );
                }
                true
            }
            Err(error) => {
                self.rejected += 1;
                self.consecutive += 1;
                self.work = self.world.failed_ccd_work().unwrap_or_default();
                let reason = error.to_string();
                println!(
                    "scalability-lab,rejection,tick={},cause={reason}",
                    self.world.completed_ticks()
                );
                self.error = Some(reason);
                self.playing = false;
                false
            }
        }
    }

    fn update(&mut self, input: &InputState, elapsed: Duration) {
        let key = |k| input.is_key_pressed(k);
        let mut settings = self.settings;
        let selected = PRESETS.iter().position(|&(k, _)| key(k));
        if let Some(preset) = selected {
            let policy = settings.causal;
            settings = Settings::preset(preset);
            settings.causal = policy;
        }
        let mut reset = selected.is_some() || key(Key::R);
        for (button, flag) in [
            (Key::C, &mut settings.causal),
            (Key::S, &mut settings.sensors),
            (Key::D, &mut settings.details),
            (Key::X, &mut settings.stress),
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
        if key(Key::V) {
            settings.ratio = (settings.ratio + 1) % RATIOS.len();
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
            println!("scalability-lab,play,playing={}", self.playing);
        }
        self.clock.set_paused(!self.playing);
        let manual = !self.playing && key(Key::N);
        let (plan, _) = self
            .clock
            .execute(elapsed, manual, || Ok::<_, ()>(()))
            .unwrap();
        for _ in 0..plan.planned {
            if !self.tick() {
                break;
            }
        }
        if manual {
            println!(
                "scalability-lab,manual,tick={},attempts={}",
                self.world.completed_ticks(),
                self.attempted
            );
        }
    }

    fn stats(&self) -> (f64, f64) {
        if self.samples.is_empty() {
            return (0.0, 0.0);
        }
        let mut values: Vec<_> = self.samples.iter().copied().collect();
        values.sort_unstable_by(f64::total_cmp);
        let p95 = values[(values.len() * 95).div_ceil(100) - 1];
        (values.iter().sum::<f64>() / values.len() as f64, p95)
    }

    fn finish_frame(&mut self, elapsed: Duration, update: Duration, draw: Duration) {
        self.frames.elapsed += elapsed;
        self.frames.update += update;
        self.frames.draw += draw;
        self.frames.count += 1;
        if self.frames.elapsed < Duration::from_secs(1) {
            return;
        }
        let tick = self.world.completed_ticks();
        let seconds = self.frames.elapsed.as_secs_f64();
        let frames = f64::from(self.frames.count);
        let attempted = (self.attempted - self.frames.last_attempted) as f64 / seconds;
        let committed = (tick - self.frames.last_tick) as f64 / seconds;
        let frame_ms = seconds * 1000.0 / frames;
        let update_ms = self.frames.update.as_secs_f64() * 1000.0 / frames;
        let draw_ms = self.frames.draw.as_secs_f64() * 1000.0 / frames;
        let (mean, p95) = self.stats();
        let r = self.work;
        println!(
            "scalability-lab,window,preset={},hz={},causal={},frames={},frame_ms={frame_ms:.3},update_ms={update_ms:.3},draw_ms={draw_ms:.3},attempted_hz={attempted:.2},committed_hz={committed:.2},attempts={},tick={tick},rejected={},consecutive={},recovered={},step_mean_ms={mean:.5},step_p95_ms={p95:.5},simulated_seconds={:.5},groups={},largest={},impacts={},searches={},excluded={},angular_samples={},transitions={},gaps={}",
            self.settings.preset + 1,
            RATES[self.settings.rate],
            self.settings.causal,
            self.frames.count,
            self.attempted,
            self.rejected,
            self.consecutive,
            self.recovered,
            tick as f64 / f64::from(RATES[self.settings.rate]),
            r.causal_groups,
            r.largest_causal_group,
            r.impacts,
            r.toi_tests,
            r.angular_prefix_exclusions,
            r.angular_samples,
            self.report.sensors.transitions,
            self.gaps,
        );
        self.frames = WindowSample {
            last_attempted: self.attempted,
            last_tick: tick,
            fps: frames / seconds,
            attempted,
            committed,
            ..WindowSample::default()
        };
    }
}

#[derive(Default)]
struct WindowSample {
    elapsed: Duration,
    update: Duration,
    draw: Duration,
    count: u32,
    last_attempted: u64,
    last_tick: u64,
    fps: f64,
    attempted: f64,
    committed: f64,
}

fn lanes(world: &mut PhysicsWorld2d, settings: Settings) -> Vec<BodyId> {
    let shared = settings.preset == 1;
    let count = COUNTS[settings.count];
    if shared {
        add(
            world,
            [2.7, 0.0],
            rect(0.05, (count as f64 * 0.34).max(5.0)),
            BodyMode2d::Static,
            false,
        );
    }
    let dt = world.step_config().interval_seconds();
    (0..count)
        .map(|i| {
            let y = (i as f64 - 15.5) * 0.30;
            let speed = if settings.stress { 180.0 } else { 100.0 };
            let arrival = (i % 48 + 1) as f64 / 50.0 * dt;
            let x = if shared {
                2.7
            } else {
                0.45 + (i % 4) as f64 * 1.35
            };
            if !shared {
                add(world, [x, y], rect(0.05, 0.12), BodyMode2d::Static, false);
            }
            settings.dynamic_at(world, [x - 0.17 - speed * arrival, y], speed, i)
        })
        .collect()
}

fn interactions(world: &mut PhysicsWorld2d, settings: Settings) -> Vec<BodyId> {
    let speed = if settings.stress { 270.0 } else { 160.0 };
    (0..4)
        .map(|i| {
            let y = lane_y(i);
            let x = match settings.preset {
                2 => {
                    for x in [-0.2, 0.2, 0.6] {
                        shot(world, [x, y], 0.0);
                    }
                    -0.58
                }
                3 => {
                    for x in [-0.45, 0.45] {
                        add(world, [x, y], rect(0.05, 0.55), BodyMode2d::Static, false);
                    }
                    0.0
                }
                _ => {
                    let mass = super::MassProperties2d {
                        mass: 2.0,
                        bare_inertia: 0.35,
                    };
                    let mode = BodyMode2d::Dynamic {
                        velocity: super::Velocity2d::default(),
                        mass,
                    };
                    add(world, [0.0, y], rect(0.35, 0.55), mode, false);
                    add(world, [1.45, y], rect(0.06, 0.7), BodyMode2d::Static, false);
                    -1.25
                }
            };
            settings.dynamic_at(
                world,
                [x, y + if settings.preset == 4 { 0.35 } else { 0.0 }],
                speed,
                i,
            )
        })
        .collect()
}

fn factory(world: &mut PhysicsWorld2d, settings: Settings) -> Vec<BodyId> {
    for lane in 0..4 {
        let y = lane_y(lane);
        for x in [-7.2, 7.2] {
            add(world, [x, y], rect(0.05, 1.05), BodyMode2d::Static, false);
        }
        for dy in [-1.05, 1.05] {
            add(
                world,
                [0.0, y + dy],
                rect(7.2, 0.04),
                BodyMode2d::Static,
                false,
            );
        }
        for (x, offset) in [(-2.7, 0.35), (0.2, -0.36), (4.7, 0.29)] {
            add(
                world,
                [x, y + offset],
                disk(0.20),
                BodyMode2d::Static,
                false,
            );
        }
        for x in [0.0, 2.8] {
            add(
                world,
                [x, y],
                rect(0.69, 0.04),
                moving(
                    0.0,
                    if settings.stress || settings.preset == 5 {
                        170.0
                    } else {
                        56.0
                    },
                ),
                false,
            );
        }
        add(world, [-1.7, y + 0.61], disk(0.13), moving(0.1, 0.0), false);
        if settings.sensors {
            for (x, spin, shape) in [(-3.7, 0.0, rect(0.055, 0.91)), (5.6, 35.0, rect(0.5, 0.05))] {
                let (_, mask) = add(world, [x, y], shape, moving(0.0, spin), true);
                world.set_sensor_continuous(mask, true).unwrap();
            }
        }
    }
    (0..COUNTS[settings.count])
        .map(|i| {
            let col = i / 4 % 16;
            let row = i / 64;
            let speed = if settings.stress {
                90.0
            } else {
                14.0 + (i % 11) as f64 * 2.0
            };
            settings.dynamic_at(
                world,
                [
                    -6.8 + col as f64 * 0.55,
                    lane_y(i % 4) - 0.72 + row as f64 * 0.47,
                ],
                speed,
                i,
            )
        })
        .collect()
}

fn render(lab: &Lab, hud: &mut Hud, mut d: DrawLayer2d<'_>) {
    hud.text(
        &mut d,
        [24.0, 17.0],
        29.0,
        Color::WHITE,
        "CCD scalability lab",
    );
    let hz = RATES[lab.settings.rate];
    hud.text(
        &mut d,
        [755.0, 24.0],
        16.0,
        text(),
        &format!(
            "{}  /  {}  /  {hz} Hz  /  {}% CCD",
            if lab.playing { "Running" } else { "Paused" },
            if lab.settings.causal {
                "Causal"
            } else {
                "Global"
            },
            RATIOS[lab.settings.ratio],
        ),
    );
    for (i, &(_, name)) in PRESETS.iter().enumerate() {
        let x = 24.0 + i as f32 * 126.0;
        let selected = i == lab.settings.preset;
        d.fill_rectangle(
            x,
            64.0,
            122.0,
            38.0,
            if selected { green() } else { panel() },
        );
        hud.text(
            &mut d,
            [x + 7.0, 74.0],
            13.0,
            if selected { ink() } else { text() },
            &format!("{} {name}", i + 1),
        );
    }
    d.fill_rectangle(24.0, 115.0, 778.0, 512.0, field());
    d.fill_rectangle(814.0, 115.0, 342.0, 512.0, panel());
    draw_scene(lab, &mut d);
    let (mean, p95) = lab.stats();
    let step = lab.report;
    let work = lab.work;
    let readings = [
        format!("Last attempt       {:.3} ms", lab.last),
        format!("Mean {mean:.3} ms       P95 {p95:.3} ms"),
        format!(
            "Frame {:.1} FPS       {:.2}% physics budget",
            lab.frames.fps,
            p95 * f64::from(hz) / 10.0
        ),
        format!(
            "Attempted {:.1}/s       Committed {:.1}/s",
            lab.frames.attempted, lab.frames.committed
        ),
        format!(
            "Bodies {}       Projectiles {}",
            lab.world.body_count(),
            lab.projectiles.len()
        ),
        format!(
            "Peak groups {}       Largest {}",
            lab.peak_groups, lab.largest_group
        ),
        format!("Batches {}       Impacts {}", work.advances, work.impacts),
        format!(
            "TOI searches {}       Excluded {}",
            work.toi_tests, work.angular_prefix_exclusions
        ),
        format!(
            "Angular samples {}       Causal depth {}",
            work.angular_samples, work.peak_group_advances
        ),
        format!(
            "Sensor events {}       Gaps {}",
            step.sensors.transitions, lab.gaps
        ),
        format!(
            "Rejected {}       Consecutive {}",
            lab.rejected, lab.consecutive
        ),
        format!(
            "Recovered ticks {}       Simulated {:.3} s",
            lab.recovered,
            lab.world.completed_ticks() as f64 / f64::from(hz)
        ),
        format!(
            "Sensors {}       Details {}       Stress {}",
            on(lab.settings.sensors),
            on(lab.settings.details),
            on(lab.settings.stress)
        ),
    ];
    for (i, line) in readings.iter().enumerate() {
        hud.text(
            &mut d,
            [833.0, 138.0 + i as f32 * 31.0],
            14.0,
            if i == 0 { Color::WHITE } else { text() },
            line,
        );
    }
    if let Some(error) = &lab.error {
        hud.text(&mut d, [833.0, 554.0], 13.0, amber(), error);
    }
    hud.text(&mut d, [24.0, 642.0], 14.0, text(),
        "Up/Down Count   V CCD %   F Rate   C Budget   S Sensors   D Details   X Stress   P Play/Pause   N Step   R Reset");
}

fn draw_scene(lab: &Lab, d: &mut DrawLayer2d<'_>) {
    for (id, body) in lab.world.bodies() {
        let Some(collider) = body.collider else {
            continue;
        };
        let desc = lab.world.collider(collider).unwrap().desc;
        let at = project(body.pose.position);
        if !(30.0..796.0).contains(&at[0]) || !(121.0..623.0).contains(&at[1]) {
            continue;
        }
        let color = if desc.sensor {
            green()
        } else if lab.world.body_ccd_enabled(id).unwrap() {
            amber()
        } else if body.kind == BodyKind::Dynamic {
            Color::WHITE
        } else {
            Color::rgba(0.31, 0.49, 0.63, 1.0)
        };
        d.set_transform(Transform2d::new(at.map(f64::from), -body.pose.angle, 52.0).unwrap());
        match desc.shape {
            Shape2d::Circle { radius } => d.fill_circle(0.0, 0.0, radius as f32, color),
            Shape2d::Box {
                half_extents: [x, y],
            } => {
                let (x, y) = (x as f32, y.min(4.75) as f32);
                if desc.sensor {
                    d.stroke_rectangle(-x, -y, 2.0 * x, 2.0 * y, 0.025, color);
                } else {
                    d.fill_rectangle(-x, -y, 2.0 * x, 2.0 * y, color);
                }
            }
        }
        d.reset_transform();
    }
    for &point in &lab.last_hits {
        let at = project(point);
        if (35.0..791.0).contains(&at[0]) && (126.0..618.0).contains(&at[1]) {
            d.stroke_circle(at[0], at[1], 8.0, 1.5, green());
        }
    }
}

fn run(mut window: WindowConfig, settings: Settings) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | CCD scalability lab".into();
    let presentation = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut lab = Lab::new(settings, true);
    let mut hud = Hud::new();
    run_presented(window, presentation, move |elapsed, input, frame| {
        let start = Instant::now();
        lab.update(input, elapsed);
        let draw = Instant::now();
        render(&lab, &mut hud, frame.world());
        lab.finish_frame(elapsed, draw.duration_since(start), draw.elapsed());
    })
}

pub(crate) fn launch(window: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(settings) = Settings::parse(args) else {
        eprintln!(
            "Use --preset=1..9 --count=32|64|128|256 --hz=30|60|120|240 --ccd=0|4|8|25|50|75|100 [--global|--causal] [--stress] [--sensors] [--details]"
        );
        return ExitCode::FAILURE;
    };
    crate::exit_with(run(window, settings))
}
