use std::ffi::OsString;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use gamorama5000_engine::{Draw2d, InputState, Key, MouseButton, WindowConfig};

mod model;
mod render;
#[cfg(test)]
mod tests;

use model::{
    BATCH, GRAVITY, Gesture, Lab, LabResult, POSITION_SWEEPS, Preset, Tool, VELOCITY_SWEEPS,
    mouse_world,
};

const HELP: &str = "Lab | 1 circle, 2 box, 3 select/move, 4 aim/release impulse, 5 ray | left mouse uses tool | Del deletes | B batch 10 | P next preset, R reset | S size, M material, L mass, G gravity, V velocity sweeps, C position sweeps | H overlays, I inspect | Space pause, N one tick | arrows pan, Q/E rotate, Z/X zoom, F1 home, F2 help";

#[derive(Default)]
struct Options {
    preset: Preset,
    overlays: bool,
    observe: Option<Duration>,
}

fn options(mut args: impl Iterator<Item = OsString>) -> LabResult<Options> {
    let mut opts = Options::default();
    let mut has_preset = false;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--preset") if !has_preset => {
                let name = args.next().ok_or("--preset needs a name")?;
                opts.preset = Preset::ALL
                    .into_iter()
                    .find(|p| name == p.name())
                    .ok_or("unknown lab preset")?;
                has_preset = true;
            }
            Some("--overlays") if !opts.overlays => opts.overlays = true,
            Some("--observe-seconds") if opts.observe.is_none() => {
                if !cfg!(feature = "profiling") {
                    return Err("--observe-seconds needs the profiling feature".into());
                }
                let value = args
                    .next()
                    .and_then(|s| s.to_str()?.parse::<u64>().ok())
                    .filter(|n| (2..=15).contains(n))
                    .ok_or("--observe-seconds accepts 2 through 15")?;
                opts.observe = Some(Duration::from_secs(value));
            }
            _ => {
                return Err(
                    "use --physics-lab [--preset NAME] [--overlays] [--observe-seconds 2..15]"
                        .into(),
                );
            }
        }
    }
    Ok(opts)
}

pub(super) fn run(mut config: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    let (opts, mut app) = match options(args).and_then(|opts| {
        let app = App::new(opts.preset)?;
        Ok((opts, app))
    }) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("Physics lab startup rejected: {error}");
            return ExitCode::FAILURE;
        }
    };
    if opts.overlays {
        app.lab.overlays = 3;
    }
    config.title = "Gamorama5000 Physics Laboratory".into();
    println!("{HELP}");
    app.settings();
    #[cfg(feature = "profiling")]
    let result = {
        use gamorama5000_engine::profiling::{ProfileControl, run_profiled};
        let mut started = None;
        run_profiled(
            config,
            move |delta, input, draw| {
                let origin = *started.get_or_insert_with(Instant::now);
                app.frame(delta, input, draw);
                if opts.observe.is_some_and(|limit| origin.elapsed() >= limit) {
                    ProfileControl::Exit
                } else {
                    ProfileControl::Continue
                }
            },
            render_profile(),
        )
    };
    #[cfg(not(feature = "profiling"))]
    let result = gamorama5000_engine::run(config, move |delta, input, draw| {
        app.frame(delta, input, draw)
    });
    crate::exit_with(result)
}

struct App {
    lab: Lab,
    camera: crate::world::Scene,
    note: Option<String>,
    meter: Meter,
}

impl App {
    fn new(preset: Preset) -> LabResult<Self> {
        Ok(Self {
            lab: Lab::new(preset)?,
            camera: crate::world::Scene::new(),
            note: None,
            meter: Meter::new(0),
        })
    }

    fn settings(&self) {
        let (size, material, mass) = self.lab.spawn.settings();
        let config = self.lab.runtime.physics().step_config();
        println!(
            "Lab settings | preset={} tool={:?} bodies={} size={size:.2} mass={mass:.2} friction={:.2} restitution={:.2} gravity={:?} sweeps={}/{} overlay={}",
            self.lab.preset.name(),
            self.lab.tool,
            self.lab.runtime.physics().body_count(),
            material.friction,
            material.restitution,
            config.gravity,
            config.velocity_iterations,
            config.position_iterations,
            self.lab.overlays
        );
    }

