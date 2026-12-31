use std::error::Error;
use std::fmt;

use crate::ecs::Entity;
use crate::scene::SceneEntityId;

/// Read-only entity lookup scoped to the current scene reconstruction.
///
/// A decoder decides how its payload represents an optional reference.
/// Use [Self::require] for every supplied ID, including one in an optional
/// field. That preserves the distinction between absence and a dangling ID.
///
/// ```compile_fail,E0599
/// use gamorama5000_engine::scene::{ComponentKey, SceneCodecs};
/// let mut codecs = SceneCodecs::<()>::new();
/// codecs.register::<()>(ComponentKey::new("demo.marker").unwrap(), 1, |_, resolver| {
///     resolver.spawn(());
///     Ok(())
/// }).unwrap();
/// ```
pub struct EntityResolver<'a> {
    lookup: &'a dyn Fn(SceneEntityId) -> Option<Entity>,
}

impl<'a> EntityResolver<'a> {
    pub(in crate::scene) fn new(lookup: &'a dyn Fn(SceneEntityId) -> Option<Entity>) -> Self {
        Self { lookup }
    }

    /// Return the handle associated with an authored ID, if present.
    pub fn lookup(&self, id: SceneEntityId) -> Option<Entity> {
        (self.lookup)(id)
    }

    /// Resolve a supplied ID or report a missing reference target.
    pub fn require(&self, id: SceneEntityId) -> Result<Entity, MissingEntityReference> {
        self.lookup(id).ok_or(MissingEntityReference { target: id })
    }
}

/// An authored reference names a target absent from the resolver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingEntityReference {
    pub target: SceneEntityId,
}

impl fmt::Display for MissingEntityReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "missing scene reference target {}", self.target.get())
    }
}

impl Error for MissingEntityReference {}

/// Read-only reverse entity lookup scoped to a scene encoding pass.
///
/// Maps live ECS [`Entity`] handles back to their persistent authored
/// [`SceneEntityId`]s so components referencing other entities round-trip
/// cleanly into authored documents.
pub struct EntityEncoder<'a> {
    lookup: &'a dyn Fn(Entity) -> Option<SceneEntityId>,
}

impl<'a> EntityEncoder<'a> {
    pub(in crate::scene) fn new(lookup: &'a dyn Fn(Entity) -> Option<SceneEntityId>) -> Self {
        Self { lookup }
    }

    /// Return the persistent authored ID associated with `entity`, if present.
    pub fn lookup(&self, entity: Entity) -> Option<SceneEntityId> {
        (self.lookup)(entity)
    }

    /// Resolve a runtime entity handle or report an unmapped reference target.
    pub fn require(&self, entity: Entity) -> Result<SceneEntityId, UnmappedEntityReference> {
        self.lookup(entity)
            .ok_or(UnmappedEntityReference { target: entity })
    }
}

/// A runtime entity reference has no persistent scene ID in the encoding scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnmappedEntityReference {
    pub target: Entity,
}

impl fmt::Display for UnmappedEntityReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "runtime entity {:?} has no persistent scene identity",
            self.target
        )
    }
}

impl Error for UnmappedEntityReference {}
