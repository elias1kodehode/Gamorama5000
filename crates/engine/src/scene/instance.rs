use std::fmt;

use crate::ecs::{Entity, World};

use super::{EntityResolver, SceneCodecs, SceneDocument, SceneEntityId};

mod error;

pub use error::SceneInstantiationError;

/// An instantiated scene with its own runtime world and authored bindings.
///
/// The instance owns its components through the world. Its bindings are
/// private and keep their original runtime handles for the instance's
/// lifetime. Ordinary World mutations do not create or rebind authored IDs.
pub struct SceneInstance {
    world: World,
    bindings: Vec<(SceneEntityId, Entity)>,
    last_entity_id: u32,
}

impl fmt::Debug for SceneInstance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneInstance")
            .field("binding_count", &self.binding_count())
            .finish_non_exhaustive()
    }
}

impl SceneInstance {
    pub(super) fn into_parts(self) -> (World, Vec<(SceneEntityId, Entity)>, u32) {
        (self.world, self.bindings, self.last_entity_id)
    }

    pub(super) fn bindings(&self) -> &[(SceneEntityId, Entity)] {
        &self.bindings
    }

    pub(super) fn last_entity_id(&self) -> u32 {
        self.last_entity_id
    }

    /// Borrow the runtime world.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Borrow the runtime world for ordinary ECS operations.
    ///
    /// Despawning an entity invalidates its authored binding. With a different
    /// world in the instance, the original handles fail lookup. If the original
    /// world is restored, its still-live handles resolve again.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Return the originally bound entity if it is alive in the current world.
    ///
    /// A missing, destroyed or foreign entity returns `None`, even if
    /// the numeric runtime slot has been reused.
    pub fn resolve(&self, id: SceneEntityId) -> Option<Entity> {
        find_binding(&self.bindings, id).filter(|&entity| self.world.is_alive(entity))
    }

    /// Number of authored bindings established at instantiation.
    ///
    /// Includes bindings whose runtime entities have since been destroyed
    /// and excludes entities spawned during play.
    pub fn binding_count(&self) -> usize {
        self.bindings.len()
    }
}

pub(super) fn find_binding(
    bindings: &[(SceneEntityId, Entity)],
    id: SceneEntityId,
) -> Option<Entity> {
    bindings
        .binary_search_by_key(&id, |&(authored, _)| authored)
        .ok()
        .map(|index| bindings[index].1)
}

/// Construct a fresh runtime instance from a checked authored document.
///
/// All schemas are checked before creating a World. The new World gets
/// all authored identities before decoding begins, so references can
/// point forward, backward or to the same entity. The instance retains
/// no borrow of the document or the registry.
///
/// Recoverable errors discard the staging World. The application can
/// validate and activate a successful result explicitly. Decoder side
/// effects, payload interior mutability, panics and infallible allocation
/// failures are outside this guarantee.
///
/// ```
/// use gamorama5000_engine::ecs::Entity;
/// use gamorama5000_engine::scene::{
///     instantiate, ComponentKey, ComponentRecord, DecodeError, SceneCodecs,
///     SceneDocument, SceneEntityId,
/// };
///
/// struct Health(u32);
/// struct Target(Entity);
/// enum Payload {
///     Health(u32),
///     Target(SceneEntityId),
/// }
///
/// let health = ComponentKey::new("demo.health")?;
/// let target = ComponentKey::new("demo.target")?;
/// let mut codecs = SceneCodecs::new();
/// codecs.register::<Health>(health.clone(), 1, |payload, _| match payload {
///     Payload::Health(value) => Ok(Health(*value)),
///     _ => Err(DecodeError::invalid_payload("expected health")),
/// })?;
/// codecs.register::<Target>(target.clone(), 1, |payload, resolver| match payload {
///     Payload::Target(id) => Ok(Target(resolver.require(*id)?)),
///     _ => Err(DecodeError::invalid_payload("expected a target")),
/// })?;
///
/// let mut document = SceneDocument::new();
/// let player = document.create_entity()?;
/// let destination = document.create_entity()?;
/// document.add_component(player, ComponentRecord {
///     key: health.clone(), version: 1, payload: Payload::Health(100),
/// })?;
/// document.add_component(player, ComponentRecord {
///     key: target, version: 1, payload: Payload::Target(destination),
/// })?;
///
/// let mut instance = instantiate(&document, &codecs)?;
/// let entity = instance.resolve(player).unwrap();
/// let goal = instance.world().get::<Target>(entity)?.unwrap();
/// assert_eq!(Some(goal.0), instance.resolve(destination));
/// assert_eq!(instance.world().get::<Health>(entity)?.unwrap().0, 100);
/// instance.world_mut().get_mut::<Health>(entity)?.unwrap().0 = 80;
/// assert_eq!(instance.world().get::<Health>(entity)?.unwrap().0, 80);
/// assert!(matches!(
///     document.component(player, &health)?.unwrap().payload,
///     Payload::Health(100),
/// ));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn instantiate<P>(
    document: &SceneDocument<P>,
    codecs: &SceneCodecs<P>,
) -> Result<SceneInstance, SceneInstantiationError> {
    instantiate_with_binding_capacity(document, codecs, 0)
}

fn instantiate_with_binding_capacity<P>(
    document: &SceneDocument<P>,
    codecs: &SceneCodecs<P>,
    minimum_capacity: usize,
) -> Result<SceneInstance, SceneInstantiationError> {
    use SceneInstantiationError as Stage;

    codecs
        .validate_document(document)
        .map_err(Stage::SchemaPreflight)?;

    let mut world = World::try_new().map_err(Stage::WorldCreation)?;
    let mut bindings = Vec::new();
    bindings
        .try_reserve_exact(document.entities().len().max(minimum_capacity))
        .map_err(Stage::BindingReservation)?;
    codecs
        .register_components(&mut world)
        .map_err(Stage::ComponentRegistration)?;

    for row in document.entities() {
        let handle = world.spawn(()).map_err(|source| Stage::EntitySpawn {
            entity: row.id,
            source,
        })?;
        bindings.push((row.id, handle));
    }

    // All handles were spawned in this World. The remaining stage only
    // inserts components and cannot invalidate any of these identities.
    let lookup = |id| find_binding(&bindings, id);
    let resolver = EntityResolver::new(&lookup);
    for (row, &(_, handle)) in document.entities().iter().zip(&bindings) {
        for record in &row.components {
            codecs
                .reconstruct_component(&mut world, handle, row.id, record, &resolver)
                .map_err(Stage::ComponentReconstruction)?;
        }
    }

    Ok(SceneInstance {
        world,
        bindings,
        last_entity_id: document.last_entity_id(),
    })
}

#[cfg(test)]
mod observations;
#[cfg(test)]
mod tests;