    fn selected(&self) {
        if let Some(body) = self.lab.selected
            && let Ok((state, collider)) = self.lab.live_object(body)
        {
            println!(
                "Lab selected | kind={:?} shape={:?} position={:?} linear={:?} angular={:.4} mass={:.2} friction={:.2} restitution={:.2}",
                state.kind,
                collider.desc.shape,
                state.pose.position,
                state.velocity.linear,
                state.velocity.angular,
                state.mass.unwrap().mass,
                collider.desc.material.friction,
                collider.desc.material.restitution
            );
        } else {
            println!("Lab selection empty");
        }
    }

    fn rejected(&mut self, context: &str, error: impl std::fmt::Display) {
        let message = format!("Lab {context} rejected: {error}");
        if self.note.as_deref() != Some(&message) {
            eprintln!("{message}");
        }
        self.note = Some(message);
    }

    fn controls(&mut self, input: &InputState) -> LabResult<bool> {
        let pressed = |key| input.is_key_pressed(key);
        for (key, tool) in [
            (Key::Digit1, Tool::Circle),
            (Key::Digit2, Tool::Box),
            (Key::Digit3, Tool::Move),
            (Key::Digit4, Tool::Impulse),
            (Key::Digit5, Tool::Ray),
        ] {
            if pressed(key) {
                self.lab.tool = tool;
                self.lab.gesture = None;
                self.lab.ray = None;
                self.settings();
            }
        }
        if pressed(Key::F2) {
            println!("{HELP}");
        }
        if pressed(Key::I) {
            self.selected();
        }
        if pressed(Key::P) || pressed(Key::R) {
            let preset = if pressed(Key::P) {
                self.lab.preset.next()
            } else {
                self.lab.preset
            };
            self.lab.reset(preset)?;
            self.meter = Meter::new(0);
            self.note = None;
            println!("Lab reset | preset={} tick=0", preset.name());
            self.settings();
            return Ok(true);
        }
        if pressed(Key::Delete) && self.lab.destroy_selected()? {
            println!(
                "Lab deleted selected body | bodies={}",
                self.lab.runtime.physics().body_count()
            );
        }
        if pressed(Key::S) {
            self.lab.spawn.size_next();
            self.settings();
        }
        if pressed(Key::M) {
            self.lab.spawn.material_next();
            self.settings();
        }
        if pressed(Key::L) {
            self.lab.spawn.mass_next();
            self.settings();
        }
        if pressed(Key::H) {
            self.lab.overlays = (self.lab.overlays + 1) % 4;
            self.settings();
        }
        if pressed(Key::G) {
            let next = (self.lab.gravity + 1) % GRAVITY.len();
            self.lab.runtime.set_gravity(GRAVITY[next])?;
            self.lab.gravity = next;
            self.settings();
        }
        if pressed(Key::V) || pressed(Key::C) {
            let velocity =
                (self.lab.velocity + usize::from(pressed(Key::V))) % VELOCITY_SWEEPS.len();
            let position =
                (self.lab.position + usize::from(pressed(Key::C))) % POSITION_SWEEPS.len();
            self.lab
                .runtime
                .set_solver_iterations(VELOCITY_SWEEPS[velocity], POSITION_SWEEPS[position])?;
            self.lab.velocity = velocity;
            self.lab.position = position;
            self.settings();
        }
        if pressed(Key::Space) {
            let paused = !self.lab.runtime.is_paused();
            self.lab.runtime.set_paused(paused);
            if !paused {
                self.lab.fault = None;
            }
            self.lab.gesture = None;
            println!(
                "Lab {} | tick={}",
                if paused { "paused" } else { "running" },
                self.lab.runtime.physics().completed_ticks()
            );
            return Ok(true);
        }
        Ok(false)
    }

