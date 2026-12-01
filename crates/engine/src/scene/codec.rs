//! Scene schema registration and typed ECS reconstruction.

use std::any::TypeId;
use std::num::NonZeroU32;

use crate::ecs::{Component, Entity, RegistrationError, World};

use super::{ComponentKey, ComponentRecord, SceneDocument, SceneEntityId};

mod error;
mod resolver;

pub use error::{CodecRegistrationError, DecodeError, SceneCodecError, SceneCodecErrorKind};
pub use resolver::{EntityResolver, MissingEntityReference};

type Reconstruct<P> =
    dyn Fn(&mut World, Entity, &P, &EntityResolver<'_>) -> Result<(), SceneCodecErrorKind>;

struct Codec<P> {
    key: ComponentKey,
    version: NonZeroU32,
    component_type: TypeId,
    register: fn(&mut World) -> Result<(), RegistrationError>,
    reconstruct: Box<Reconstruct<P>>,
}

/// Application-defined schemas that can reconstruct concrete ECS components.
///
/// Each registration requires an owned `Fn` callback stored for the lifetime
/// of the registry. It may capture owned configuration. The registry can be
/// reused through shared borrows. Payloads need no serialization, ownership
/// or thread-safety traits. Decoders should be deterministic and avoid
/// externally visible side effects.
///
/// ```
/// use gamorama5000_engine::scene::{
///     ComponentKey, ComponentRecord, DecodeError, SceneCodecs, SceneDocument,
/// };
///
/// struct Health(u32);
/// struct Name(String);
///
/// let mut codecs = SceneCodecs::<String>::new();
/// codecs.register::<Health>(ComponentKey::new("demo.health")?, 1, |text, _| {
///     text.parse().map(Health).map_err(|err| {
///         DecodeError::invalid_payload_with_source("expected unsigned health", err)
///     })
/// })?;
/// let prefix = String::from("NPC ");
/// codecs.register::<Name>(ComponentKey::new("demo.name")?, 1, move |text, _| {
///     if text.is_empty() {
///         return Err(DecodeError::invalid_payload("name must be nonempty"));
///     }
///     Ok(Name(format!("{prefix}{text}")))
/// })?;
///
/// let mut document = SceneDocument::new();
/// let id = document.create_entity()?;
/// document.add_component(id, ComponentRecord {
///     key: ComponentKey::new("demo.health")?,
///     version: 1,
///     payload: "50".into(),
/// })?;
/// codecs.validate_document(&document)?;
/// assert_eq!(codecs.schemas().len(), 2);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Use `move` to transfer owned configuration into a registered decoder.
/// A callback borrowing configuration that can expire cannot be stored.
///
/// ```compile_fail,E0373
/// use gamorama5000_engine::scene::{ComponentKey, SceneCodecs};
/// let mut codecs = SceneCodecs::<()>::new();
/// let label = String::from("enemy");
/// codecs.register::<String>(ComponentKey::new("demo.name").unwrap(), 1, |_, _| {
///     Ok(label.clone())
/// }).unwrap();
/// ```
pub struct SceneCodecs<P> {
    codecs: Vec<Codec<P>>,
}

impl<P> Default for SceneCodecs<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P> SceneCodecs<P> {
    /// Create an empty registry.
    pub const fn new() -> Self {
        Self { codecs: Vec::new() }
    }

    /// Register one primary key and nonzero version for component type `T`.
    ///
    /// The key and callback are consumed even if validation or reservation
    /// fails. Rejected registrations preserve existing codecs. Supported
    /// collection reservation failures are returned. Box allocation and
    /// user-supplied destructor panics are outside that guarantee.
    pub fn register<T: Component>(
        &mut self,
        key: ComponentKey,
        version: u32,
        decode: impl Fn(&P, &EntityResolver<'_>) -> Result<T, DecodeError> + 'static,
    ) -> Result<(), CodecRegistrationError> {
        self.register_with_reserve(key, version, decode, 1)
    }

    fn register_with_reserve<T: Component>(
        &mut self,
        key: ComponentKey,
        version: u32,
        decode: impl Fn(&P, &EntityResolver<'_>) -> Result<T, DecodeError> + 'static,
        additional: usize,
    ) -> Result<(), CodecRegistrationError> {
        self.register_schema(key, version, decode, additional, false)
    }

    pub(super) fn register_engine<T: Component>(
        &mut self,
        key: ComponentKey,
        version: u32,
        decode: impl Fn(&P, &EntityResolver<'_>) -> Result<T, DecodeError> + 'static,
    ) -> Result<(), CodecRegistrationError> {
        self.register_schema(key, version, decode, 1, true)
    }

    fn register_schema<T: Component>(
        &mut self,
        key: ComponentKey,
        version: u32,
        decode: impl Fn(&P, &EntityResolver<'_>) -> Result<T, DecodeError> + 'static,
        additional: usize,
        engine: bool,
    ) -> Result<(), CodecRegistrationError> {
        let Some(version) = NonZeroU32::new(version) else {
            return Err(CodecRegistrationError::InvalidVersion { key });
        };
        if !engine && key.as_str().split('.').next() == Some(ComponentKey::ENGINE_NAMESPACE) {
            return Err(CodecRegistrationError::ReservedNamespace { key });
        }
        let index = match self.codec_index(&key) {
            Ok(_) => return Err(CodecRegistrationError::DuplicateKey { key }),
            Err(index) => index,
        };
        let component_type = TypeId::of::<T>();
        if let Some(existing) = self
            .codecs
            .iter()
            .find(|codec| codec.component_type == component_type)
        {
            return Err(CodecRegistrationError::DuplicateType {
                key,
                registered_as: existing.key.clone(),
            });
        }
        if let Err(source) = self.codecs.try_reserve(additional.max(1)) {
            return Err(CodecRegistrationError::ReservationFailed { key, source });
        }
        self.codecs.insert(
            index,
            Codec {
                key,
                version,
                component_type,
                register: World::register::<T>,
                reconstruct: Box::new(move |world, entity, payload, resolver| {
                    let value = decode(payload, resolver).map_err(SceneCodecErrorKind::Decode)?;
                    if world
                        .get::<T>(entity)
                        .map_err(SceneCodecErrorKind::TargetAccess)?
                        .is_some()
                    {
                        return Err(SceneCodecErrorKind::ReconstructionConflict);
                    }
                    // The exclusive borrow prevents changes between checking and inserting.
                    world
                        .insert(entity, value)
                        .map_err(SceneCodecErrorKind::ComponentInsertion)?;
                    Ok(())
                }),
            },
        );
        Ok(())
    }

    /// Inspect a supported version by key.
    pub fn version(&self, key: &ComponentKey) -> Option<u32> {
        self.codec_index(key)
            .ok()
            .map(|index| self.codecs[index].version.get())
    }

    /// Inspect all supported schemas in stable key order.
    pub fn schemas(&self) -> impl ExactSizeIterator<Item = (&ComponentKey, u32)> {
        self.codecs
            .iter()
            .map(|codec| (&codec.key, codec.version.get()))
    }

    /// Check every authored key and exact version in canonical order.
    ///
    /// Returns the first incompatibility. This only checks schema identity
    /// and version. It does not run decoders or validate payloads or references.
    pub fn validate_document(&self, document: &SceneDocument<P>) -> Result<(), SceneCodecError> {
        for entity in document.entities() {
            for record in &entity.components {
                self.codec_for(entity.id, record)?;
            }
        }
        Ok(())
    }

    pub(super) fn register_components(&self, world: &mut World) -> Result<(), SceneCodecError> {
        for codec in &self.codecs {
            (codec.register)(world).map_err(|error| SceneCodecError {
                entity: None,
                key: codec.key.clone(),
                version: codec.version.get(),
                kind: SceneCodecErrorKind::ComponentRegistration(error),
            })?;
        }
        Ok(())
    }

    /// Reconstruct one component on a newly staged entity. Its world must
    /// already have the codec types registered, and its target must lack
    /// the component. Decode, check the target, then move the value into it.
    pub(super) fn reconstruct_component(
        &self,
        world: &mut World,
        target: Entity,
        id: SceneEntityId,
        record: &ComponentRecord<P>,
        resolver: &EntityResolver<'_>,
    ) -> Result<(), SceneCodecError> {
        let codec = self.codec_for(id, record)?;
        (codec.reconstruct)(world, target, &record.payload, resolver)
            .map_err(|kind| record_error(id, record, kind))
    }

    fn codec_index(&self, key: &ComponentKey) -> Result<usize, usize> {
        self.codecs.binary_search_by(|codec| codec.key.cmp(key))
    }

    fn codec_for(
        &self,
        id: SceneEntityId,
        record: &ComponentRecord<P>,
    ) -> Result<&Codec<P>, SceneCodecError> {
        let index = self
            .codec_index(&record.key)
            .map_err(|_| record_error(id, record, SceneCodecErrorKind::UnknownCodec))?;
        let codec = &self.codecs[index];
        if record.version != codec.version.get() {
            return Err(record_error(
                id,
                record,
                SceneCodecErrorKind::UnsupportedVersion {
                    expected: codec.version.get(),
                },
            ));
        }
        Ok(codec)
    }
}

fn record_error<P>(
    id: SceneEntityId,
    record: &ComponentRecord<P>,
    kind: SceneCodecErrorKind,
) -> SceneCodecError {
    SceneCodecError {
        entity: Some(id),
        key: record.key.clone(),
        version: record.version,
        kind,
    }
}

#[cfg(test)]
mod tests;
