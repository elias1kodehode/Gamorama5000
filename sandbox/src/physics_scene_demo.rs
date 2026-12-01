use std::collections::HashSet;
use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use gamorama5000_engine::physics::runtime::PresentationScale2d;
use gamorama5000_engine::physics::{BodyId, BodyKind, ColliderDesc2d, Shape2d};
use gamorama5000_engine::scene::SceneCodecs;
#[cfg(test)]
use gamorama5000_engine::scene::SceneEntityId;
use gamorama5000_engine::scene::json::{
    JsonSceneDocument, JsonSceneLimits, JsonValue, read_json, write_json_new,
};
use gamorama5000_engine::scene::physics::{
    PhysicsSceneConfig, PhysicsSceneInstance, instantiate_physics,
};
use gamorama5000_engine::{Color, Draw2d, InputState, Key, WindowConfig};

mod codecs;
mod interaction;
#[cfg(test)]
mod tests;

use codecs::{Appearance, Driver, codecs};
use interaction::Interaction;

type DemoResult<T> = Result<T, Box<dyn Error>>;

struct Options {
    source: PathBuf,
    output: PathBuf,
}

fn options(mut arguments: impl Iterator<Item = OsString>) -> DemoResult<Options> {
    let sandbox = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut source = None;
    let mut output = None;
    while let Some(flag) = arguments.next() {
        let slot = match flag.to_str() {
            Some("--scene-file") if source.is_none() => &mut source,
            Some("--save-file") if output.is_none() => &mut output,
            _ => return Err("use --physics-scene [--scene-file PATH] [--save-file PATH]".into()),
        };
        let value = arguments
            .next()
            .filter(|p| !p.is_empty() && p != "--scene-file" && p != "--save-file")
            .ok_or("physics scene path option requires a value")?;
        *slot = Some(PathBuf::from(value));
    }
    let source =
        std::path::absolute(source.unwrap_or_else(|| sandbox.join("scenes/physics.json")))?;
    let output = std::path::absolute(
        output.unwrap_or_else(|| sandbox.join("../target/physics-scene/authored.json")),
    )?;
    if source == output {
        return Err("authored save path must differ from the loaded source".into());
    }
    Ok(Options { source, output })
}

struct Active {
    scene: PhysicsSceneInstance,
    drivers: Vec<(BodyId, Driver)>,
}

impl Active {
    fn build(document: &JsonSceneDocument, codecs: &SceneCodecs<JsonValue>) -> DemoResult<Self> {
        let config = PhysicsSceneConfig {
            scale: PresentationScale2d::new(48.0).unwrap(),
            ..PhysicsSceneConfig::default()
        };
        let scene = instantiate_physics(document, codecs, config)?;
        let mut drivers = Vec::new();
        let mut driven = HashSet::new();
        for row in document.entities() {
            let entity = scene
                .resolve(row.id)
                .expect("new scene retains its authored bindings");
            let Some(driver) = scene.runtime().ecs().get::<Driver>(entity)?.copied() else {
                continue;
            };
            let Some(target) = scene.runtime().body_for(driver.target) else {
                return Err(
                    format!("entity {} physics driver target has no body", row.id.get()).into(),
                );
            };
            driven.try_reserve(1)?;
            if scene.runtime().physics().body(target)?.kind != BodyKind::Kinematic
                || !driven.insert(target)
            {
                return Err(format!(
                    "entity {} physics driver needs a uniquely driven kinematic target",
                    row.id.get()
                )
                .into());
            }
            drivers.try_reserve(1)?;
            drivers.push((target, driver));
        }
        Ok(Self { scene, drivers })
    }

    fn advance(
        &mut self,
        elapsed: Duration,
        manual: bool,
        interaction: Option<&mut Interaction>,
    ) -> DemoResult<()> {
        let drivers = &self.drivers;
        let report = self.scene.runtime_mut().update(elapsed, manual, |inputs| {
            let tick = inputs.completed_ticks();
            for &(body, driver) in drivers {
                let direction = if (tick / driver.half_period).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
                let mut velocity = inputs.body(body)?.velocity;
                velocity.linear[0] = direction * driver.speed;
                inputs.set_velocity(body, velocity)?;
            }
            Ok(())
        })?;
        if let Some(interaction) = interaction
            && report.event_batches != 0
        {
            interaction.observe(self.scene.runtime());
        }
        if let Some(failure) = report.failure {
            return Err(failure.into());
        }
        if manual {
            println!(
                "Physics scene manual | tick {} | steps {}",
                self.scene.runtime().physics().completed_ticks(),
                report.schedule.completed
            );
        }
        Ok(())
    }
}

