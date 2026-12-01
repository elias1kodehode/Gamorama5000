//! Staged authored scenes with an optional centered 2D collider per body.

use std::error::Error;
use std::fmt;
use std::time::{Duration, Instant};

use crate::ecs::Entity;
use crate::physics::runtime::{PhysicsRuntime2d, PresentationScale2d, RuntimeError};
use crate::physics::{BodyDesc2d, BodyId, ColliderDesc2d, StepConfig2d};

use super::instance::find_binding;
use super::{
    CodecRegistrationError, ComponentKey, DecodeError, EntityResolver, SceneCodecs, SceneDocument,
    SceneEntityId, SceneInstantiationError, instantiate,
};

#[cfg(feature = "scene-json")]
mod json;
#[cfg(feature = "scene-json")]
pub use json::register_json_body_codec;

#[cfg(test)]
mod tests;

pub const BODY_KEY: &str = "gamorama5000.physics_body2d";
pub const BODY_VERSION: u32 = 1;

/// Initial physical settings. The staged copy is consumed when binding the
/// authoritative body. The source document remains independently authored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthoredBody2d {
    pub body: BodyDesc2d,
    pub collider: Option<ColliderDesc2d>,
}

/// Register the reserved physics component for an application-owned payload format.
pub fn register_body_codec<P>(
    codecs: &mut SceneCodecs<P>,
    decode: impl Fn(&P, &EntityResolver<'_>) -> Result<AuthoredBody2d, DecodeError> + 'static,
) -> Result<(), CodecRegistrationError> {
    codecs.register_engine(
        ComponentKey::new(BODY_KEY).expect("fixed physics component key"),
        BODY_VERSION,
        decode,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsSceneConfig {
    pub step: StepConfig2d,
    pub scale: PresentationScale2d,
    pub catch_up_limit: u8,
}

impl Default for PhysicsSceneConfig {
    fn default() -> Self {
        Self {
            step: StepConfig2d::default(),
            scale: PresentationScale2d::default(),
            catch_up_limit: 4,
        }
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PhysicsSceneError {
    Scene(SceneInstantiationError),
    Runtime(RuntimeError),
    Body {
        entity: SceneEntityId,
        operation: &'static str,
        source: RuntimeError,
    },
}

impl fmt::Display for PhysicsSceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scene(e) => write!(f, "staging authored ECS: {e}"),
            Self::Runtime(e) => write!(f, "creating scene physics runtime: {e}"),
            Self::Body {
                entity,
                operation,
                source,
            } => write!(
                f,
                "entity {} component {BODY_KEY} v{BODY_VERSION} ({operation}): {source}",
                entity.get()
            ),
        }
    }
}

impl Error for PhysicsSceneError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Scene(e) => Some(e),
            Self::Runtime(e) | Self::Body { source: e, .. } => Some(e),
        }
    }
}

/// One authored mapping and one integrated runtime. Runtime mutation can
/// invalidate authored bindings, but does not rebind them to replacement slots.
pub struct PhysicsSceneInstance {
    bindings: Vec<(SceneEntityId, Entity)>,
    runtime: PhysicsRuntime2d,
}

impl PhysicsSceneInstance {
    pub fn runtime(&self) -> &PhysicsRuntime2d {
        &self.runtime
    }
    pub fn runtime_mut(&mut self) -> &mut PhysicsRuntime2d {
        &mut self.runtime
    }
    pub fn binding_count(&self) -> usize {
        self.bindings.len()
    }

    pub fn resolve(&self, id: SceneEntityId) -> Option<Entity> {
        find_binding(&self.bindings, id).filter(|&entity| self.runtime.ecs().is_alive(entity))
    }

    pub fn body_for(&self, id: SceneEntityId) -> Option<BodyId> {
        self.runtime.body_for(self.resolve(id)?)
    }
}

/// Instantiation timings. Generic ECS staging includes schema validation and
/// codec reconstruction. Association includes initial presentation insertion.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct PhysicsSceneTimings {
    pub ecs_staging: Duration,
    pub physics_construction: Duration,
    pub association: Duration,
    pub total: Duration,
}