    fn pointer(
        &mut self,
        position: Option<[f64; 2]>,
        pressed: bool,
        held: bool,
        released: bool,
    ) -> LabResult<()> {
        let Some(p) = position else {
            self.lab.gesture = None;
            return Ok(());
        };
        if pressed {
            self.lab.gesture = None;
            match self.lab.tool {
                Tool::Circle | Tool::Box => {
                    self.lab.spawn_at(p, self.lab.tool == Tool::Box)?;
                    println!(
                        "Lab spawned {:?} | bodies={}",
                        self.lab.tool,
                        self.lab.runtime.physics().body_count()
                    );
                }
                Tool::Move => {
                    if let Some(body) = self.lab.select(p)? {
                        let (state, _) = self.lab.live_object(body)?;
                        self.lab.gesture = Some(Gesture::Move {
                            body,
                            offset: [state.pose.position[0] - p[0], state.pose.position[1] - p[1]],
                        });
                    }
                    self.selected();
                }
                Tool::Impulse => {
                    if self.lab.selected.is_none() {
                        self.lab.select(p)?;
                        self.selected();
                    }
                    self.lab.gesture = self.lab.selected.map(Gesture::Aim);
                }
                Tool::Ray => {}
            }
        }
        if let Some(Gesture::Move { body, offset }) = self.lab.gesture
            && (held || released)
        {
            let target = [p[0] + offset[0], p[1] + offset[1]];
            let (current, _) = self.lab.live_object(body)?;
            if target != current.pose.position {
                self.lab.reposition(body, target)?;
            }
            if released {
                println!("Lab repositioned | position={target:?}");
            }
        }
        if !held || released {
            let gesture = self.lab.gesture.take();
            if let Some(Gesture::Aim(body)) = gesture
                && released
            {
                let impulse = self.lab.impulse(body, p)?;
                println!("Lab applied impulse | Ns={impulse:?}");
                self.selected();
            }
        }
        Ok(())
    }

    fn frame(&mut self, delta: Duration, input: &InputState, draw: &mut Draw2d) {
        self.camera.update_camera(delta, input, Key::F1);
        self.lab.prune_selection();
        let focused = input.is_focused() && !input.focus_lost();
        let position = if focused {
            input.cursor_position().and_then(|p| {
                mouse_world(
                    self.camera.camera(),
                    draw.viewport_size(),
                    p,
                    self.lab.runtime.scale(),
                )
            })
        } else {
            None
        };
        let transition = match self.controls(input) {
            Ok(skip) => skip,
            Err(error) => {
                self.rejected("control", error);
                true
            }
        };
        if !transition {
            if input.is_key_pressed(Key::B)
                && let Some(position) = position
            {
                match self.lab.batch_at(position) {
                    Ok(count) => println!(
                        "Lab batch | added={count}/{BATCH} bodies={}",
                        self.lab.runtime.physics().body_count()
                    ),
                    Err(error) => self.rejected("batch", error),
                }
            }
            if let Err(error) = self.pointer(
                position,
                input.is_mouse_button_pressed(MouseButton::Left),
                input.is_mouse_button_down(MouseButton::Left),
                input.is_mouse_button_released(MouseButton::Left),
            ) {
                self.lab.gesture = None;
                self.rejected("pointer action", error);
            }
        } else {
            self.lab.gesture = None;
        }
        let manual = !transition && self.lab.runtime.is_paused() && input.is_key_pressed(Key::N);
        match self
            .lab
            .tick(if transition { Duration::ZERO } else { delta }, manual)
        {
            Ok(()) if manual => {
                self.lab.fault = None;
                println!(
                    "Lab manual | tick={} steps={}",
                    self.lab.runtime.physics().completed_ticks(),
                    self.lab.stats.steps
                );
            }
            Err(error) => {
                let message = error.to_string();
                self.lab.fault(message.clone());
                self.rejected("step; paused", message);
            }
            _ => {}
        }
        self.lab.ray = None;
        if self.lab.tool == Tool::Ray
            && let Some(p) = position
        {
            match self.lab.ray_to(p) {
                Ok(ray) => self.lab.ray = Some(ray),
                Err(error) => self.rejected("query", error),
            }
        }
        self.lab.draw(self.camera.camera(), position, draw);
        if self.meter.sample(&self.lab) {
            self.meter = Meter::new(self.lab.runtime.physics().completed_ticks());
        }
    }
}

struct Meter {
    started: Instant,
    initial_ticks: u64,
    updates: u32,
    physics: Duration,
    integration: Duration,
    sync: Duration,
    traversal: Duration,
}