struct Accepted {
    document: JsonSceneDocument,
    active: Active,
}

struct Demo {
    paths: Options,
    codecs: SceneCodecs<JsonValue>,
    accepted: Accepted,
    camera: crate::world::Scene,
    failed: bool,
    interaction: Option<Interaction>,
}

impl Demo {
    fn open(paths: Options) -> DemoResult<Self> {
        let codecs = codecs()?;
        let accepted = Self::load(&paths.source, &codecs)?;
        Ok(Self {
            paths,
            codecs,
            accepted,
            camera: crate::world::Scene::new(),
            failed: false,
            interaction: None,
        })
    }

    fn load(source: &Path, codecs: &SceneCodecs<JsonValue>) -> DemoResult<Accepted> {
        let document = read_json(source, JsonSceneLimits::default())?;
        let active = Active::build(&document, codecs)?;
        Ok(Accepted { document, active })
    }

    fn reset(&mut self) -> DemoResult<()> {
        let mut next = Active::build(&self.accepted.document, &self.codecs)?;
        next.scene
            .runtime_mut()
            .set_paused(self.accepted.active.scene.runtime().is_paused());
        self.accepted.active = next;
        self.failed = false;
        self.restart_interaction();
        Ok(())
    }

    fn reload(&mut self) -> DemoResult<()> {
        let mut next = Self::load(&self.paths.source, &self.codecs)?;
        next.active
            .scene
            .runtime_mut()
            .set_paused(self.accepted.active.scene.runtime().is_paused());
        self.accepted = next;
        self.failed = false;
        self.restart_interaction();
        Ok(())
    }

    fn save(&self) -> DemoResult<()> {
        if let Some(directory) = self.paths.output.parent() {
            std::fs::create_dir_all(directory)?;
        }
        write_json_new(
            &self.paths.output,
            &self.accepted.document,
            JsonSceneLimits::default(),
        )?;
        Ok(())
    }

    fn restart_interaction(&mut self) {
        if let Some(interaction) = &mut self.interaction {
            *interaction = Interaction::default();
            self.accepted
                .active
                .scene
                .runtime_mut()
                .set_contact_tracking(true);
        }
    }

    fn frame(&mut self, delta: Duration, input: &InputState, draw: &mut Draw2d) {
        self.camera.update_camera(delta, input, Key::F1);
        let pause = input.is_key_pressed(Key::Space);
        if pause {
            let runtime = self.accepted.active.scene.runtime_mut();
            runtime.set_paused(!runtime.is_paused());
            self.failed = false;
            println!(
                "Physics scene {} | tick {}",
                if runtime.is_paused() {
                    "paused"
                } else {
                    "running"
                },
                runtime.physics().completed_ticks()
            );
        }
        let action = if input.is_key_pressed(Key::F5) {
            Some(("reload", self.reload()))
        } else if input.is_key_pressed(Key::R) {
            Some(("reset", self.reset()))
        } else {
            None
        };
        if let Some((label, result)) = action {
            match result {
                Ok(()) => println!("Physics scene {label} succeeded | tick 0"),
                Err(error) => eprintln!("Physics scene {label} rejected: {error}"),
            }
        } else {
            let manual =
                self.accepted.active.scene.runtime().is_paused() && input.is_key_pressed(Key::N);
            let elapsed = if pause { Duration::ZERO } else { delta };
            let update = self
                .accepted
                .active
                .advance(elapsed, manual, self.interaction.as_mut());
            if let Err(error) = update {
                if !self.failed {
                    eprintln!("Physics scene paused after failure: {error}");
                }
                self.failed = true;
                self.accepted.active.scene.runtime_mut().set_paused(true);
            }
        }
        if input.is_key_pressed(Key::F6) {
            match self.save() {
                Ok(()) => println!(
                    "Physics scene authored save succeeded | {}",
                    self.paths.output.display()
                ),
                Err(error) => eprintln!("Physics scene authored save rejected: {error}"),
            }
        }
        self.draw(draw);
        if let Some(interaction) = &self.interaction {
            interaction.draw_queries(
                self.accepted.active.scene.runtime_mut(),
                self.camera.camera(),
                input,
                draw,
            );
        }
    }

