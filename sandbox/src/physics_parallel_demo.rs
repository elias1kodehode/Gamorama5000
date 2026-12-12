//! Release-native geometry and asynchronous prediction laboratory.

use std::ffi::OsString;
use std::process::ExitCode;

use gamorama5000_engine::physics::ccd::{CcdAdvancement2d, CcdStats, GeometryExecutor2d};
use gamorama5000_engine::physics::prediction::{
    PredictedBranch2d, PredictionExecutor2d, PredictionFailure2d, PredictionRequest2d,
    PredictionResult2d, PredictionTicket2d, PredictionTimings2d,
};

use super::{
    ApplicationError, Arc, BodyId, BodyMode2d, Camera2d, Color, DrawLayer2d, Duration,
    FixedStepScheduler, Hud, InputState, Instant, Key, PhysicsError, PhysicsWorld2d, Pose2d,
    PresentationConfig, SIZE, Shape2d, StepConfig2d, Transform2d, VecDeque, Velocity2d,
    Visibility2d, WindowConfig, add, amber, disk, field, green, ink, launch as projectile, moving,
    panel, rect, run_presented, text,
};

const WORKERS: [usize; 7] = [1, 2, 4, 8, 12, 16, 24];
const JOBS: [usize; 5] = [1, 2, 4, 8, 16];
const HORIZONS: [u16; 5] = [30, 120, 240, 480, 960];
const PRESETS: [&str; 5] = ["Rotors", "Mixed", "Lanes", "Small", "Sensors"];
type Reset = Vec<(BodyId, Pose2d, Velocity2d)>;

#[derive(Clone, Copy)]
struct Settings {
    branch: bool,
    serial: bool,
    preset: usize,
    workers: usize,
    jobs: usize,
    horizon: usize,
    automatic: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            branch: false,
            serial: false,
            preset: 0,
            workers: 3,
            jobs: 3,
            horizon: 1,
            automatic: false,
        }
    }
}

impl Settings {
    fn parse(args: impl Iterator<Item = OsString>) -> Option<Self> {
        let mut settings = Self::default();
        for arg in args {
            let arg = arg.to_str()?;
            match arg {
                "--branches" => settings.branch = true,
                "--serial" => settings.serial = true,
                "--auto" => settings.automatic = true,
                _ => {
                    let (key, value) = arg.split_once('=')?;
                    match key {
                        "--workers" => {
                            settings.workers =
                                WORKERS.iter().position(|n| n.to_string() == value)?
                        }
                        "--jobs" => {
                            settings.jobs = JOBS.iter().position(|n| n.to_string() == value)?
                        }
                        "--horizon" => {
                            settings.horizon =
                                HORIZONS.iter().position(|n| n.to_string() == value)?
                        }
                        "--preset" => {
                            settings.preset = PRESETS
                                .iter()
                                .position(|name| name.eq_ignore_ascii_case(value))?
                        }
                        _ => return None,
                    }
                }
            }
        }
        Some(settings)
    }
}

fn world() -> PhysicsWorld2d {
    let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
        gravity: [0.0; 2],
        velocity_iterations: 16,
        ..Default::default()
    })
    .unwrap();
    let mut config = world.ccd_config();
    config.advancement = CcdAdvancement2d::CausalGroups;
    world.set_ccd_config(config).unwrap();
    world.set_detailed_contact_tracking(true);
    world
}

