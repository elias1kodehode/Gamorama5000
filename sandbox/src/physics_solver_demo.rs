//! Native visualization of the components formed by prepared solver groups.

#[path = "../../experiments/physics-parallel-solver/fixtures.rs"]
mod fixtures;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::process::ExitCode;

use fixtures::{SCENES, Scene};
use gamorama5000_engine::physics::{PhysicsExecutionConfig2d, PhysicsExecutor2d, StepTimings};

use super::{
    ApplicationError, BodyId, Camera2d, Color, DrawLayer2d, Duration, FixedStepScheduler, Hud,
    InputState, Instant, Key, PresentationConfig, SIZE, Shape2d, StepReport, Transform2d, VecDeque,
    Visibility2d, WindowConfig, amber, field, green, ink, panel, run_presented, text,
};

const KEYS: [Key; 9] = [
    Key::Digit1,
    Key::Digit2,
    Key::Digit3,
    Key::Digit4,
    Key::Digit5,
    Key::Digit6,
    Key::Digit7,
    Key::Digit8,
    Key::Digit9,
];
const LABELS: [&str; 9] = [
    "Independent stacks",
    "Small islands",
    "Connected pile",
    "Uneven islands",
    "Shared floor",
    "Moving support",
    "Simultaneous impact lanes",
    "CCD with sensors",
    "Rotational impact grid",
];
const WORKERS: [usize; 7] = [1, 2, 4, 8, 12, 16, 24];
const COUNTS: [usize; 6] = [32, 64, 128, 256, 512, 1024];
const RATES: [u32; 4] = [30, 60, 120, 240];
const HEIGHTS: [usize; 4] = [1, 4, 8, 12];

#[derive(Clone, Copy)]
struct Settings {
    scene: usize,
    workers: usize,
    count: usize,
    height: usize,
    rate: usize,
    geometry: bool,
    solver: bool,
}

impl Settings {
    fn parse(args: impl Iterator<Item = OsString>) -> Option<Self> {
        let mut s = Self {
            scene: 0,
            workers: 3,
            count: 3,
            height: 2,
            rate: 1,
            solver: true,
            geometry: false,
        };
        for arg in args {
            let arg = arg.to_str()?;
            match arg {
                "--geometry" => s.geometry = true,
                "--serial" => s.solver = false,
                _ => {
                    let (key, value) = arg.split_once('=')?;
                    match key {
                        "--preset" => s.scene = SCENES.iter().position(|name| *name == value)?,
                        "--workers" => {
                            s.workers = WORKERS.iter().position(|n| n.to_string() == value)?
                        }
                        "--count" => {
                            s.count = COUNTS.iter().position(|n| n.to_string() == value)?
                        }
                        "--hz" => s.rate = RATES.iter().position(|n| n.to_string() == value)?,
                        "--height" => {
                            s.height = HEIGHTS.iter().position(|n| n.to_string() == value)?
                        }
                        _ => return None,
                    }
                }
            }
        }
        Some(s)
    }

    fn config(self) -> PhysicsExecutionConfig2d {
        PhysicsExecutionConfig2d {
            angular_geometry: self.geometry,
            velocity_islands: self.solver,
        }
    }

    fn scene(self) -> Result<Scene, gamorama5000_engine::physics::PhysicsError> {
        Scene::new(
            SCENES[self.scene],
            COUNTS[self.count],
            HEIGHTS[self.height],
            RATES[self.rate],
            16,
        )
    }

    fn pool(self) -> std::io::Result<PhysicsExecutor2d> {
        let mut pool = PhysicsExecutor2d::new(WORKERS[self.workers], self.config())?;
        pool.set_island_inspection(true);
        Ok(pool)
    }
}

struct Lab {
    settings: Settings,
    world: Scene,
    worker: PhysicsExecutor2d,
    scheduler: FixedStepScheduler,
    report: StepReport,
    times: StepTimings,
    steps: VecDeque<f64>,
    frames: VecDeque<f64>,
    window: Duration,
    committed: u64,
    achieved: f64,
    rejected: u64,
    message: String,
}

