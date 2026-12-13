//! Opt-in repeatable workloads for the real window callback.
//! Each plan row names a fixture relative to the plan. No scene files are written.
use super::*;
use physics::prediction::PredictionTicket2d;
use std::time::Instant;

struct Case {
    file: PathBuf,
    millis: u128,
    mask: u8,
    task: String,
}
pub(super) struct Experiment {
    cases: Vec<Case>,
    index: usize,
    start: Option<Instant>,
    ticket: Option<PredictionTicket2d>,
    frames: u64,
    pub(super) canvas: u128,
    pub(super) submit: u128,
    pub(super) poll: u128,
    pub(super) errors: u64,
}
impl Experiment {
    pub(super) fn open() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("GAMORAMA_STUDIO_PLAN")?);
        let cases = std::fs::read_to_string(&path)
            .expect("experiment plan")
            .lines()
            .map(|line| {
                let mut fields = line.split(',');
                Case {
                    file: path.with_file_name(fields.next().unwrap()),
                    millis: fields.next().unwrap().parse().unwrap(),
                    mask: fields.next().unwrap().parse().unwrap(),
                    task: fields.next().unwrap().into(),
                }
            })
            .collect();
        Some(Self {
            cases,
            index: 0,
            start: None,
            ticket: None,
            frames: 0,
            canvas: 0,
            submit: 0,
            poll: 0,
            errors: 0,
        })
    }
    pub(super) fn advance(&mut self, a: &mut Studio, window: &mut WindowControl<'_>) -> bool {
        if let Some(start) = self.start
            && start.elapsed().as_millis() >= self.cases[self.index].millis
        {
            self.ticket = None;
            a.cancel_gesture();
            a.transport(Stop);
            println!(
                "exit-case,{},{},{},{},{}",
                self.index,
                self.frames,
                start.elapsed().as_nanos(),
                a.scene.doc.digest(),
                self.errors
            );
            self.index += 1;
            self.start = None;
        }
        let Some(case) = self.cases.get(self.index) else {
            window.request_exit();
            return false;
        };
        if self.start.is_none() {
            storage::load(&mut a.scene, &case.file).expect("valid experiment scene");
            a.frame_objects(true);
            a.overlays = std::array::from_fn(|i| case.mask & (1 << i) != 0);
            if case.task == "offscreen" {
                a.camera = Camera::default();
            }
            self.frames = 0;
            self.start = Some(Instant::now());
            println!(
                "case,{},{},{},{},{}",
                self.index,
                case.file.file_name().unwrap().to_string_lossy(),
                case.task,
                case.mask,
                a.scene.doc.digest()
            );
            if case.task == "author" {
                a.tab(0);
                a.scene.marquee([-1000.; 2], [1000.; 2], false);
                a.scene.begin_manipulation(ToolMode::Translate);
            } else {
                a.transport(Play);
                assert_eq!(a.scene.mode, Mode::Playing, "{}", a.scene.status);
            }
        }
        if case.task == "author" {
            let mut pose = a.scene.actual();
            pose.position[0] += (self.frames % 30) as f64 * 0.01;
            a.scene.preview(pose, a.scene.draft.half);
        }
        self.frames += 1;
        true
    }
    pub(super) fn predict(&mut self, a: &mut Studio) {
        let start = Instant::now();
        self.submit = 0;
        if self.cases[self.index].task == "predict" {
            if let Some(ticket) = &self.ticket {
                match ticket.try_take() {
                    Ok(None) => {}
                    result => {
                        if !matches!(result,Ok(Some(r)) if r.outcome.is_ok()) {
                            self.errors += 1;
                        }
                        self.ticket = None;
                    }
                }
            }
            self.poll = start.elapsed().as_nanos();
            if self.ticket.is_none() {
                let before = Instant::now();
                match a.scene.submit(|| {}) {
                    Ok(t) => self.ticket = Some(t),
                    Err(_) => self.errors += 1,
                }
                self.submit = before.elapsed().as_nanos();
            }
        } else {
            a.scene.predict();
            self.poll = start.elapsed().as_nanos();
        }
    }
    pub(super) fn record(
        &self,
        a: &Studio,
        report: &physics::runtime::ScheduleReport,
        times: [u128; 8],
    ) {
        if self.cases[self.index].task == "quiet" {
            return;
        }
        let q = a.scene.queue();
        let solver = a.scene.stats.last.solver;
        println!(
            "solver,{},{},{},{},{},{},{},{}",
            self.index,
            solver.inspections,
            solver.islands,
            solver.batches,
            solver.fallbacks,
            solver.parallel_points,
            a.scene.stats.last.detected.physical_manifolds,
            a.scene.stats.last.storage.rollback_reserved
        );
        let [
            interval,
            input,
            prediction,
            schedule,
            labels,
            layout,
            draw,
            total,
        ] = times;
        println!(
            "frame,{},{interval},{input},{prediction},{schedule},{labels},{layout},{draw},{total},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.index,
            report.completed,
            report.failed,
            report.discarded,
            report.unexecuted,
            report.remainder,
            report.admitted.as_nanos(),
            self.canvas,
            self.submit,
            self.poll,
            q.0,
            q.1,
            a.scene.history(),
            a.scene.stats.recent.len(),
            self.errors,
            a.ui.resolved,
            a.ui.layout_nodes,
            a.scene.stats.impacts,
            a.scene.stats.sensor_events,
            a.scene.active().world.completed_ticks(),
            a.scene.stats.micros
        );
    }
}
