use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use gamorama5000_engine::ecs::{Component, Entity, World};
use gamorama5000_engine::scene::json::{
    JsonSceneDocument, JsonSceneLimits, JsonValue, read_json, write_json,
};
use gamorama5000_engine::scene::{SceneCodecs, SceneEntityId, SceneInstance, instantiate};

use super::components::{Enemy, MoveSpeed, Name, Player, Position, Target, Visual, codecs};

pub(super) type DemoResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy)]
pub(super) enum VisualKind {
    Player,
    Enemy,
    Pillar,
    Beacon,
}

impl VisualKind {
    pub(super) fn lookup(visual: &Visual) -> Option<Self> {
        match visual.0.as_str() {
            "arena.player" => Some(Self::Player),
            "arena.enemy" => Some(Self::Enemy),
            "arena.pillar" => Some(Self::Pillar),
            "arena.beacon" => Some(Self::Beacon),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct RuleError {
    entity: Option<SceneEntityId>,
    message: String,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(entity) = self.entity {
            write!(f, "entity {}: ", entity.get())?;
        }
        f.write_str(&self.message)
    }
}

impl Error for RuleError {}

fn rejected(entity: Option<SceneEntityId>, message: impl Into<String>) -> Box<dyn Error> {
    Box::new(RuleError {
        entity,
        message: message.into(),
    })
}

fn required<'a, T: Component>(
    world: &'a World,
    handle: Entity,
    id: SceneEntityId,
    key: &str,
) -> DemoResult<&'a T> {
    world
        .get::<T>(handle)?
        .ok_or_else(|| rejected(Some(id), format!("missing required component {key}")))
}

pub(super) struct Active {
    pub instance: SceneInstance,
    pub player: Entity,
    pub enemy_moves: Vec<(Entity, Position)>,
}

impl Active {
    fn build(document: &JsonSceneDocument, codecs: &SceneCodecs<JsonValue>) -> DemoResult<Self> {
        let instance = instantiate(document, codecs)?;
        let world = instance.world();
        let mut player = None;
        for authored in document.entities() {
            let id = authored.id;
            let handle = instance
                .resolve(id)
                .ok_or_else(|| rejected(Some(id), "missing runtime binding"))?;
            required::<Position>(world, handle, id, "sandbox.position2d")?;
            let visual = required::<Visual>(world, handle, id, "sandbox.visual")?;
            if VisualKind::lookup(visual).is_none() {
                return Err(rejected(
                    Some(id),
                    format!("unknown visual key {}", visual.0.as_str()),
                ));
            }
            let is_player = world.get::<Player>(handle)?.is_some();
            let is_enemy = world.get::<Enemy>(handle)?.is_some();
            if is_player && is_enemy {
                return Err(rejected(
                    Some(id),
                    "player and enemy markers cannot share an entity",
                ));
            }
            if is_player || is_enemy {
                required::<MoveSpeed>(world, handle, id, "sandbox.move_speed")?;
            }
            if is_player {
                required::<Name>(world, handle, id, "sandbox.name")?;
                if player.replace(handle).is_some() {
                    return Err(rejected(Some(id), "expected exactly one player marker"));
                }
            }
            if is_enemy {
                let target = required::<Target>(world, handle, id, "sandbox.target")?;
                if world.get::<Position>(target.0)?.is_none() {
                    return Err(rejected(Some(id), "target must have sandbox.position2d"));
                }
            }
        }
        let player = player.ok_or_else(|| rejected(None, "expected exactly one player marker"))?;
        Ok(Self {
            instance,
            player,
            enemy_moves: Vec::new(),
        })
    }
}

pub(super) struct Accepted {
    pub document: JsonSceneDocument,
    pub active: Active,
}

pub(super) struct SceneDemo {
    pub source: PathBuf,
    limits: JsonSceneLimits,
    codecs: SceneCodecs<JsonValue>,
    pub accepted: Accepted,
    pub paused: bool,
}

impl SceneDemo {
    pub fn open(source: &Path) -> DemoResult<Self> {
        let source = std::path::absolute(source)?;
        let limits = JsonSceneLimits::default();
        let codecs = codecs()?;
        let accepted = Self::load(&source, limits, &codecs)?;
        Ok(Self {
            source,
            limits,
            codecs,
            accepted,
            paused: false,
        })
    }

    fn load(
        path: &Path,
        limits: JsonSceneLimits,
        codecs: &SceneCodecs<JsonValue>,
    ) -> DemoResult<Accepted> {
        let document = read_json(path, limits)?;
        let active = Active::build(&document, codecs)?;
        Ok(Accepted { document, active })
    }

    pub fn reset(&mut self) -> DemoResult<()> {
        let candidate = Active::build(&self.accepted.document, &self.codecs)?;
        self.accepted.active = candidate;
        Ok(())
    }

    pub fn reload(&mut self) -> DemoResult<()> {
        let candidate = Self::load(&self.source, self.limits, &self.codecs)?;
        self.accepted = candidate;
        Ok(())
    }

    pub fn save(&self, destination: &Path) -> DemoResult<()> {
        if self.source == destination || same_existing_path(&self.source, destination) {
            return Err(rejected(
                None,
                "authored output would overwrite the configured source",
            ));
        }
        if let Some(parent) = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        write_json(destination, &self.accepted.document, self.limits)?;
        Ok(())
    }

    pub fn name(&self) -> Option<&str> {
        let active = &self.accepted.active;
        active
            .instance
            .world()
            .get::<Name>(active.player)
            .ok()
            .flatten()
            .map(|name| name.0.as_str())
    }
}

fn same_existing_path(first: &Path, second: &Path) -> bool {
    match (first.canonicalize(), second.canonicalize()) {
        (Ok(first), Ok(second)) => first == second,
        _ => false,
    }
}