fn geometry_scene(preset: usize) -> (PhysicsWorld2d, Reset) {
    let mut world = world();
    let count = if preset == 3 { 1 } else { 32 };
    for row in 0..count {
        let x = (f64::from(row % 8) - 3.5) * 8.0;
        let y = (f64::from(row / 8) - 1.5) * 8.0;
        if preset == 2 || (preset == 1 && row % 2 == 0) {
            add(
                &mut world,
                [x + 1.1, y],
                rect(0.05, 1.1),
                BodyMode2d::Static,
                false,
            );
            for i in 0..4 {
                let ball = projectile(
                    &mut world,
                    [x - 1.4 + f64::from(i) * 0.32, y + f64::from(i) * 0.5 - 0.75],
                    180.0,
                );
                world.set_body_ccd(ball, true).unwrap();
            }
        } else {
            add(
                &mut world,
                [x, y],
                rect(1.8, 0.03),
                moving(0.0, 260.0),
                false,
            );
            for i in 0..8 {
                let angle = 0.6 + f64::from(i) * 0.29;
                let reach = 1.15 + f64::from(i % 2) * 0.28;
                let id = projectile(
                    &mut world,
                    [x + reach * angle.cos(), y + reach * angle.sin()],
                    0.0,
                );
                let collider = world.body(id).unwrap().collider.unwrap();
                let mut desc = world.collider(collider).unwrap().desc;
                desc.shape = disk(0.075);
                desc.material.restitution = 0.8;
                world.edit_collider(collider, desc).unwrap();
                world.set_body_ccd(id, true).unwrap();
            }
        }
        if preset == 4 {
            let (_, sensor) = add(
                &mut world,
                [x - 2.0, y - 1.9],
                rect(0.06, 0.3),
                BodyMode2d::Static,
                true,
            );
            world.set_sensor_continuous(sensor, true).unwrap();
            add(
                &mut world,
                [x - 2.5, y - 1.9],
                disk(0.1),
                moving(44.0, 0.0),
                false,
            );
        }
    }
    let reset = world
        .bodies()
        .filter(|(_, b)| b.kind != gamorama5000_engine::physics::BodyKind::Static)
        .map(|(id, b)| (id, b.pose, b.velocity))
        .collect();
    (world, reset)
}

fn branch_scene() -> PhysicsWorld2d {
    let mut world = world();
    let ys = [-6.0, -2.0, 2.0, 6.0];
    for (row, y) in ys.into_iter().enumerate() {
        for x in [-15.0, 15.0] {
            add(
                &mut world,
                [x, y],
                rect(0.06, 1.7),
                BodyMode2d::Static,
                false,
            );
        }
        for offset in [-1.7, 1.7] {
            add(
                &mut world,
                [0.0, y + offset],
                rect(15.0, 0.05),
                BodyMode2d::Static,
                false,
            );
        }
        for x in [-7.5, -0.4, 6.6] {
            add(
                &mut world,
                [x, y + 0.30],
                disk(0.28),
                BodyMode2d::Static,
                false,
            );
        }
        add(
            &mut world,
            [3.1, y - 0.9],
            rect(0.65, 0.05),
            moving(0.0, 52.0),
            false,
        );
        let (_, gate) = add(
            &mut world,
            [-3.5, y],
            rect(0.06, 1.39),
            BodyMode2d::Static,
            true,
        );
        world.set_sensor_continuous(gate, true).unwrap();
        if row != 2 {
            let ball = projectile(&mut world, [-12.0, y + 0.52], 29.0 + row as f64 * 2.0);
            world.set_body_ccd(ball, true).unwrap();
        }
    }
    // Extra factory lanes share the simulated world and lie beyond this
    // view. The live simulation and each prediction do the same work.
    for lane in 0..24 {
        let y = 20.0 + f64::from(lane) * 6.0;
        for x in [-8.0, 8.0] {
            add(
                &mut world,
                [x, y],
                rect(0.05, 1.7),
                BodyMode2d::Static,
                false,
            );
        }
        add(&mut world, [0.0, y], disk(0.22), BodyMode2d::Static, false);
        add(
            &mut world,
            [2.0, y],
            rect(0.65, 0.04),
            moving(0.0, 49.0),
            false,
        );
        let ball = projectile(&mut world, [-6.0, y + 1.1], 22.0);
        world.set_body_ccd(ball, true).unwrap();
    }
    world
}

fn project([x, y]: [f64; 2], scale: f64) -> [f32; 2] {
    [413.0 + (x * scale) as f32, 376.0 - (y * scale) as f32]
}

struct Lab {
    settings: Settings,
    world: PhysicsWorld2d,
    reset: Reset,
    clock: FixedStepScheduler,
    geometry: Option<GeometryExecutor2d>,
    executor: Option<PredictionExecutor2d>,
    pending: Vec<PredictionTicket2d>,
    path: Vec<Pose2d>,
    step_wall: VecDeque<f64>,
    frame_wall: VecDeque<f64>,
    latency: VecDeque<f64>,
    stats: CcdStats,
    dispatch: f64,
    wait: f64,
    sensors: usize,
    completed: u64,
    stale: u64,
    cancelled: u64,
    refused: u64,
    rejected: u64,
    revision: u64,
    shown_job: u64,
    submitted_at: u64,
    auto_time: Duration,
    clock_window: Duration,
    tick_window: u64,
    app_window: Duration,
    achieved: f64,
    main_ms: f64,
    submit_ms: f64,
    poll_ms: f64,
    frames: u32,
    halted: bool,
    message: String,
}