/// Build and validate a new scene for explicit activation by the caller.
/// A failure discards all staged entities, bodies, colliders and bindings.
///
/// ```
/// use gamorama5000_engine::physics::{BodyDesc2d, BodyMode2d, Pose2d};
/// use gamorama5000_engine::scene::{ComponentKey, ComponentRecord, SceneCodecs, SceneDocument};
/// use gamorama5000_engine::scene::physics::{AuthoredBody2d, BODY_KEY, BODY_VERSION,
///     PhysicsSceneConfig, instantiate_physics};
///
/// let mut codecs = SceneCodecs::new();
/// gamorama5000_engine::scene::physics::register_body_codec(&mut codecs,
///     |body: &AuthoredBody2d, _| Ok(*body))?;
/// let mut document = SceneDocument::new();
/// let floor = document.create_entity()?;
/// document.add_component(floor, ComponentRecord { key: ComponentKey::new(BODY_KEY)?,
///     version: BODY_VERSION, payload: AuthoredBody2d {
///         body: BodyDesc2d { pose: Pose2d::default(), mode: BodyMode2d::Static }, collider: None,
///     },
/// })?;
/// let scene = instantiate_physics(&document, &codecs, PhysicsSceneConfig::default())?;
/// let handle = scene.body_for(floor).unwrap();
/// assert_eq!(scene.runtime().physics().body(handle)?.pose.position, [0.0, 0.0]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn instantiate_physics<P>(
    document: &SceneDocument<P>,
    codecs: &SceneCodecs<P>,
    config: PhysicsSceneConfig,
) -> Result<PhysicsSceneInstance, PhysicsSceneError> {
    build(document, codecs, config, false).map(|(instance, _)| instance)
}

#[cfg(feature = "profiling")]
pub fn instantiate_physics_profiled<P>(
    document: &SceneDocument<P>,
    codecs: &SceneCodecs<P>,
    config: PhysicsSceneConfig,
) -> Result<(PhysicsSceneInstance, PhysicsSceneTimings), PhysicsSceneError> {
    build(document, codecs, config, true)
}

fn build<P>(
    document: &SceneDocument<P>,
    codecs: &SceneCodecs<P>,
    config: PhysicsSceneConfig,
    profile: bool,
) -> Result<(PhysicsSceneInstance, PhysicsSceneTimings), PhysicsSceneError> {
    let start = profile.then(Instant::now);
    let (ecs, bindings) = instantiate(document, codecs)
        .map_err(PhysicsSceneError::Scene)?
        .into_parts();
    let mut times = PhysicsSceneTimings {
        ecs_staging: elapsed(start),
        ..PhysicsSceneTimings::default()
    };
    let mut runtime =
        PhysicsRuntime2d::with_ecs(ecs, config.step, config.scale, config.catch_up_limit)
            .map_err(PhysicsSceneError::Runtime)?;
    runtime
        .ecs_mut()
        .register::<AuthoredBody2d>()
        .map_err(|e| PhysicsSceneError::Runtime(RuntimeError::Component(e)))?;
    for &(id, entity) in &bindings {
        let at = |operation, source| PhysicsSceneError::Body {
            entity: id,
            operation,
            source,
        };
        let Some(authored) = runtime
            .ecs_mut()
            .remove::<AuthoredBody2d>(entity)
            .map_err(|e| at("consume authored description", RuntimeError::Entity(e)))?
        else {
            continue;
        };
        let phase = profile.then(Instant::now);
        let body = runtime
            .create_body(authored.body)
            .map_err(|e| at("create body", RuntimeError::Physics(e)))?;
        if let Some(collider) = authored.collider {
            runtime
                .attach_collider(body, collider)
                .map_err(|e| at("attach collider", RuntimeError::Physics(e)))?;
        }
        times.physics_construction += elapsed(phase);
        let phase = profile.then(Instant::now);
        runtime
            .bind(entity, body)
            .map_err(|e| at("associate and publish pose", e))?;
        times.association += elapsed(phase);
    }
    times.total = elapsed(start);
    Ok((PhysicsSceneInstance { bindings, runtime }, times))
}

fn elapsed(start: Option<Instant>) -> Duration {
    start.map_or(Duration::ZERO, |start| start.elapsed())
}
