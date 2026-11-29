use std::error::Error;
use std::fmt;

use super::component::{Component, ComponentRegistry, RegistrationError};
use super::entity::{allocator::EntityAllocator, next_world_token};

/// Failure to establish a distinct world identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WorldCreationError {
    /// The process has issued every available world token.
    TokenExhausted,
}

impl fmt::Display for WorldCreationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("process-local ECS world tokens exhausted")
    }
}

impl Error for WorldCreationError {}

/// An independent component registry and entity identity domain.
///
/// A world keeps its identity when moved. Destroying a world does not make
/// its token available for reuse.
pub struct World {
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "tables first use the private allocator in 007B.2")
    )]
    entities: EntityAllocator,
    components: ComponentRegistry,
}

impl World {
    /// Create an empty world with a unique process-local identity.
    pub fn try_new() -> Result<Self, WorldCreationError> {
        let token = next_world_token().ok_or(WorldCreationError::TokenExhausted)?;
        Ok(Self {
            entities: EntityAllocator::new(token),
            components: ComponentRegistry::default(),
        })
    }

    /// Register a component type in this world. Repeating registration succeeds
    /// without adding a descriptor. A failed reservation leaves the registered
    /// set unchanged.
    pub fn register<T: Component>(&mut self) -> Result<(), RegistrationError> {
        self.components.register::<T>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::entity::allocator::{EntityError, Location};

    #[test]
    fn public_worlds_have_distinct_identity_and_reject_foreign_handles() {
        let mut first = World::try_new().unwrap();
        let mut second = World::try_new().unwrap();
        let location = Location { table: 0, row: 0 };
        let a = first.entities.prepare_allocate().unwrap().commit(location);
        let b = second.entities.prepare_allocate().unwrap().commit(location);

        assert_ne!(a, b);
        assert!(matches!(
            first.entities.location(b),
            Err(EntityError::ForeignWorld)
        ));
        assert!(matches!(
            second.entities.location(a),
            Err(EntityError::ForeignWorld)
        ));
        drop(first);
        let mut third = World::try_new().unwrap();
        let c = third.entities.prepare_allocate().unwrap().commit(location);
        assert_ne!(a, c);
        assert_ne!(b, c);
    }

    #[test]
    fn moving_a_world_preserves_its_identity() {
        let mut world = World::try_new().unwrap();
        let location = Location { table: 0, row: 0 };
        let entity = world.entities.prepare_allocate().unwrap().commit(location);
        let moved = Box::new(world);
        assert_eq!(moved.entities.location(entity).unwrap(), location);
    }

    #[test]
    fn registration_is_owned_by_each_world() {
        let mut first = World::try_new().unwrap();
        let mut second = World::try_new().unwrap();
        first.register::<String>().unwrap();
        first.register::<String>().unwrap();
        assert_eq!(first.components.registered_count(), 1);
        assert_eq!(second.components.registered_count(), 0);
        second.register::<String>().unwrap();
        second.register::<u32>().unwrap();
        assert_eq!(first.components.registered_count(), 1);
        assert_eq!(second.components.registered_count(), 2);
    }
}