impl Lab {
    fn new(settings: Settings) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            settings,
            world: settings.scene()?,
            worker: settings.pool()?,
            scheduler: FixedStepScheduler::new(RATES[settings.rate], 8)?,
            report: StepReport::default(),
            times: StepTimings::default(),
            steps: VecDeque::new(),
            frames: VecDeque::new(),
            window: Duration::ZERO,
            committed: 0,
            achieved: 0.,
            rejected: 0,
            message: String::new(),
        })
    }

    fn selection(&self, action: &str) {
        let s = self.settings;
        println!(
            "solver-lab,select,action={action},preset={},count={},height={},hz={},workers={},geometry={},solver={},paused={},tick={}",
            SCENES[s.scene],
            COUNTS[s.count],
            HEIGHTS[s.height],
            RATES[s.rate],
            WORKERS[s.workers],
            s.geometry,
            s.solver,
            self.scheduler.is_paused(),
            self.world.world.completed_ticks()
        );
    }

    fn update(&mut self, input: &InputState, elapsed: Duration) {
        let key = |k| input.is_key_pressed(k);
        let mut next = self.settings;
        let mut action = "";
        if let Some(i) = KEYS.iter().position(|&k| key(k)) {
            next.scene = i;
            action = "preset";
        } else if key(Key::B) || key(Key::C) {
            next.count = (next.count + 1) % COUNTS.len();
            action = "count";
        } else if key(Key::H) {
            next.height = (next.height + 1) % HEIGHTS.len();
            action = "height";
        } else if key(Key::F) {
            next.rate = (next.rate + 1) % RATES.len();
            action = "frequency";
        } else if key(Key::R) {
            action = "reset";
        }
        if !action.is_empty() {
            match next.scene() {
                Ok(scene) => {
                    self.settings = next;
                    self.world = scene;
                    self.worker.set_island_inspection(true);
                    self.scheduler = FixedStepScheduler::new(RATES[next.rate], 8).unwrap();
                    self.steps.clear();
                    self.report = StepReport::default();
                    self.times = StepTimings::default();
                    self.rejected = 0;
                    self.message.clear();
                    self.selection(action);
                }
                Err(error) => self.message = error.to_string(),
            }
        }
        if key(Key::W) {
            next = self.settings;
            next.workers = (next.workers + 1) % WORKERS.len();
            match next.pool() {
                Ok(pool) => {
                    self.settings = next;
                    let old = std::mem::replace(&mut self.worker, pool);
                    let start = Instant::now();
                    drop(old);
                    println!("solver-lab,shutdown,ns={}", start.elapsed().as_nanos());
                    self.selection("workers");
                }
                Err(error) => self.message = error.to_string(),
            }
        }
        if key(Key::G) || key(Key::S) {
            self.settings.geometry ^= key(Key::G);
            self.settings.solver ^= key(Key::S);
            self.worker.set_config(self.settings.config());
            self.selection("mode");
        }
        if key(Key::P) {
            self.scheduler.set_paused(!self.scheduler.is_paused());
            self.selection("pause");
        }
        let manual = self.scheduler.is_paused() && key(Key::Space);
        let tick = || {
            self.world.prepare_tick()?;
            let (report, times) = self
                .world
                .world
                .step_with_executor_profiled(&mut self.worker)?;
            self.report = report;
            self.times = times;
            record(&mut self.steps, ms(times.total));
            Ok::<_, gamorama5000_engine::physics::PhysicsError>(())
        };
        let (schedule, error) = self.scheduler.execute(elapsed, manual, tick).unwrap();
        self.committed += u64::from(schedule.completed);
        if manual {
            self.selection("single");
        }
        if let Some(error) = error {
            self.rejected += 1;
            self.scheduler.set_paused(true);
            self.message = error.to_string();
            println!("solver-lab,rejection,reason={error}");
        }
        record(&mut self.frames, ms(elapsed));
        self.window += elapsed;
        if self.window >= Duration::from_secs(1) {
            self.achieved = self.committed as f64 / self.window.as_secs_f64();
            let (mean, p95) = distribution(&self.steps);
            let r = &self.report;
            println!(
                "solver-lab,window,preset={},count={},height={},workers={},geometry={},solver={},tick={},hz={:.2},step_mean={mean:.4},step_p95={p95:.4},frame_p95={:.4},islands={},largest={},points={},batches={},fallback={},geometry_tasks={},solve_ms={:.4},graph_ms={:.4},dispatch_ms={:.4},rejected={}",
                SCENES[self.settings.scene],
                COUNTS[self.settings.count],
                HEIGHTS[self.settings.height],
                WORKERS[self.settings.workers],
                self.settings.geometry,
                self.settings.solver,
                self.world.world.completed_ticks(),
                self.achieved,
                distribution(&self.frames).1,
                r.solver.islands + r.ccd.solver.islands,
                r.solver
                    .largest_island_bodies
                    .max(r.ccd.solver.largest_island_bodies),
                r.prepared_points,
                r.solver.batches + r.ccd.solver.batches,
                r.solver.fallbacks + r.ccd.solver.fallbacks,
                r.ccd.parallel.tasks,
                ms(self.times.velocity + self.times.ccd.velocity_solve),
                ms(self.times.solver.graph + self.times.ccd.solver.graph),
                ms(self.times.solver.dispatch + self.times.ccd.solver.dispatch),
                self.rejected
            );
            self.window = Duration::ZERO;
            self.committed = 0;
        }
    }
}

fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1000.
}

fn record(entries: &mut VecDeque<f64>, value: f64) {
    if entries.len() == 240 {
        entries.pop_front();
    }
    entries.push_back(value);
}

fn distribution(entries: &VecDeque<f64>) -> (f64, f64) {
    let mut samples: Vec<_> = entries.iter().copied().collect();
    if samples.is_empty() {
        return (0., 0.);
    }
    samples.sort_unstable_by(f64::total_cmp);
    (
        samples.iter().sum::<f64>() / samples.len() as f64,
        samples[(samples.len() * 95).div_ceil(100) - 1],
    )
}

fn draw(lab: &Lab, hud: &mut Hud, mut d: DrawLayer2d<'_>) {
    d.fill_rectangle(24., 104., 760., 510., field());
    d.fill_rectangle(802., 104., 354., 510., panel());
    hud.text(
        &mut d,
        [24., 19.],
        31.,
        Color::WHITE,
        "Constraint island lab",
    );
    hud.text(&mut d, [25., 65.], 17., text(), LABELS[lab.settings.scene]);
    hud.text(
        &mut d,
        [802., 37.],
        15.,
        text(),
        &format!(
            "Geometry {}   /   Solver {}   /   {} workers",
            mode(lab.settings.geometry),
            mode(lab.settings.solver),
            WORKERS[lab.settings.workers]
        ),
    );
    draw_components(lab, hud, &mut d);

    let r = &lab.report;
    let t = &lab.times;
    let (mean, p95) = distribution(&lab.steps);
    let batches = r.solver.batches + r.ccd.solver.batches;
    let rows = [
        format!(
            "Bodies {}   /   {} Hz target",
            r.bodies, RATES[lab.settings.rate]
        ),
        format!(
            "Islands {}   Largest {} bodies",
            r.solver.islands + r.ccd.solver.islands,
            r.solver
                .largest_island_bodies
                .max(r.ccd.solver.largest_island_bodies)
        ),
        format!(
            "Last graph {} groups   {} points",
            lab.worker.inspected_contacts().len(),
            lab.worker
                .inspected_contacts()
                .iter()
                .map(|g| g.points)
                .sum::<usize>()
        ),
        format!(
            "Worker batches {batches}   Serial stages {}",
            r.solver.fallbacks + r.ccd.solver.fallbacks
        ),
        format!(
            "Velocity solve {:.3} ms",
            ms(t.velocity + t.ccd.velocity_solve)
        ),
        format!(
            "Build {:.3} ms   Dispatch {:.3} ms",
            ms(t.solver.graph + t.ccd.solver.graph),
            ms(t.solver.dispatch + t.ccd.solver.dispatch)
        ),
        format!("Step mean {mean:.3} ms   P95 {p95:.3} ms"),
        format!(
            "Frame P95 {:.2} ms   {:.1} committed/s",
            distribution(&lab.frames).1,
            lab.achieved
        ),
        format!(
            "Tick {}   Rejected {}",
            lab.world.world.completed_ticks(),
            lab.rejected
        ),
        format!(
            "Impacts {}   Angular worker pairs {}",
            r.ccd.impacts, r.ccd.parallel.tasks
        ),
    ];
    for (i, line) in rows.iter().enumerate() {
        hud.text(&mut d, [822., 126. + i as f32 * 34.], 15., text(), line);
    }
    let status = if lab.message.is_empty() {
        if lab.scheduler.is_paused() {
            "Paused"
        } else {
            "Running"
        }
    } else {
        &lab.message
    };
    hud.text(&mut d, [822., 491.], 15., green(), status);
    hud.text(
        &mut d,
        [24., 625.],
        14.,
        text(),
        "1–9 Scene   B Bodies / C Stacks   H Height   F Rate   W Workers   G Geometry   S Solver",
    );
    hud.text(
        &mut d,
        [24., 649.],
        14.,
        text(),
        "P Pause   Space Step   R Reset   |   Numbered dot = island   Line = prepared contact",
    );
}

fn mode(parallel: bool) -> &'static str {
    if parallel { "parallel" } else { "serial" }
}