impl Lab {
    fn new(settings: Settings) -> Self {
        let (world, reset) = if settings.branch {
            (branch_scene(), Vec::new())
        } else {
            geometry_scene(settings.preset)
        };
        let capacity = WORKERS[settings.workers];
        let geometry = (!settings.serial && !settings.branch)
            .then(|| GeometryExecutor2d::new(capacity).unwrap());
        let executor = (!settings.serial && settings.branch)
            .then(|| PredictionExecutor2d::new(capacity, 16).unwrap());
        println!(
            "parallel-lab,select,branch={},serial={},preset={},workers={},jobs={},horizon={},auto={}",
            settings.branch,
            settings.serial,
            settings.preset,
            capacity,
            JOBS[settings.jobs],
            HORIZONS[settings.horizon],
            settings.automatic
        );
        Self {
            settings,
            world,
            reset,
            clock: FixedStepScheduler::new(60, 4).unwrap(),
            geometry,
            executor,
            pending: Vec::new(),
            path: Vec::new(),
            step_wall: VecDeque::new(),
            frame_wall: VecDeque::new(),
            latency: VecDeque::new(),
            stats: CcdStats::default(),
            dispatch: 0.0,
            wait: 0.0,
            sensors: 0,
            completed: 0,
            stale: 0,
            cancelled: 0,
            refused: 0,
            rejected: 0,
            revision: 0,
            shown_job: 0,
            submitted_at: 0,
            auto_time: Duration::ZERO,
            clock_window: Duration::ZERO,
            tick_window: 0,
            app_window: Duration::ZERO,
            achieved: 0.0,
            main_ms: 0.0,
            submit_ms: 0.0,
            poll_ms: 0.0,
            frames: 0,
            halted: false,
            message: String::new(),
        }
    }

    fn tick(&mut self) {
        for &(id, pose, velocity) in &self.reset {
            self.world.teleport(id, pose).unwrap();
            self.world.set_velocity(id, velocity).unwrap();
        }
        let started = Instant::now();
        let result = if let Some(pool) = &mut self.geometry {
            self.world.step_with_geometry_profiled(pool)
        } else {
            self.world.step_profiled()
        };
        record(
            &mut self.step_wall,
            started.elapsed().as_secs_f64() * 1000.0,
        );
        match result {
            Ok((report, timing)) => {
                self.stats = report.ccd;
                self.sensors = report.sensors.transitions;
                self.dispatch = timing.ccd.parallel.dispatch.as_secs_f64() * 1e3;
                self.wait = timing.ccd.parallel.wait.as_secs_f64() * 1e3;
            }
            Err(error) => {
                self.rejected += 1;
                self.halted = true;
                self.message = error.to_string();
            }
        }
    }

    fn submit(&mut self) {
        let started = Instant::now();
        let image = Arc::new(self.world.capture_snapshot().unwrap());
        let source_tick = image.info().tick;
        let request = PredictionRequest2d {
            horizon: HORIZONS[self.settings.horizon],
            scene_revision: self.revision,
            input_revision: self.submitted_at,
        };
        let jobs = JOBS[self.settings.jobs];
        self.submitted_at += 1;
        println!(
            "parallel-lab,submit,source_tick={source_tick},jobs={jobs},rev={}",
            self.revision
        );
        for i in 0..jobs {
            let speed = 54.0 + i as f64 * 1.2;
            if let Some(executor) = &mut self.executor {
                match executor.submit_snapshot(Arc::clone(&image), request, move |branch| {
                    Ok(Some(launch(&mut branch.world, speed)))
                }) {
                    Ok(ticket) => self.pending.push(ticket),
                    Err(error) => {
                        self.refused += 1;
                        self.message = error.to_string();
                    }
                }
            } else {
                let t = Instant::now();
                let result = (|| {
                    let mut branch = image.fork()?;
                    let id = launch(&mut branch.world, speed);
                    let mut trajectory = Vec::new();
                    trajectory.push(branch.world.body(id)?.pose);
                    for _ in 0..request.horizon {
                        branch.world.step()?;
                        trajectory.push(branch.world.body(id)?.pose);
                    }
                    Ok::<_, PhysicsError>(PredictedBranch2d { branch, trajectory })
                })();
                match result {
                    Ok(predicted) => {
                        self.completed += 1;
                        self.path = predicted.trajectory;
                        record(&mut self.latency, t.elapsed().as_secs_f64() * 1000.0);
                    }
                    Err(error) => self.message = error.to_string(),
                }
            }
        }
        self.message = format!("Source tick {source_tick}   Revision {}", self.revision);
        self.submit_ms = started.elapsed().as_secs_f64() * 1e3;
    }

