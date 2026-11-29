use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::ecs::{Read, World};
use gamorama5000_engine::{Color, Draw2d, InputState, Key, WindowConfig};

use crate::world::{Scene, draw_grid};
use simulation::{Age, Appearance, Position, Simulation, Step, WORLD_HALF};

mod simulation;

const PRESETS: [usize; 3] = [1_000, 10_000, 50_000];
const POPULATION_STEP: usize = 250;
const MAX_POPULATION: usize = PRESETS[2];
const LIFETIME: f32 = 4.0;

pub(super) fn run(mut config: WindowConfig) -> ExitCode {
    config.title.push_str(" — ECS particles");
    let mut simulation = match Simulation::new(PRESETS[0], LIFETIME) {
        Ok(simulation) => simulation,
        Err(error) => {
            eprintln!("ECS initialization failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("Space pause | N add 250 | M remove 250 | 1/2/3 population | R reset particles");
    println!("Arrows pan | Q/E rotate | Z/X zoom | C reset camera");
    let mut camera = Scene::new();
    let mut faulted = false;
    let mut summary_started = Instant::now();
    let mut summary = Summary::default();
    let update = |delta: Duration, input: &InputState, draw: &mut Draw2d| {
        camera.update_camera(delta, input, Key::C);
        if input.is_key_pressed(Key::R) {
            match simulation.reset() {
                Ok(()) => faulted = false,
                Err(error) => {
                    eprintln!("ECS reset failed: {error}. Press R to retry.");
                    faulted = true;
                }
            }
            summary = Summary::default();
            summary_started = Instant::now();
        }
        if !faulted {
            apply_controls(&mut simulation, input);
            let start = Instant::now();
            match simulation.step(delta.as_secs_f32()) {
                Ok(step) => {
                    summary.simulation += start.elapsed();
                    summary.record(step, delta);
                }
                Err(error) => {
                    eprintln!("ECS update stopped: {error}. Press R to rebuild the scene.");
                    faulted = true;
                }
            }
        }

        let draw_start = Instant::now();
        draw.set_clear_color(Color::rgba(0.012, 0.019, 0.036, 1.0));
        draw.set_camera(camera.camera());
        draw_grid(draw);
        draw.stroke_rectangle(
            -WORLD_HALF[0],
            -WORLD_HALF[1],
            WORLD_HALF[0] * 2.0,
            WORLD_HALF[1] * 2.0,
            2.0,
            Color::rgba(0.12, 0.28, 0.39, 1.0),
        );
        if !faulted && let Err(error) = draw_particles(simulation.world(), draw) {
            eprintln!("ECS drawing stopped: {error}. Press R to rebuild the scene.");
            faulted = true;
        }
        draw.clear_camera();
        if simulation.paused() || faulted {
            let color = Color::rgba(1.0, 0.8, 0.35, 1.0);
            for x in [20.0, 30.0] {
                draw.fill_rectangle(x, 20.0, 5.0, 18.0, color);
            }
        }
        summary.drawing += draw_start.elapsed();
        if summary_started.elapsed() >= Duration::from_secs(2) && summary.updates != 0 {
            summary.print(&simulation);
            summary = Summary::default();
            summary_started = Instant::now();
        }
    };

    #[cfg(not(feature = "profiling"))]
    let result = gamorama5000_engine::run(config, update);
    #[cfg(feature = "profiling")]
    let mut update = update;
    #[cfg(feature = "profiling")]
    let result = gamorama5000_engine::profiling::run_profiled(
        config,
        |delta, input, draw| {
            update(delta, input, draw);
            gamorama5000_engine::profiling::ProfileControl::Continue
        },
        render_summary(),
    );
    crate::exit_with(result)
}

fn apply_controls(simulation: &mut Simulation, input: &InputState) {
    if input.is_key_pressed(Key::Space) {
        simulation.set_paused(!simulation.paused());
        println!(
            "ECS {}",
            if simulation.paused() {
                "paused"
            } else {
                "running"
            }
        );
    }
    let mut target = simulation.target();
    for (key, count) in [Key::Digit1, Key::Digit2, Key::Digit3]
        .into_iter()
        .zip(PRESETS)
    {
        if input.is_key_pressed(key) {
            target = count;
        }
    }
    if input.is_key_pressed(Key::N) {
        target = (target + POPULATION_STEP).min(MAX_POPULATION);
    }
    if input.is_key_pressed(Key::M) {
        target = target.saturating_sub(POPULATION_STEP);
    }
    if target != simulation.target() {
        simulation.set_target(target);
        println!("ECS target {target}");
    }
}

fn draw_particles(
    world: &World,
    draw: &mut Draw2d,
) -> Result<(), gamorama5000_engine::ecs::QueryError> {
    let blue = Color::rgba(0.075, 0.56, 0.95, 1.0);
    let gold = Color::rgba(1.0, 0.67, 0.14, 1.0);
    world.for_each_read::<(Read<Position>, Read<Appearance>, Read<Age>), _>(
        |_, (pos, appearance, age)| {
            let [x, y] = pos.0;
            let r = appearance.0;
            if age.is_bright() {
                draw.fill_triangle([x, y - r], [x + r, y + r], [x - r, y + r], gold);
            } else {
                draw.fill_rectangle(x - r, y - r, 2.0 * r, 2.0 * r, blue);
            }
        },
    )?;
    Ok(())
}

#[derive(Default)]
struct Summary {
    simulation: Duration,
    flush: Duration,
    drawing: Duration,
    delta: Duration,
    updates: u32,
    spawned: usize,
    despawned: usize,
    migrated: usize,
}

impl Summary {
    fn record(&mut self, step: Step, delta: Duration) {
        self.updates += 1;
        self.flush += step.flush;
        self.delta += delta;
        self.spawned += step.spawned;
        self.despawned += step.despawned;
        self.migrated += step.migrated;
    }

    fn print(&self, simulation: &Simulation) {
        let snapshot = simulation.world().diagnostics();
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0 / f64::from(self.updates);
        println!(
            "ECS {:>5}/{} | CPU simulation {:.3} ms (flush {:.3}) | drawing submission {:.3} ms | update delta {:.2} ms | spawned {} despawned {} migrated {}",
            simulation.live(),
            simulation.target(),
            ms(self.simulation),
            ms(self.flush),
            ms(self.drawing),
            ms(self.delta),
            self.spawned,
            self.despawned,
            self.migrated,
        );
        println!(
            "ECS archetypes {} populated / {} retained empty | live inline {} B | estimated reserved {} B (scratch {} B)",
            snapshot.populated_archetypes,
            snapshot.empty_archetypes,
            snapshot.live_payload_bytes,
            snapshot.reserved.total(),
            snapshot.reserved.scratch_payload
        );
    }
}

#[cfg(feature = "profiling")]
fn render_summary() -> impl FnMut(gamorama5000_engine::profiling::ProfileEvent) {
    use gamorama5000_engine::profiling::ProfileEvent;
    let mut started = Instant::now();
    let mut total = Duration::ZERO;
    let mut frames = 0_u32;
    move |event| {
        if let ProfileEvent::Render(sample) = event
            && sample.presented
        {
            total += sample.total;
            frames += 1;
            if started.elapsed() >= Duration::from_secs(2) {
                println!(
                    "ECS renderer {:.3} ms CPU/redraw with presentation | last redraw {} calls, {} vertices",
                    (total / frames).as_secs_f64() * 1000.0,
                    sample.draw_calls,
                    sample.vertices
                );
                started = Instant::now();
                total = Duration::ZERO;
                frames = 0;
            }
        }
    }
}
