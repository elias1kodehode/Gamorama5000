use std::error::Error;
use std::process::ExitCode;
use std::time::Duration;

use gamorama5000_engine::ecs::Read;
use gamorama5000_engine::physics::runtime::{
    PhysicsPresentation2d, PhysicsRuntime2d, PresentationScale2d, UpdateReport,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyMode2d, ColliderDesc2d, MassProperties2d, Pose2d, Shape2d,
    StepConfig2d, StepReport, Velocity2d,
};
use gamorama5000_engine::{Color, Draw2d, InputState, Key, WindowConfig};

struct Visual {
    shape: Shape2d,
    color: Color,
    marker: bool,
}

struct Demo {
    runtime: PhysicsRuntime2d,
    platform: BodyId,
    camera: crate::world::Scene,
    failed: bool,
    since_log: Duration,
    discarded: u128,
    recent_step: Option<StepReport>,
}

pub(super) fn run(mut config: WindowConfig) -> ExitCode {
    config.title = "Gamorama5000 Physics".into();
    let mut demo = match Demo::new() {
        Ok(demo) => demo,
        Err(error) => {
            eprintln!("Physics fixture: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "Physics controls | Space pause | N single step | R reset | arrows pan | Z/X zoom | Q/E rotate | F1 reset camera"
    );
    #[cfg(not(feature = "profiling"))]
    let result = gamorama5000_engine::run(config, move |delta, input, draw| {
        demo.update(delta, input, draw)
    });
    #[cfg(feature = "profiling")]
    let result = gamorama5000_engine::profiling::run_profiled(
        config,
        move |delta, input, draw| {
            demo.update(delta, input, draw);
            gamorama5000_engine::profiling::ProfileControl::Continue
        },
        profile_window(),
    );
    crate::exit_with(result)
}

impl Demo {
    fn new() -> Result<Self, Box<dyn Error>> {
        let mut runtime = PhysicsRuntime2d::new(
            StepConfig2d::default(),
            PresentationScale2d::new(48.0).unwrap(),
            4,
        )?;
        runtime.ecs_mut().register::<Visual>()?;
        let blue = Color::rgba(0.20, 0.57, 0.90, 1.0);
        let gold = Color::rgba(0.96, 0.70, 0.23, 1.0);
        let stone = Color::rgba(0.39, 0.46, 0.55, 1.0);
        let mut add = |pose, mode, shape, color, restitution, friction, marker| {
            let mut collider = ColliderDesc2d::new(shape);
            collider.material.restitution = restitution;
            collider.material.friction = friction;
            let (entity, body) = runtime.spawn_bound(BodyDesc2d { pose, mode }, Some(collider))?;
            runtime.ecs_mut().insert(
                entity,
                Visual {
                    shape,
                    color,
                    marker,
                },
            )?;
            Ok::<_, Box<dyn Error>>(body)
        };
        let pose = |position| Pose2d {
            position,
            angle: 0.0,
        };
        let rect = |half_extents| Shape2d::Box { half_extents };
        add(
            pose([0.0, -5.25]),
            BodyMode2d::Static,
            rect([10.5, 0.35]),
            stone,
            0.0,
            0.65,
            false,
        )?;
        for x in [-10.5, 10.5] {
            add(
                pose([x, 0.0]),
                BodyMode2d::Static,
                rect([0.25, 5.1]),
                stone,
                0.0,
                0.65,
                false,
            )?;
        }
        let platform = add(
            pose([-8.0, -2.2]),
            BodyMode2d::Kinematic {
                velocity: Velocity2d::default(),
            },
            rect([1.5, 0.22]),
            blue,
            0.0,
            0.8,
            false,
        )?;
        for (position, radius, restitution, color, linear) in [
            ([-7.5, 4.4], 0.56, 0.8, gold, [0.4, 0.0]),
            ([-4.5, 2.0], 0.82, 0.58, blue, [0.0, 0.0]),
            ([-1.3, 5.5], 0.67, 0.28, gold, [-1.5, 0.0]),
            ([2.3, 0.7], 0.42, 0.72, blue, [0.6, 0.0]),
        ] {
            add(
                pose(position),
                mover(linear, 1.3),
                Shape2d::Circle { radius },
                color,
                restitution,
                0.45,
                true,
            )?;
        }
        for level in 0..5 {
            add(
                pose([6.0, -4.401 + 0.999 * f64::from(level)]),
                mover([0.0; 2], 0.0),
                rect([0.5; 2]),
                blue,
                0.0,
                0.6,
                true,
            )?;
        }
        for (position, angle, vx, friction, color) in [
            ([0.0, 3.7], 0.32, 1.5, 0.2, gold),
            ([3.0, 4.9], -0.28, -0.7, 0.85, stone),
        ] {
            add(
                Pose2d { position, angle },
                mover([vx, 0.0], -0.8),
                rect([0.63, 0.39]),
                color,
                0.15,
                friction,
                true,
            )?;
        }
        Ok(Self {
            runtime,
            platform,
            camera: crate::world::Scene::new(),
            failed: false,
            since_log: Duration::ZERO,
            discarded: 0,
            recent_step: None,
        })
    }

    fn update(&mut self, delta: Duration, input: &InputState, draw: &mut Draw2d) {
        let mut admit = delta;
        if input.is_key_pressed(Key::R) {
            match Self::new() {
                Ok(new) => {
                    *self = new;
                    println!("Physics reset | tick 0");
                    admit = Duration::ZERO;
                }
                Err(error) => eprintln!("Physics reset retained the current fixture: {error}"),
            }
        }
        if input.is_key_pressed(Key::Space) {
            self.runtime.set_paused(!self.runtime.is_paused());
            self.failed = false;
            admit = Duration::ZERO;
            println!(
                "Physics {} | tick {}",
                if self.runtime.is_paused() {
                    "paused"
                } else {
                    "resumed"
                },
                self.runtime.physics().completed_ticks()
            );
        }
        let manual = self.runtime.is_paused() && input.is_key_pressed(Key::N);
        let platform = self.platform;
        let before_tick = |commands: &mut gamorama5000_engine::physics::runtime::TickInputs<'_>| {
            let vx = if (commands.completed_ticks() / 150).is_multiple_of(2) {
                2.0
            } else {
                -2.0
            };
            commands.set_velocity(
                platform,
                Velocity2d {
                    linear: [vx, 0.0],
                    angular: 0.0,
                },
            )
        };
        self.since_log += delta;
        let periodic = self.since_log >= Duration::from_secs(1);
        #[cfg(feature = "profiling")]
        let result = self
            .runtime
            .update_profiled(admit, manual, before_tick)
            .map(|(report, times)| {
                if periodic || manual {
                    println!(
                        "Physics CPU us | update={} step={} reconcile={} publish={}",
                        times.total.as_micros(),
                        times.physics.as_micros(),
                        times.reconcile.as_micros(),
                        times.publication.as_micros()
                    );
                }
                report
            });
        #[cfg(not(feature = "profiling"))]
        let result = self.runtime.update(admit, manual, before_tick);
        match result {
            Ok(report) => self.report(report, periodic, manual),
            Err(error) => {
                if !self.failed {
                    eprintln!("Physics update failed: {error}");
                }
                self.failed = true;
                self.runtime.set_paused(true);
            }
        }
        if periodic {
            self.since_log = Duration::ZERO;
        }
        self.camera.update_camera(delta, input, Key::F1);
        self.draw(draw);
    }

    fn report(&mut self, report: UpdateReport, periodic: bool, manual: bool) {
        self.discarded += u128::from(report.schedule.discarded);
        if let Some(step) = report.last_step {
            self.recent_step = Some(step);
        }
        if let Some(error) = report.failure {
            self.failed = true;
            self.runtime.set_paused(true);
            eprintln!(
                "{error} | completed={} failed={} unexecuted={}",
                report.schedule.completed, report.schedule.failed, report.schedule.unexecuted
            );
        }
        if periodic || manual {
            let state = if self.failed {
                "failed"
            } else if self.runtime.is_paused() {
                "paused"
            } else {
                "running"
            };
            let (physical, sensor) = self.recent_step.map_or((0, 0), |s| {
                (s.detected.physical_manifolds, s.detected.sensor_manifolds)
            });
            println!(
                "Physics {state} | tick {} | steps {} | discarded {} | bodies {} | colliders {} | last contacts {physical} physical / {sensor} sensor{}",
                self.runtime.physics().completed_ticks(),
                report.schedule.completed,
                self.discarded,
                self.runtime.physics().body_count(),
                self.runtime.physics().collider_count(),
                if manual { " | manual" } else { "" }
            );
        }
    }

    fn draw(&self, draw: &mut Draw2d) {
        let ink = Color::rgba(0.035, 0.06, 0.09, 1.0);
        draw.set_clear_color(ink);
        draw.set_camera(self.camera.camera());
        let scale = self.runtime.scale();
        self.runtime
            .ecs()
            .for_each_read::<(Read<PhysicsPresentation2d>, Read<Visual>), _>(
                |_, (presentation, visual)| {
                    let Some(pose) = presentation.pose() else {
                        return;
                    };
                    draw.set_transform(pose.transform());
                    let reach = match visual.shape {
                        Shape2d::Circle { radius } => {
                            let r = scale.length(radius) as f32;
                            draw.fill_circle(0.0, 0.0, r, visual.color);
                            draw.stroke_circle(0.0, 0.0, r, 2.0, Color::WHITE);
                            r
                        }
                        Shape2d::Box { half_extents } => {
                            let [w, h] = half_extents.map(|v| scale.length(v) as f32);
                            draw.fill_rectangle(-w, -h, 2.0 * w, 2.0 * h, visual.color);
                            draw.stroke_rectangle(-w, -h, 2.0 * w, 2.0 * h, 2.0, ink);
                            w
                        }
                    };
                    if visual.marker {
                        draw.draw_line([0.0, 0.0], [0.8 * reach, 0.0], 3.0, ink);
                        draw.fill_circle(0.0, 0.0, 3.0, Color::WHITE);
                    }
                },
            )
            .expect("fixture registers both render components");
        draw.reset_transform();
        draw.clear_camera();
        if self.runtime.is_paused() {
            for x in [21.0, 33.0] {
                draw.fill_rectangle(x, 20.0, 6.0, 22.0, Color::WHITE);
            }
        }
    }
}

fn mover(linear: [f64; 2], angular: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d { linear, angular },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 1.0,
        },
    }
}

#[cfg(feature = "profiling")]
fn profile_window() -> impl FnMut(gamorama5000_engine::profiling::ProfileEvent) {
    use gamorama5000_engine::profiling::ProfileEvent;
    let (mut updates, mut frames) = (0, 0);
    let (mut update, mut submit, mut render) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    move |event| match event {
        ProfileEvent::Started(window) => println!(
            "Physics window | {} | {} | physical {:?}",
            window.adapter, window.backend, window.physical
        ),
        ProfileEvent::Update(sample) if sample.drawable => {
            updates += 1;
            update += sample.callback;
        }
        ProfileEvent::Render(sample) if sample.presented => {
            frames += 1;
            submit += sample.submit;
            render += sample.total;
            if frames == 120 {
                println!(
                    "Physics native CPU averages us | {} updates {} callback | {} presents {} render {} submit",
                    updates,
                    (update / updates.max(1)).as_micros(),
                    frames,
                    (render / frames).as_micros(),
                    (submit / frames).as_micros()
                );
                (updates, frames) = (0, 0);
                (update, submit, render) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
            }
        }
        ProfileEvent::Interrupted => {
            (updates, frames) = (0, 0);
            (update, submit, render) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        }
        _ => {}
    }
}