impl Meter {
    fn new(initial_ticks: u64) -> Self {
        Self {
            started: Instant::now(),
            initial_ticks,
            updates: 0,
            physics: Duration::ZERO,
            integration: Duration::ZERO,
            sync: Duration::ZERO,
            traversal: Duration::ZERO,
        }
    }
    fn sample(&mut self, lab: &Lab) -> bool {
        self.updates += 1;
        self.physics += lab.stats.physics;
        self.integration += lab.stats.integration;
        self.sync += lab.stats.query_sync;
        self.traversal += lab.stats.query_traversal;
        let elapsed = self.started.elapsed().as_secs_f64();
        if elapsed < 1.0 {
            return false;
        }
        let world = lab.runtime.physics();
        let step = lab.stats.last_step;
        let manifold = step.map_or((0, 0), |s| {
            (s.detected.physical_manifolds, s.detected.sensor_manifolds)
        });
        let memory = world.body_storage().reserved_bytes
            + world.collider_storage().reserved_bytes
            + lab.runtime.binding_storage().reserved_payload_bytes
            + world
                .contact_event_storage()
                .map_or(0, |s| s.reserved_bytes)
            + lab.stats.query_bytes
            + step.map_or(0, |s| {
                s.storage.rollback_reserved
                    + s.storage.constraint_reserved
                    + s.storage.cache_reserved
                    + s.detected.storage.geometry_reserved
                    + s.detected.storage.tree_reserved
                    + s.detected.storage.output_reserved
                    + s.detected.storage.scratch_reserved
            });
        let ray = match lab.ray.map(|r| r.result) {
            Some(model::RayResult::Hit(_)) => "hit",
            Some(model::RayResult::Miss) => "miss",
            Some(model::RayResult::Rejected) => "rejected",
            None => "inactive",
        };
        let state = if lab.fault.is_some() {
            "fault"
        } else if lab.runtime.is_paused() {
            "paused"
        } else {
            "running"
        };
        println!(
            "LAB update preset={} overlay={} state={state} bodies={} colliders={} ticks={} steps={} discarded={} failed={} unexecuted={} physical={} sensor={} begins={} ends={} enters={} exits={} app_hz={:.2} tick_hz={:.2} tracked_bytes={memory} ray={ray}",
            lab.preset.name(),
            lab.overlays,
            world.body_count(),
            world.collider_count(),
            world.completed_ticks(),
            lab.stats.steps,
            lab.stats.discarded,
            lab.stats.failed,
            lab.stats.unexecuted,
            manifold.0,
            manifold.1,
            lab.stats.events[0],
            lab.stats.events[1],
            lab.stats.events[2],
            lab.stats.events[3],
            f64::from(self.updates) / elapsed,
            (world.completed_ticks() - self.initial_ticks) as f64 / elapsed
        );
        #[cfg(feature = "profiling")]
        println!(
            "LAB work physics_us={:.2} integration_us={:.2} query_sync_us={:.2} query_traversal_us={:.2}",
            mean_us(self.physics, self.updates),
            mean_us(self.integration, self.updates),
            mean_us(self.sync, self.updates),
            mean_us(self.traversal, self.updates)
        );
        true
    }
}

#[cfg(feature = "profiling")]
fn mean_us(value: Duration, samples: u32) -> f64 {
    value.as_secs_f64() * 1e6 / f64::from(samples.max(1))
}

#[cfg(feature = "profiling")]
fn render_profile() -> impl FnMut(gamorama5000_engine::profiling::ProfileEvent) {
    use gamorama5000_engine::profiling::ProfileEvent;
    let mut started = None;
    let (mut updates, mut presents) = (0, 0);
    let (mut callback, mut geometry, mut submit) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    move |event| match event {
        ProfileEvent::Started(sample) => println!(
            "LAB window adapter={:?} backend={} logical={:?} physical={:?} present={:?}",
            sample.adapter, sample.backend, sample.logical, sample.physical, sample.present_mode
        ),
        ProfileEvent::Update(sample) => {
            updates += 1;
            callback += sample.callback;
        }
        ProfileEvent::Render(sample) if sample.presented => {
            let elapsed = sample
                .at
                .duration_since(*started.get_or_insert(sample.at))
                .as_secs_f64();
            presents += 1;
            geometry += sample.geometry;
            submit += sample.submit;
            if elapsed >= 1.0 {
                println!(
                    "LAB render present_hz={:.2} callback_us={:.2} geometry_us={:.2} submit_us={:.2} vertices={}",
                    f64::from(presents) / elapsed,
                    mean_us(callback, updates),
                    mean_us(geometry, presents),
                    mean_us(submit, presents),
                    sample.vertices
                );
                started = Some(sample.at);
                (updates, presents) = (0, 0);
                (callback, geometry, submit) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
            }
        }
        ProfileEvent::Interrupted => {
            started = None;
            (updates, presents) = (0, 0);
            (callback, geometry, submit) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        }
        _ => {}
    }
}