    fn poll(&mut self) {
        let started = Instant::now();
        let mut index = 0;
        while index < self.pending.len() {
            match self.pending[index].try_take() {
                Ok(Some(result)) => {
                    self.pending.swap_remove(index);
                    self.result(result);
                }
                Ok(None) => index += 1,
                Err(error) => {
                    self.pending.swap_remove(index);
                    self.message = error.to_string();
                }
            }
        }
        self.poll_ms = started.elapsed().as_secs_f64() * 1e3;
    }

    fn result(&mut self, result: PredictionResult2d) {
        let PredictionTimings2d { total, .. } = result.timings;
        record(&mut self.latency, total.as_secs_f64() * 1000.0);
        match result.outcome {
            Ok(predicted) => {
                self.completed += 1;
                let current = result.job.request.scene_revision == self.revision
                    && result.job.id > self.shown_job;
                if current {
                    self.shown_job = result.job.id;
                    self.path = predicted.trajectory;
                    self.message = format!(
                        "Prediction {} from tick {}",
                        result.job.id, result.job.source_tick
                    );
                } else {
                    self.stale += 1;
                }
                println!(
                    "parallel-lab,completion,id={},stale={},latency_ms={:.3}",
                    result.job.id,
                    !current,
                    total.as_secs_f64() * 1000.0
                );
            }
            Err(PredictionFailure2d::Cancelled) => {
                self.cancelled += 1;
                println!("parallel-lab,cancelled,id={}", result.job.id);
            }
            Err(error) => {
                self.message = error.to_string();
                println!("parallel-lab,error,id={},cause={error}", result.job.id);
            }
        }
    }

    fn update(&mut self, input: &InputState, elapsed: Duration) {
        let key = |k| input.is_key_pressed(k);
        let mut next = self.settings;
        let mut reset = key(Key::R);
        for (button, mode) in [(Key::G, false), (Key::B, true)] {
            if key(button) {
                next.branch = mode;
                reset = true;
            }
        }
        if key(Key::W) {
            next.workers = (next.workers + 1) % WORKERS.len();
            reset = true;
        }
        if key(Key::S) {
            next.serial = !next.serial;
            reset = true;
        }
        for (preset, button) in [
            Key::Digit1,
            Key::Digit2,
            Key::Digit3,
            Key::Digit4,
            Key::Digit5,
        ]
        .into_iter()
        .enumerate()
        {
            if key(button) {
                next.preset = preset;
                reset = true;
            }
        }
        if reset {
            let clock = Instant::now();
            self.pending.clear();
            drop(self.geometry.take());
            drop(self.executor.take());
            let shutdown = clock.elapsed();
            *self = Self::new(next);
            println!("parallel-lab,replace,shutdown_ns={}", shutdown.as_nanos());
        }
        record(&mut self.frame_wall, elapsed.as_secs_f64() * 1e3);
        if self.settings.branch {
            if key(Key::J) {
                self.settings.jobs = (self.settings.jobs + 1) % JOBS.len();
            }
            if key(Key::H) {
                self.settings.horizon = (self.settings.horizon + 1) % HORIZONS.len();
            }
            if key(Key::T) {
                self.revision += 1;
                self.path.clear();
                println!("parallel-lab,revision,value={}", self.revision);
            }
            if key(Key::X) {
                for ticket in &self.pending {
                    ticket.cancel();
                }
                println!("parallel-lab,cancel,pending={}", self.pending.len());
            }
            if key(Key::A) {
                self.settings.automatic = !self.settings.automatic;
            }
            self.poll();
            self.auto_time += elapsed;
            if key(Key::N)
                || (self.settings.automatic && self.auto_time >= Duration::from_millis(160))
            {
                self.auto_time = Duration::ZERO;
                self.submit();
            }
        }
        let (due, _) = self
            .clock
            .execute(elapsed, false, || Ok::<_, ()>(()))
            .unwrap();
        for _ in 0..due.planned {
            if self.halted {
                break;
            }
            self.tick();
        }
    }