    fn draw(&self, draw: &mut Draw2d) {
        let ink = Color::rgba(0.035, 0.06, 0.09, 1.0);
        draw.set_clear_color(ink);
        draw.set_camera(self.camera.camera());
        let runtime = self.accepted.active.scene.runtime();
        for (body, state) in runtime.physics().bodies() {
            let Some(entity) = runtime.entity_for(body) else {
                continue;
            };
            let Some(pose) = runtime.presentation(entity) else {
                continue;
            };
            let Some(collider) = state.collider else {
                continue;
            };
            let desc = runtime
                .physics()
                .collider(collider)
                .expect("body owns live collider")
                .desc;
            let mut appearance = runtime
                .ecs()
                .get::<Appearance>(entity)
                .expect("registered sandbox appearance")
                .copied()
                .unwrap_or(Appearance {
                    color: Color::rgba(0.39, 0.46, 0.55, 1.0),
                    marker: false,
                });
            let highlighted = self.interaction.as_ref().is_some_and(|effect| {
                effect.highlighted(body, runtime.physics().completed_ticks())
            });
            if highlighted {
                appearance.color = Color::rgba(1.0, 0.87, 0.45, 1.0);
                appearance.marker = true;
            }
            draw.set_transform(pose.transform());
            draw_collider(draw, desc, runtime.scale(), appearance, ink);
            if highlighted {
                let scale = runtime.scale();
                match desc.shape {
                    Shape2d::Circle { radius } => draw.stroke_circle(
                        0.0,
                        0.0,
                        scale.length(radius) as f32 + 5.0,
                        2.0,
                        Color::WHITE,
                    ),
                    Shape2d::Box { half_extents } => {
                        let [w, h] = half_extents.map(|v| scale.length(v) as f32 + 5.0);
                        draw.stroke_rectangle(-w, -h, 2.0 * w, 2.0 * h, 2.0, Color::WHITE);
                    }
                }
            }
        }
        draw.reset_transform();
        draw.clear_camera();
        if runtime.is_paused() {
            for x in [21.0, 33.0] {
                draw.fill_rectangle(x, 20.0, 6.0, 22.0, Color::WHITE);
            }
        }
    }
}

fn draw_collider(
    draw: &mut Draw2d,
    desc: ColliderDesc2d,
    scale: PresentationScale2d,
    look: Appearance,
    ink: Color,
) {
    let edge = if desc.sensor {
        look.color
    } else {
        Color::WHITE
    };
    let thickness = if desc.sensor { 3.0 } else { 1.5 };
    let reach = match desc.shape {
        Shape2d::Circle { radius } => {
            let r = scale.length(radius) as f32;
            if !desc.sensor {
                draw.fill_circle(0.0, 0.0, r, look.color);
            }
            draw.stroke_circle(0.0, 0.0, r, thickness, edge);
            r
        }
        Shape2d::Box { half_extents } => {
            let [w, h] = half_extents.map(|m| scale.length(m) as f32);
            if !desc.sensor {
                draw.fill_rectangle(-w, -h, 2.0 * w, 2.0 * h, look.color);
            }
            draw.stroke_rectangle(
                -w,
                -h,
                2.0 * w,
                2.0 * h,
                thickness,
                if desc.sensor { edge } else { ink },
            );
            w
        }
    };
    if look.marker && !desc.sensor {
        draw.draw_line([0.0, 0.0], [0.8 * reach, 0.0], 3.0, ink);
        draw.fill_circle(0.0, 0.0, 3.0, Color::WHITE);
    }
}

pub(super) fn run(
    mut config: WindowConfig,
    arguments: impl Iterator<Item = OsString>,
    interaction: bool,
) -> ExitCode {
    let mut demo = match options(arguments).and_then(Demo::open) {
        Ok(demo) => demo,
        Err(error) => {
            eprintln!("Physics scene load failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    config.title = if interaction {
        demo.interaction=Some(Interaction::default());
        demo.restart_interaction();
        println!("Physics interaction | mouse aims the blue ray and moves the overlap ring | gold diamond marks the closest hit");
        "Gamorama5000 Physics Interaction"
    } else { "Gamorama5000 Authored Physics" }.into();
    let physics = demo.accepted.active.scene.runtime().physics();
    println!(
        "Physics scene loaded | {} entities | {} bodies | {} colliders | {}",
        demo.accepted.active.scene.binding_count(),
        physics.body_count(),
        physics.collider_count(),
        demo.paths.source.display()
    );
    println!(
        "Space pause | N step | R reset | F5 reload | F6 save | arrows pan | Z/X zoom | Q/E rotate | F1 reset camera"
    );
    crate::exit_with(gamorama5000_engine::run(
        config,
        move |delta, input, draw| demo.frame(delta, input, draw),
    ))
}
