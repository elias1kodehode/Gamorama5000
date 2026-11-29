mod allocator;
mod columns;
mod kernels;

use crate::{Component, Components, EditError, Entity, Kernel, Kind, Memory, Query, World};

use self::allocator::{Allocator, Location, MISSING_TABLE};
use self::columns::Columns;

const SIGNATURE_COUNT: usize = 1 << Kind::ALL.len();
const _: () = assert!(SIGNATURE_COUNT <= MISSING_TABLE as usize);

fn bit(kind: Kind) -> u16 {
    1 << kind as u16
}

/// Archetype ECS candidate for the isolated comparison.
pub struct ArchetypeWorld {
    allocator: Allocator,
    tables: Vec<Archetype>,
    // A signature indexes this fixed mapping. IDs remain stable as tables grow.
    signatures: Box<[u16; SIGNATURE_COUNT]>,
}

struct Archetype {
    signature: u16,
    entities: Vec<Entity>,
    columns: Columns,
}

impl Default for ArchetypeWorld {
    fn default() -> Self {
        Self {
            allocator: Allocator::default(),
            tables: Vec::new(),
            signatures: Box::new([MISSING_TABLE; SIGNATURE_COUNT]),
        }
    }
}

impl ArchetypeWorld {
    fn table_id(&mut self, signature: u16) -> u16 {
        let slot = &mut self.signatures[usize::from(signature)];
        if *slot == MISSING_TABLE {
            // Every signature can create at most one table, and the number of
            // signatures statically fits below MISSING_TABLE.
            *slot = self.tables.len() as u16;
            self.tables.push(Archetype {
                signature,
                entities: Vec::new(),
                columns: Columns::new(signature),
            });
        }
        *slot
    }

    fn location(&self, entity: Entity) -> Result<Location, EditError> {
        self.allocator
            .location(entity)
            .ok_or(EditError::InvalidEntity)
    }

    fn migrate(
        &mut self,
        entity: Entity,
        source: Location,
        signature: u16,
        added: Option<Component>,
    ) -> Option<Component> {
        let target_id = self.table_id(signature);
        let [from, to] = self
            .tables
            .get_disjoint_mut([usize::from(source.table), usize::from(target_id)])
            .expect("a signature change resolves to two different tables");
        let target = Location {
            table: target_id,
            // The migrating entity already owns an index. A different table
            // has room for its row within the same u32 index universe.
            row: u32::try_from(to.entities.len()).expect("destination row fits in u32"),
        };
        let row = source.row as usize;
        let removed = from.columns.transfer_row(row, &mut to.columns);
        if let Some(value) = added {
            debug_assert!(removed.is_none());
            to.columns.push_component(value);
        }
        let moved = from.remove_identity(row, entity);
        to.entities.push(entity);
        if let Some(moved) = moved {
            self.allocator.relocate(moved, source);
        }
        self.allocator.relocate(entity, target);
        removed
    }
}

impl Archetype {
    fn spawn(
        &mut self,
        allocator: &mut Allocator,
        table: u16,
        components: &Components,
    ) -> Option<Entity> {
        let row = u32::try_from(self.entities.len()).ok()?;
        let entity = allocator.spawn(Location { table, row })?;
        if self.signature != 0 {
            self.columns.push_bundle(components);
        }
        self.entities.push(entity);
        Some(entity)
    }

    fn remove_identity(&mut self, row: usize, expected: Entity) -> Option<Entity> {
        let entity = self.entities.swap_remove(row);
        debug_assert_eq!(entity, expected);
        self.entities.get(row).copied()
    }
}

impl World for ArchetypeWorld {
    const NAME: &'static str = "archetype";

    fn spawn(&mut self, components: Components) -> Option<Entity> {
        let id = self.table_id(Columns::bundle_signature(&components));
        self.tables[usize::from(id)].spawn(&mut self.allocator, id, &components)
    }

    fn spawn_empty(&mut self) -> Option<Entity> {
        let id = self.table_id(0);
        self.tables[usize::from(id)].spawn(&mut self.allocator, id, &Components::default())
    }