    fn frame(&mut self, elapsed: Duration, main: Duration, draw: Duration) {
        self.clock_window += elapsed;
        self.app_window += main;
        self.frames += 1;
        if self.clock_window < Duration::from_secs(1) {
            return;
        }
        let tick = self.world.completed_ticks();
        self.achieved =
            tick.saturating_sub(self.tick_window) as f64 / self.clock_window.as_secs_f64();
        self.main_ms = self.app_window.as_secs_f64() * 1e3 / f64::from(self.frames);
        let (mean, p95) = summary(&self.step_wall);
        println!(
            "parallel-lab,window,branch={},serial={},preset={},workers={},window_seconds={:.4},tick={tick},committed_hz={:.3},step_mean_ms={mean:.4},step_p95_ms={p95:.4},frame_p95_ms={:.4},main_ms={:.4},draw_last_ms={:.4},candidates={},samples={},tasks={},dispatch_ms={:.4},wait_ms={:.4},completed={},stale={},cancelled={},refused={},rejected={},queued={},pending={},prediction_p95_ms={:.4},submit_ms={:.4},poll_ms={:.4}",
            self.settings.branch,
            self.settings.serial,
            self.settings.preset,
            WORKERS[self.settings.workers],
            self.clock_window.as_secs_f64(),
            self.achieved,
            summary(&self.frame_wall).1,
            self.main_ms,
            draw.as_secs_f64() * 1e3,
            self.stats.candidates,
            self.stats.angular_samples,
            self.stats.parallel.tasks,
            self.dispatch,
            self.wait,
            self.completed,
            self.stale,
            self.cancelled,
            self.refused,
            self.rejected,
            self.queued(),
            self.pending.len(),
            summary(&self.latency).1,
            self.submit_ms,
            self.poll_ms
        );
        self.clock_window = Duration::ZERO;
        self.app_window = Duration::ZERO;
        self.tick_window = tick;
        self.frames = 0;
    }

    fn queued(&self) -> usize {
        self.executor
            .as_ref()
            .map_or(0, |pool| pool.storage().queued)
    }
}

fn launch(world: &mut PhysicsWorld2d, speed: f64) -> BodyId {
    let id = projectile(world, [-12.5, 1.75], speed);
    world.set_body_ccd(id, true).unwrap();
    id
}

fn record(values: &mut VecDeque<f64>, next: f64) {
    if values.len() == 180 {
        values.pop_front();
    }
    values.push_back(next);
}

fn summary(values: &VecDeque<f64>) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let mut sorted: Vec<_> = values.iter().copied().collect();
    sorted.sort_unstable_by(f64::total_cmp);
    (
        sorted.iter().sum::<f64>() / sorted.len() as f64,
        sorted[(sorted.len() * 95).div_ceil(100) - 1],
    )
}

fn scene(lab: &Lab, d: &mut DrawLayer2d<'_>) {
    let scale = if lab.settings.branch { 16.5 } else { 12.5 };
    for (id, state) in lab.world.bodies() {
        let desc = lab.world.collider(state.collider.unwrap()).unwrap().desc;
        let at = project(state.pose.position, scale);
        if !(28.0..796.0).contains(&at[0]) || !(125.0..620.0).contains(&at[1]) {
            continue;
        }
        let color = if desc.sensor {
            green()
        } else if lab.world.body_ccd_enabled(id).unwrap() {
            amber()
        } else {
            Color::rgba(0.25, 0.50, 0.68, 1.0)
        };
        d.set_transform(Transform2d::new(at.map(f64::from), -state.pose.angle, scale).unwrap());
        match desc.shape {
            Shape2d::Circle { radius } => d.fill_circle(0.0, 0.0, radius as f32, color),
            Shape2d::Box {
                half_extents: [x, y],
            } => {
                let (x, y) = (x as f32, y as f32);
                if desc.sensor {
                    d.stroke_rectangle(-x, -y, 2.0 * x, 2.0 * y, 0.035, color);
                } else {
                    d.fill_rectangle(-x, -y, 2.0 * x, 2.0 * y, color);
                }
            }
        }
        d.reset_transform();
    }
    for poses in lab.path.windows(2) {
        let a = project(poses[0].position, scale);
        let b = project(poses[1].position, scale);
        if [a, b]
            .into_iter()
            .all(|[x, y]| (28.0..796.0).contains(&x) && (125.0..620.0).contains(&y))
        {
            d.draw_line(a, b, 2.3, green());
        }
    }
}

