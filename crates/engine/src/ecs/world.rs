use std::any::{TypeId, type_name};
use std::error::Error;
use std::fmt;

use super::EntityError;
use super::archetype::{Archetype, Archetypes};
use super::bundle::{self, Bundle};
use super::component::{Component, ComponentId, ComponentRegistry, RegistrationError};
use super::detached::Detached;
use super::diagnostics::WorldDiagnostics;
use super::entity::{
    Entity,
    allocator::{EntityAllocator, Location},
    next_world_token,
};
use super::query::{self, Query, QueryError, ReadQuery};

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
    entities: EntityAllocator,
    components: ComponentRegistry,
    archetypes: Archetypes,
    detached: Detached,
}

impl World {
    /// Inspect entity counts, retained tables and estimated backing storage.
    ///
    /// Visits retained tables, signatures and column metadata and scratch
    /// slots. No entity rows or component values are traversed.
    pub fn diagnostics(&self) -> WorldDiagnostics {
        let mut result = WorldDiagnostics::default();
        self.entities.diagnose(&mut result);
        self.components.diagnose(&mut result);
        self.archetypes.diagnose(&mut result);
        self.detached.diagnose(&mut result);
        result
    }

    /// Create an empty world with a unique process-local identity.
    pub fn try_new() -> Result<Self, WorldCreationError> {
        let token = next_world_token().ok_or(WorldCreationError::TokenExhausted)?;
        Ok(Self {
            entities: EntityAllocator::new(token),
            components: ComponentRegistry::default(),
            archetypes: Archetypes::default(),
            detached: Detached::default(),
        })
    }

    /// Register a component type in this world. Repeating registration succeeds
    /// without adding a descriptor. A failed reservation leaves the registered
    /// set unchanged.
    pub fn register<T: Component>(&mut self) -> Result<(), RegistrationError> {
        self.components.register::<T>()
    }