fn draw_components(lab: &Lab, hud: &mut Hud, d: &mut DrawLayer2d<'_>) {
    let world = &lab.world.world;
    let s = lab.settings;
    let is_ccd = s.scene >= 6;
    let rotors = (s.scene == 8).then(|| {
        let count = COUNTS[s.count];
        let columns = count.isqrt().max(1);
        let rows = count.div_ceil(columns);
        let extent = [
            5.2 * columns.saturating_sub(1) as f64,
            5.2 * rows.saturating_sub(1) as f64,
        ];
        (
            extent.map(|v| v * 0.5),
            (700.0 / (extent[0] + 4.5)).min(444.0 / (extent[1] + 4.5)),
        )
    });
    let scale = if s.scene == 8 {
        rotors.unwrap().1
    } else if s.scene == 2 {
        24.
    } else if is_ccd {
        18.
    } else {
        30.
    };
    let project = |[x, y]: [f64; 2]| {
        let [center_x, center_y] = rotors.map_or([0.0; 2], |(center, _)| center);
        [
            (404. + scale * (x - center_x)) as f32,
            (if is_ccd { 355. } else { 570. } - scale * (y - center_y)) as f32,
        ]
    };
    let visible = |[x, y]: [f32; 2]| (41. ..767.).contains(&x) && (124. ..591.).contains(&y);
    let components: HashMap<_, _> = lab
        .worker
        .inspected_islands()
        .iter()
        .map(|b| (b.body, b.island))
        .collect();
    let mut labels = HashSet::new();
    let positions: HashMap<BodyId, _> = world
        .bodies()
        .map(|(id, b)| (id, project(b.pose.position)))
        .collect();
    let palette = [
        green(),
        amber(),
        Color::rgba(0.39, 0.64, 0.94, 1.),
        Color::rgba(0.79, 0.63, 0.91, 1.),
    ];
    if s.scene <= 5 {
        d.draw_line(
            [40., 570.],
            [768., 570.],
            1.,
            Color::rgba(0.54, 0.62, 0.69, 1.),
        );
    }
    for (id, b) in world.bodies() {
        let at = positions[&id];
        let Some(cid) = b.collider else {
            continue;
        };
        let desc = world.collider(cid).unwrap().desc;
        if !visible(at) || (b.mass.is_none() && s.scene != 8) {
            continue;
        }
        let color = components
            .get(&id)
            .map_or(text(), |&index| palette[index % palette.len()]);
        d.set_transform(Transform2d::new(at.map(f64::from), -b.pose.angle, scale).unwrap());
        match desc.shape {
            Shape2d::Box {
                half_extents: [x, y],
            } => d.stroke_rectangle(
                -x as f32,
                -y as f32,
                2. * x as f32,
                2. * y as f32,
                0.055,
                color,
            ),
            Shape2d::Circle { radius } => d.fill_circle(0., 0., radius as f32, color),
        }
        d.reset_transform();
        if let Some(&index) = components.get(&id)
            && labels.insert(index)
        {
            d.fill_circle(at[0], at[1], 5., color);
            hud.text(
                d,
                [at[0] + 8., at[1] - 9.],
                11.,
                Color::WHITE,
                &(index + 1).to_string(),
            );
        }
    }
    for group in lab.worker.inspected_contacts() {
        let [a, b] = group.bodies.map(|id| positions[&id]);
        if group.dynamic == [true, true] && visible(a) && visible(b) {
            d.draw_line(a, b, 1., palette[group.island % palette.len()]);
        } else if group.dynamic != [true, true] {
            let p = if group.dynamic[0] { a } else { b };
            if visible(p) {
                let end = if is_ccd {
                    [p[0] + 17., p[1]]
                } else {
                    [p[0], p[1] + 15.]
                };
                d.draw_line(p, end, 1., palette[group.island % palette.len()]);
            }
        }
    }
}

pub(crate) fn launch(window: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(settings) = Settings::parse(args) else {
        eprintln!(
            "Use --physics-parallel-solver [--preset=stacks|small|pile|mixed|floor|moving|ccd|sensors|rotors] [--serial] [--geometry] [--workers=N] [--count=N] [--height=N] [--hz=N]"
        );
        return ExitCode::FAILURE;
    };
    let lab = match Lab::new(settings) {
        Ok(lab) => lab,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    crate::exit_with(run(window, lab))
}

fn run(mut window: WindowConfig, mut lab: Lab) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 | Constraint island lab".into();
    let config = PresentationConfig {
        visibility: Visibility2d::Fit { reference: SIZE },
        camera: Camera2d::new(SIZE.map(|v| v * 0.5), 0., 1.).unwrap(),
        background: ink(),
    };
    lab.selection("start");
    let mut hud = Hud::new();
    run_presented(window, config, move |elapsed, input, frame| {
        lab.update(input, elapsed);
        draw(&lab, &mut hud, frame.world());
    })
}
