use std::collections::HashMap;

use super::EntityError;
use super::column::ErasedColumn;
use super::component::{ComponentId, ComponentRegistry};
use super::diagnostics::{WorldDiagnostics, add, capacity_bytes, payload_bytes};
use super::entity::LocalEntity;

const INDEX_LIMIT: usize = u32::MAX as usize;

#[derive(Default)]
pub(super) struct Archetypes {
    tables: Vec<Archetype>,
    by_signature: HashMap<Vec<ComponentId>, u32>,
}

pub(super) struct Archetype {
    pub(super) signature: Vec<ComponentId>,
    pub(super) rows: Vec<LocalEntity>,
    pub(super) columns: Vec<Box<dyn ErasedColumn>>,
}

impl Archetypes {
    pub(super) fn diagnose(&self, result: &mut WorldDiagnostics) {
        result.encountered_archetypes = self.tables.len();
        let bytes = &mut result.reserved;
        bytes.tables_and_signatures = capacity_bytes(&self.tables);
        for signature in self.by_signature.keys() {
            add(&mut bytes.tables_and_signatures, capacity_bytes(signature));
        }
        for table in &self.tables {
            result.populated_archetypes += usize::from(!table.rows.is_empty());
            add(&mut result.dense_rows, table.rows.len());
            add(
                &mut bytes.tables_and_signatures,
                capacity_bytes(&table.signature),
            );
            add(&mut bytes.dense_identities, capacity_bytes(&table.rows));
            add(&mut bytes.column_owners, capacity_bytes(&table.columns));
            for column in &table.columns {
                add(&mut bytes.column_owners, size_of_val(column.as_any()));
                add(
                    &mut bytes.inline_payload,
                    payload_bytes(column.as_ref(), column.capacity()),
                );
                add(
                    &mut result.live_payload_bytes,
                    payload_bytes(column.as_ref(), column.len()),
                );
            }
        }
        result.empty_archetypes = result.encountered_archetypes - result.populated_archetypes;
    }

    pub(super) fn tables(&self) -> &[Archetype] {
        &self.tables
    }

    pub(super) fn tables_mut(&mut self) -> &mut [Archetype] {
        &mut self.tables
    }

    pub(super) fn resolve(
        &mut self,
        signature: &mut [ComponentId],
        registry: &ComponentRegistry,
    ) -> Result<u32, EntityError> {
        self.resolve_with_limits(signature, registry, INDEX_LIMIT, 0)
    }

    fn resolve_with_limits(
        &mut self,
        signature: &mut [ComponentId],
        registry: &ComponentRegistry,
        limit: usize,
        column_slots: usize,
    ) -> Result<u32, EntityError> {
        signature.sort_unstable();
        if let Some(duplicate) = signature.windows(2).find(|pair| pair[0] == pair[1]) {
            return Err(EntityError::DuplicateComponent(
                registry.descriptor(duplicate[0]).name,
            ));
        }
        if let Some(&id) = self.by_signature.get(signature) {
            return Ok(id);
        }
        let id = checked_index(
            self.tables.len(),
            limit,
            EntityError::ArchetypeCapacityExhausted,
        )?;
        self.tables
            .try_reserve(1)
            .map_err(EntityError::ReservationFailed)?;
        self.by_signature
            .try_reserve(1)
            .map_err(EntityError::ReservationFailed)?;
        let key = copy_signature(signature)?;
        let mut columns = Vec::new();
        columns
            .try_reserve_exact(signature.len().max(column_slots))
            .map_err(EntityError::ReservationFailed)?;
        for &component in &*signature {
            let descriptor = registry.descriptor(component);
            let column = (descriptor.factory)();
            debug_assert_eq!(column.component_type(), descriptor.type_id);
            let layout = column.component_layout();
            debug_assert_eq!(
                (layout.size(), layout.align()),
                (descriptor.size, descriptor.alignment)
            );
            columns.push(column);
        }
        let table = Archetype {
            signature: copy_signature(signature)?,
            rows: Vec::new(),
            columns,
        };
        self.tables.push(table);
        self.by_signature.insert(key, id);
        Ok(id)
    }

    pub(super) fn get(&self, id: u32) -> &Archetype {
        &self.tables[id as usize]
    }

    pub(super) fn get_mut(&mut self, id: u32) -> &mut Archetype {
        &mut self.tables[id as usize]
    }

    pub(super) fn disjoint_mut(&mut self, source: u32, target: u32) -> [&mut Archetype; 2] {
        self.tables
            .get_disjoint_mut([source as usize, target as usize])
            .expect("migration uses distinct registered archetypes")
    }

