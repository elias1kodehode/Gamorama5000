//! Staged authored scenes with an optional centered 2D collider per body.

use std::error::Error;
use std::fmt;
use std::time::{Duration, Instant};

use crate::ecs::Entity;
use crate::physics::runtime::{PhysicsRuntime2d, PresentationScale2d, RuntimeError};
use crate::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, PhysicsError, PhysicsWorld2d,
    StepConfig2d,
};

use super::instance::find_binding;
use super::{
    CodecRegistrationError, ComponentKey, ComponentRecord, DecodeError, EncodeError,
    EntityResolver, SceneCodecError, SceneCodecErrorKind, SceneCodecs, SceneDocument,
    SceneEncodeError, SceneEntityId, SceneInstantiationError, SceneLimits, instantiate,
};

#[cfg(feature = "scene-json")]
mod json;
#[cfg(feature = "scene-json")]
pub use json::{
    decode_json_body, encode_json_body, encode_physics_json_scene, register_json_body_codec,
};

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
    /// Optional application-owned body tag (defaults to `0`).
    pub user_data: u64,
    /// Opts an attached sensor collider into continuous sensor observation
    /// (`set_sensor_continuous(collider, true)`) during instantiation.
    pub continuous_sensor: bool,
}

impl AuthoredBody2d {
    /// Construct an authored body description with default `user_data` (`0`)
    /// and `continuous_sensor` (`false`).
    pub fn new(body: BodyDesc2d, collider: Option<ColliderDesc2d>) -> Self {
        Self {
            body,
            collider,
            user_data: 0,
            continuous_sensor: false,
        }
    }

    /// Set the optional application-owned `u64` body tag.
    pub fn with_user_data(mut self, user_data: u64) -> Self {
        self.user_data = user_data;
        self
    }

    /// Opt the attached sensor collider into continuous sensor observation.
    pub fn with_continuous_sensor(mut self, continuous_sensor: bool) -> Self {
        self.continuous_sensor = continuous_sensor;
        self
    }

    /// Capture a live body (and optional attached collider) from `world` into
    /// an authored description, preserving pose, velocity, mass, collider,
    /// `user_data` tags, and continuous sensor opt-in.
    pub fn from_world(world: &PhysicsWorld2d, id: BodyId) -> Result<Self, PhysicsError> {
        let state = world.body(id)?;
        let mode = match state.kind {
            BodyKind::Static => BodyMode2d::Static,
            BodyKind::Kinematic => BodyMode2d::Kinematic {
                velocity: state.velocity,
            },
            BodyKind::Dynamic => BodyMode2d::Dynamic {
                velocity: state.velocity,
                mass: state
                    .mass
                    .expect("dynamic body state carries mass properties"),
            },
        };
        let (collider, continuous_sensor) = match state.collider {
            Some(collider_id) => (
                Some(world.collider(collider_id)?.desc),
                world.sensor_continuous_enabled(collider_id)?,
            ),
            None => (None, false),
        };
        Ok(Self {
            body: BodyDesc2d {
                pose: state.pose,
                mode,
            },
            collider,
            user_data: state.user_data,
            continuous_sensor,
        })
    }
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
    last_entity_id: u32,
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

/// Capture all live bound entities of a [`PhysicsSceneInstance`] back into a
/// checked [`SceneDocument`], encoding both bidirectional ECS codecs and live
/// `gamorama5000.physics_body2d` bodies (including `user_data` tags).
pub fn encode_physics_scene<P>(
    instance: &PhysicsSceneInstance,
    codecs: &SceneCodecs<P>,
    encode_body: impl Fn(&AuthoredBody2d) -> Result<P, EncodeError>,
    limits: SceneLimits,
) -> Result<SceneDocument<P>, SceneEncodeError> {
    let body_key = ComponentKey::new(BODY_KEY).expect("fixed physics component key");
    codecs.encode_world_with_extra(
        instance.runtime.ecs(),
        &instance.bindings,
        instance.last_entity_id,
        limits,
        |id, entity, _| {
            let Some(body_id) = instance.runtime.body_for(entity) else {
                return Ok(None);
            };
            let authored = AuthoredBody2d::from_world(instance.runtime.physics(), body_id)
                .map_err(|err| SceneCodecError {
                    entity: Some(id),
                    key: body_key.clone(),
                    version: BODY_VERSION,
                    kind: SceneCodecErrorKind::Encode(EncodeError::invalid_value_with_source(
                        "could not inspect bound physics body",
                        err,
                    )),
                })?;
            let payload = encode_body(&authored).map_err(|err| SceneCodecError {
                entity: Some(id),
                key: body_key.clone(),
                version: BODY_VERSION,
                kind: SceneCodecErrorKind::Encode(err),
            })?;
            Ok(Some(ComponentRecord {
                key: body_key.clone(),
                version: BODY_VERSION,
                payload,
            }))
        },
    )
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
///     version: BODY_VERSION, payload: AuthoredBody2d::new(
///         BodyDesc2d { pose: Pose2d::default(), mode: BodyMode2d::Static }, None,
///     ),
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
    let (ecs, bindings, last_entity_id) = instantiate(document, codecs)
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
            .create_body(authored.body.with_user_data(authored.user_data))
            .map_err(|e| at("create body", RuntimeError::Physics(e)))?;
        if let Some(collider) = authored.collider {
            let collider_id = runtime
                .attach_collider(body, collider)
                .map_err(|e| at("attach collider", RuntimeError::Physics(e)))?;
            if authored.continuous_sensor {
                runtime
                    .set_sensor_continuous(collider_id, true)
                    .map_err(|e| at("enable continuous sensor", RuntimeError::Physics(e)))?;
            }
        }
        times.physics_construction += elapsed(phase);
        let phase = profile.then(Instant::now);
        runtime
            .bind(entity, body)
            .map_err(|e| at("associate and publish pose", e))?;
        times.association += elapsed(phase);
    }
    times.total = elapsed(start);
    Ok((
        PhysicsSceneInstance {
            bindings,
            last_entity_id,
            runtime,
        },
        times,
    ))
}

fn elapsed(start: Option<Instant>) -> Duration {
    start.map_or(Duration::ZERO, |start| start.elapsed())
}