    fn spawn_batch(&mut self, row: Components, count: usize, out: &mut Vec<Entity>) -> usize {
        if count == 0 {
            return 0;
        }
        let id = self.table_id(Columns::bundle_signature(&row));
        let table = &mut self.tables[usize::from(id)];
        let start = out.len();
        for _ in 0..count {
            let Some(entity) = table.spawn(&mut self.allocator, id, &row) else {
                break;
            };
            out.push(entity);
        }
        out.len() - start
    }

    fn despawn(&mut self, entity: Entity) -> bool {
        let Some(location) = self.allocator.despawn(entity) else {
            return false;
        };
        let table = &mut self.tables[usize::from(location.table)];
        let row = location.row as usize;
        if table.signature != 0 {
            table.columns.remove_row(row);
        }
        if let Some(moved) = table.remove_identity(row, entity) {
            self.allocator.relocate(moved, location);
        }
        true
    }

    fn is_alive(&self, entity: Entity) -> bool {
        self.allocator.location(entity).is_some()
    }

    fn insert(&mut self, entity: Entity, value: Component) -> Result<Option<Component>, EditError> {
        let source = self.location(entity)?;
        let table = &mut self.tables[usize::from(source.table)];
        let added = bit(value.kind());
        if table.signature & added != 0 {
            return Ok(Some(table.columns.replace(source.row as usize, value)));
        }
        let signature = table.signature | added;
        self.migrate(entity, source, signature, Some(value));
        Ok(None)
    }

    fn remove(&mut self, entity: Entity, kind: Kind) -> Result<Option<Component>, EditError> {
        let source = self.location(entity)?;
        let signature = self.tables[usize::from(source.table)].signature;
        let removed = bit(kind);
        if signature & removed == 0 {
            return Ok(None);
        }
        Ok(self.migrate(entity, source, signature & !removed, None))
    }

    fn get(&self, entity: Entity, kind: Kind) -> Option<Component> {
        let location = self.allocator.location(entity)?;
        self.tables[usize::from(location.table)]
            .columns
            .get(location.row as usize, kind)
    }

    fn modify(
        &mut self,
        entity: Entity,
        kind: Kind,
        edit: impl FnOnce(Component) -> Component,
    ) -> Result<bool, EditError> {
        let source = self.location(entity)?;
        self.tables[usize::from(source.table)]
            .columns
            .modify(source.row as usize, kind, edit)
    }

    fn for_each_match(&self, query: Query, mut visit: impl FnMut(Entity)) {
        use Kind::*;
        let required = match query {
            Query::All => 0,
            Query::Single(kind) => bit(kind),
            Query::Movement => bit(Position) | bit(Velocity),
            Query::Integration => bit(Position) | bit(Velocity) | bit(Force) | bit(InverseMass),
            Query::Gameplay => bit(Position) | bit(Velocity) | bit(Health) | bit(Gameplay),
            Query::Particle => bit(Position) | bit(Velocity) | bit(Lifetime),
        };
        for table in &self.tables {
            if table.signature & required == required {
                table.entities.iter().copied().for_each(&mut visit);
            }
        }
    }

    fn execute(&mut self, kernel: Kernel, expired: &mut Vec<Entity>) -> (usize, u64) {
        self.execute_kernel(kernel, expired)
    }

    fn memory(&self) -> Memory {
        let lookup_bytes = size_of_val(&*self.signatures);
        let header_bytes = size_of::<Archetype>();
        let mut memory = Memory {
            archetype_metadata: self.tables.capacity() * header_bytes + lookup_bytes,
            auxiliary: size_of::<Self>(),
            reserved_unused: Some(
                (self.tables.capacity() - self.tables.len()) * header_bytes
                    + (SIGNATURE_COUNT - self.tables.len()) * size_of::<u16>(),
            ),
            ..Memory::default()
        };
        self.allocator.add_memory(&mut memory);
        for table in &self.tables {
            memory.dense_indices += table.entities.capacity() * size_of::<Entity>();
            if let Some(unused) = &mut memory.reserved_unused {
                *unused += (table.entities.capacity() - table.entities.len()) * size_of::<Entity>();
            }
            table.columns.add_memory(&mut memory);
        }
        memory
    }
}

#[cfg(test)]
mod tests;