    #[cfg(test)]
    pub(super) fn assert_invariants(
        &self,
        registry: &ComponentRegistry,
    ) -> HashMap<LocalEntity, super::entity::allocator::Location> {
        use super::entity::allocator::Location;
        assert_eq!(self.tables.len(), self.by_signature.len());
        assert!(self.tables.len() <= INDEX_LIMIT);
        let mut live = HashMap::new();
        for (index, table) in self.tables.iter().enumerate() {
            let id = index as u32;
            assert_eq!(self.by_signature.get(table.signature.as_slice()), Some(&id));
            assert!(table.signature.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(table.rows.len() <= INDEX_LIMIT);
            table.validate_columns(registry);
            for (row, &identity) in table.rows.iter().enumerate() {
                assert!(
                    live.insert(
                        identity,
                        Location {
                            table: id,
                            row: row as u32
                        }
                    )
                    .is_none()
                );
            }
        }
        live
    }

    #[cfg(test)]
    pub(super) fn retained_row_bytes(&self) -> usize {
        self.tables
            .iter()
            .map(|table| {
                table.rows.capacity() * size_of::<LocalEntity>()
                    + table
                        .columns
                        .iter()
                        .map(|column| column.capacity() * column.component_layout().size())
                        .sum::<usize>()
            })
            .sum()
    }
}

impl Archetype {
    pub(super) fn column_index(&self, component: ComponentId) -> Option<usize> {
        self.signature.binary_search(&component).ok()
    }

    pub(super) fn reserve_row(&mut self, column_additional: usize) -> Result<u32, EntityError> {
        self.reserve_row_with_limit(INDEX_LIMIT, column_additional)
    }

    fn reserve_row_with_limit(
        &mut self,
        limit: usize,
        column_additional: usize,
    ) -> Result<u32, EntityError> {
        let row = checked_index(self.rows.len(), limit, EntityError::RowCapacityExhausted)?;
        self.rows
            .try_reserve(1)
            .map_err(EntityError::ReservationFailed)?;
        for column in &mut self.columns {
            column
                .try_reserve(column_additional.max(1))
                .map_err(EntityError::ReservationFailed)?;
            debug_assert!(column.len() < column.capacity());
        }
        Ok(row)
    }

    pub(super) fn validate_columns(&self, registry: &ComponentRegistry) {
        assert_eq!(self.signature.len(), self.columns.len());
        for (&id, column) in self.signature.iter().zip(&self.columns) {
            assert_eq!(column.component_type(), registry.descriptor(id).type_id);
            assert_eq!(column.len(), self.rows.len());
        }
    }
}

pub(super) fn copy_signature(ids: &[ComponentId]) -> Result<Vec<ComponentId>, EntityError> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(ids.len())
        .map_err(EntityError::ReservationFailed)?;
    copy.extend_from_slice(ids);
    Ok(copy)
}

fn checked_index(len: usize, limit: usize, error: EntityError) -> Result<u32, EntityError> {
    if len >= limit {
        return Err(error);
    }
    u32::try_from(len).map_err(|_| error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_equivalent_distinct_and_empty_signatures() {
        let mut registry = ComponentRegistry::default();
        registry.register::<u32>().unwrap();
        registry.register::<String>().unwrap();
        let mut tables = Archetypes::default();
        let a = ComponentId(0);
        let b = ComponentId(1);

        let pair = tables.resolve(&mut [b, a], &registry).unwrap();
        assert_eq!(pair, tables.resolve(&mut [a, b], &registry).unwrap());
        let singleton = tables.resolve(&mut [b], &registry).unwrap();
        let empty = tables.resolve(&mut [], &registry).unwrap();
        assert_ne!(pair, singleton);
        assert_ne!(singleton, empty);
        assert_eq!(empty, tables.resolve(&mut [], &registry).unwrap());
        assert_eq!(tables.get(pair).signature, [a, b]);
        assert!(tables.get(empty).columns.is_empty());
        for id in [pair, singleton, empty] {
            tables.get(id).validate_columns(&registry);
        }
        let [paired, empty_table] = tables.disjoint_mut(pair, empty);
        assert_eq!(paired.column_index(b), Some(1));
        assert_eq!(empty_table.column_index(b), None);
        assert!(matches!(
            tables.resolve(&mut [a, a], &registry),
            Err(EntityError::DuplicateComponent(_))
        ));
        assert_eq!(tables.tables.len(), 3);
        assert_eq!(tables.by_signature.len(), 3);
    }

    #[test]
    fn checked_limits_and_partial_reservation_leave_tables_coherent() {
        let mut registry = ComponentRegistry::default();
        registry.register::<String>().unwrap();
        let mut tables = Archetypes::default();
        let id = tables.resolve(&mut [ComponentId(0)], &registry).unwrap();
        assert_eq!(
            tables
                .resolve_with_limits(&mut [ComponentId(0)], &registry, 1, 0)
                .unwrap(),
            id
        );
        assert!(matches!(
            tables.resolve_with_limits(&mut [], &registry, 1, 0),
            Err(EntityError::ArchetypeCapacityExhausted)
        ));
        assert_eq!(tables.tables.len(), 1);
        assert_eq!(tables.by_signature.len(), 1);
        assert!(matches!(
            tables.resolve_with_limits(&mut [], &registry, INDEX_LIMIT, usize::MAX),
            Err(EntityError::ReservationFailed(_))
        ));
        assert_eq!(tables.tables.len(), 1);
        assert_eq!(tables.by_signature.len(), 1);

        let table = tables.get_mut(id);
        assert!(matches!(
            table.reserve_row_with_limit(0, 1),
            Err(EntityError::RowCapacityExhausted)
        ));
        assert!(matches!(
            table.reserve_row(usize::MAX),
            Err(EntityError::ReservationFailed(_))
        ));
        assert!(table.rows.capacity() > 0);
        table.validate_columns(&registry);
        assert_eq!(table.reserve_row(1).unwrap(), 0);
    }
}