fn draw(lab: &Lab, hud: &mut Hud, mut d: DrawLayer2d<'_>) {
    hud.text(
        &mut d,
        [24.0, 16.0],
        29.0,
        Color::WHITE,
        "Parallel physics lab",
    );
    for (i, (label, active)) in [
        ("G  Geometry", !lab.settings.branch),
        ("B  Predictions", lab.settings.branch),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 24.0 + 174.0 * i as f32;
        d.fill_rectangle(x, 65.0, 166.0, 37.0, if active { green() } else { panel() });
        hud.text(
            &mut d,
            [x + 10.0, 73.0],
            16.0,
            if active { ink() } else { text() },
            label,
        );
    }
    hud.text(
        &mut d,
        [746.0, 24.0],
        16.0,
        text(),
        &format!(
            "{} execution   /   {} configured workers",
            if lab.settings.serial {
                "Serial"
            } else {
                "Parallel"
            },
            WORKERS[lab.settings.workers]
        ),
    );
    d.fill_rectangle(24.0, 115.0, 778.0, 512.0, field());
    d.fill_rectangle(814.0, 115.0, 342.0, 512.0, panel());
    scene(lab, &mut d);
    let (mean, p95) = summary(&lab.step_wall);
    let mut lines = vec![
        format!("Step mean {mean:.3} ms   P95 {p95:.3} ms"),
        format!(
            "Frame P95 {:.2} ms   Main {:.2} ms",
            summary(&lab.frame_wall).1,
            lab.main_ms
        ),
        format!("Committed {:.1} ticks/s", lab.achieved),
        format!(
            "Tick {}   Rejected {}",
            lab.world.completed_ticks(),
            lab.rejected
        ),
    ];
    if lab.settings.branch {
        lines.extend([
            format!(
                "{} jobs   {} tick horizon",
                JOBS[lab.settings.jobs], HORIZONS[lab.settings.horizon]
            ),
            format!("Queued {}   Pending {}", lab.queued(), lab.pending.len()),
            format!("Completed {}   Stale {}", lab.completed, lab.stale),
            format!("Cancelled {}   Queue full {}", lab.cancelled, lab.refused),
            format!("Prediction P95 {:.2} ms", summary(&lab.latency).1),
            format!(
                "Submit {:.2} ms   Poll {:.2} ms",
                lab.submit_ms, lab.poll_ms
            ),
            format!("Scene revision {}", lab.revision),
        ]);
    } else {
        lines.extend([
            format!(
                "{}   Bodies {}",
                PRESETS[lab.settings.preset],
                lab.world.body_count()
            ),
            format!(
                "Candidates {}   Angular searches {}",
                lab.stats.candidates, lab.stats.angular_tests
            ),
            format!(
                "Angular samples {}   Impacts {}",
                lab.stats.angular_samples, lab.stats.impacts
            ),
            format!(
                "Worker pairs {}   Waves {}",
                lab.stats.parallel.tasks, lab.stats.parallel.waves
            ),
            format!("Dispatch {:.3} ms   Wait {:.3} ms", lab.dispatch, lab.wait),
            format!("Sensor transitions {}", lab.sensors),
        ]);
    }
    for (i, line) in lines.iter().enumerate() {
        hud.text(&mut d, [832.0, 139.0 + i as f32 * 33.0], 15.0, text(), line);
    }
    if !lab.message.is_empty() {
        hud.text(&mut d, [832.0, 493.0], 13.0, green(), &lab.message);
    }
    let keys = if lab.settings.branch {
        "N Submit   J Jobs   H Horizon   T Invalidate   X Cancel   A Repeat   S Serial   W Workers   R Reset"
    } else {
        "1 Rotors   2 Mixed   3 Lanes   4 Small   5 Sensors   S Serial   W Workers   R Reset"
    };
    hud.text(&mut d, [24.0, 642.0], 14.0, text(), keys);
}

pub(crate) fn launch_lab(window: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(settings) = Settings::parse(args) else {
        eprintln!(
            "Use --physics-parallel [--branches] [--serial] [--workers=N] [--jobs=N] [--horizon=N] [--preset=rotors|mixed|lanes|small|sensors] [--auto]"
        );
        return ExitCode::FAILURE;
    };
    crate::exit_with(run(window, settings))
}

fn run(mut window: WindowConfig, settings: Settings) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Parallel physics lab".into();
    let presentation = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0.0, 1.0).unwrap(),
        background: ink(),
    };
    let mut lab = Lab::new(settings);
    let mut hud = Hud::new();
    run_presented(window, presentation, move |elapsed, input, frame| {
        let started = Instant::now();
        lab.update(input, elapsed);
        let drawing = Instant::now();
        draw(&lab, &mut hud, frame.world());
        lab.frame(elapsed, drawing.duration_since(started), drawing.elapsed());
    })
}