    /// Spawn an entity from a tuple of registered components.
    ///
    /// Use `()` for an empty entity. If preparation fails, the bundle is
    /// dropped and live entities retain their logical state.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Result<Entity, EntityError> {
        self.spawn_with_capacity(bundle, 1)
    }

    fn spawn_with_capacity<B: Bundle>(
        &mut self,
        bundle: B,
        column_additional: usize,
    ) -> Result<Entity, EntityError> {
        self.detached.finish();
        let (ids, len) = bundle::components::<B>(&self.components)?;
        let mut signature = ids;
        let table = self
            .archetypes
            .resolve(&mut signature[..len], &self.components)?;
        let target = self.archetypes.get_mut(table);
        target.validate_columns(&self.components);
        let prepared = self.entities.prepare_allocate()?;
        let row = target.reserve_row(column_additional)?;

        bundle::append(bundle, target, &ids[..len]);
        target.rows.push(prepared.local());
        Ok(prepared.commit(Location { table, row }))
    }

    /// Return whether the handle designates a live entity in this world.
    pub fn is_alive(&self, entity: Entity) -> bool {
        self.entities.location(entity).is_ok()
    }

    /// Borrow a component. A registered component missing from a live
    /// entity returns `Ok(None)`.
    pub fn get<T: Component>(&self, entity: Entity) -> Result<Option<&T>, EntityError> {
        let (location, id) = self.component_location::<T>(entity)?;
        let table = self.archetypes.get(location.table);
        Ok(table
            .column_index(id)
            .map(|column| &table.columns[column].values::<T>()[location.row as usize]))
    }

    /// Borrow a component exclusively. A registered component missing from
    /// a live entity returns `Ok(None)`.
    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Result<Option<&mut T>, EntityError> {
        let (location, id) = self.component_location::<T>(entity)?;
        let table = self.archetypes.get_mut(location.table);
        Ok(table
            .column_index(id)
            .map(|column| &mut table.columns[column].values_mut::<T>()[location.row as usize]))
    }

    /// Visit each live entity containing every requested component, with
    /// exclusive access to declared writes. Returns the number visited.
    ///
    /// Validation proceeds in tuple order before any callback. At each entry,
    /// the component must be registered and must not repeat an earlier type.
    /// Visit order is unspecified, and row references cannot escape a callback.
    ///
    /// Callback panics propagate. Prior component writes remain, while live
    /// identities and component memberships are unchanged.
    pub fn for_each<Q, F>(&mut self, callback: F) -> Result<usize, QueryError>
    where
        Q: Query,
        F: for<'row> FnMut(Entity, Q::Item<'row>),
    {
        query::run::<Q, F>(
            &self.components,
            self.archetypes.tables_mut(),
            self.entities.world_token(),
            callback,
        )
    }

    /// Visit each live entity containing every requested component using only
    /// shared borrows. Returns the number visited.
    ///
    /// Validation and visit-order rules are the same as for [Self::for_each].
    pub fn for_each_read<Q, F>(&self, callback: F) -> Result<usize, QueryError>
    where
        Q: ReadQuery,
        F: for<'row> FnMut(Entity, Q::Item<'row>),
    {
        query::run_read::<Q, F>(
            &self.components,
            self.archetypes.tables(),
            self.entities.world_token(),
            callback,
        )
    }

    #[cfg(test)]
    pub(super) fn query_inputs(
        &mut self,
    ) -> (
        &ComponentRegistry,
        &mut [Archetype],
        super::entity::WorldToken,
    ) {
        (
            &self.components,
            self.archetypes.tables_mut(),
            self.entities.world_token(),
        )
    }

    /// Insert a registered component or replace its value in place.
    ///
    /// Returns the previous value when present. A preparation error drops
    /// the supplied value and preserves the live component state.
    pub fn insert<T: Component>(
        &mut self,
        entity: Entity,
        value: T,
    ) -> Result<Option<T>, EntityError> {
        self.insert_with_capacity(entity, value, 1)
    }

    fn insert_with_capacity<T: Component>(
        &mut self,
        entity: Entity,
        value: T,
        column_additional: usize,
    ) -> Result<Option<T>, EntityError> {
        self.detached.finish();
        let (location, id) = self.component_location::<T>(entity)?;
        let table = self.archetypes.get_mut(location.table);
        if let Some(column) = table.column_index(id) {
            let current = &mut table.columns[column].values_mut::<T>()[location.row as usize];
            return Ok(Some(std::mem::replace(current, value)));
        }
        self.migrate(entity, location, id, Some(value), column_additional)
    }

    /// Remove a registered component and return the owned value when present.
    pub fn remove<T: Component>(&mut self, entity: Entity) -> Result<Option<T>, EntityError> {
        self.detached.finish();
        let (location, id) = self.component_location::<T>(entity)?;
        if self
            .archetypes
            .get(location.table)
            .column_index(id)
            .is_none()
        {
            return Ok(None);
        }
        self.migrate(entity, location, id, None, 1)
    }

    /// Destroy an entity and invalidate its handle before dropping its components.
    ///
    /// If a destructor panics, despawn is already committed. Unprocessed
    /// values stay owned by the world and are handled before the next
    /// structural operation. Destructor panics propagate to the caller.
    pub fn despawn(&mut self, entity: Entity) -> Result<(), EntityError> {
        self.despawn_with_capacity(entity, 1)
    }

    fn despawn_with_capacity(
        &mut self,
        entity: Entity,
        column_additional: usize,
    ) -> Result<(), EntityError> {
        self.detached.finish();
        let location = self.entities.location(entity)?;
        let table = self.archetypes.get_mut(location.table);
        let row = location.row as usize;
        assert_eq!(table.rows[row], entity.local());
        table.validate_columns(&self.components);
        let displaced = displaced_entity(table, location, entity, &self.entities);
        let mut release = self.entities.prepare_release(entity)?;
        debug_assert_eq!(release.location(), location);
        self.detached
            .prepare(&table.signature, &self.components, column_additional)?;

        self.detached.detach_row(table, row);
        table.rows.swap_remove(row);
        if let Some(displaced) = displaced {
            release.repair_displaced(displaced);
        }
        release.commit();
        self.detached.finish();
        Ok(())
    }

    fn migrate<T: Component>(
        &mut self,
        entity: Entity,
        location: Location,
        edited: ComponentId,
        added: Option<T>,
        column_additional: usize,
    ) -> Result<Option<T>, EntityError> {
        let source = self.archetypes.get(location.table);
        source.validate_columns(&self.components);
        let displaced = displaced_entity(source, location, entity, &self.entities);
        let adding = added.is_some();
        let mut signature = Vec::new();
        let target_len = if adding {
            source.signature.len() + 1
        } else {
            source.signature.len() - 1
        };
        signature
            .try_reserve_exact(target_len)
            .map_err(EntityError::ReservationFailed)?;
        for &id in &source.signature {
            if id != edited {
                signature.push(id);
            }
        }
        if adding {
            signature.push(edited);
        }
        let target_id = self.archetypes.resolve(&mut signature, &self.components)?;
        let [source, target] = self.archetypes.disjoint_mut(location.table, target_id);
        target.validate_columns(&self.components);
        let target_row = target.reserve_row(column_additional)?;

        // Both tables' signatures, types and lengths are known, all growth
        // has succeeded, and both affected source locations were validated.
        let row = location.row as usize;
        let removed = if let Some(value) = added {
            let column = target
                .column_index(edited)
                .expect("added component is in target");
            target.columns[column].values_mut::<T>().push(value);
            None
        } else {
            let column = source
                .column_index(edited)
                .expect("removed component is in source");
            Some(source.columns[column].values_mut::<T>().swap_remove(row))
        };
        for (&id, to) in target.signature.iter().zip(&mut target.columns) {
            if id != edited {
                let from = source
                    .column_index(id)
                    .expect("target retains only shared components");
                source.columns[from].move_row_to(row, to.as_mut());
            }
        }
        target.rows.push(source.rows.swap_remove(row));
        if let Some(displaced) = displaced {
            self.entities
                .set_location(displaced, location)
                .expect("preflight validated displaced identity");
        }
        self.entities
            .set_location(
                entity,
                Location {
                    table: target_id,
                    row: target_row,
                },
            )
            .expect("preflight validated migrating identity");
        Ok(removed)
    }

    fn component_location<T: Component>(
        &self,
        entity: Entity,
    ) -> Result<(Location, ComponentId), EntityError> {
        let location = self.entities.location(entity)?;
        let id = self.components.id(TypeId::of::<T>(), type_name::<T>())?;
        let table = self.archetypes.get(location.table);
        assert_eq!(table.rows[location.row as usize], entity.local());
        Ok((location, id))
    }
}

fn displaced_entity(
    table: &Archetype,
    location: Location,
    entity: Entity,
    entities: &EntityAllocator,
) -> Option<Entity> {
    let last = table.rows.len() - 1;
    if location.row as usize == last {
        return None;
    }
    let displaced = entity.in_same_world(table.rows[last]);
    assert_eq!(
        entities
            .location(displaced)
            .expect("last row owns a live identity"),
        Location {
            table: location.table,
            row: u32::try_from(last).expect("table row fits")
        },
    );
    Some(displaced)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod observations;
