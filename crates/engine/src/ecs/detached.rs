use super::EntityError;
use super::archetype::Archetype;
use super::column::ErasedColumn;
use super::component::{ComponentId, ComponentRegistry};
use super::diagnostics::{WorldDiagnostics, add, capacity_bytes, payload_bytes};

/// Reusable owners for at most one detached row. Pending IDs describe the
/// values that still need destruction after a commit or destructor panic.
#[derive(Default)]
pub(super) struct Detached {
    columns: Vec<Option<Box<dyn ErasedColumn>>>,
    pending: Vec<ComponentId>,
}

impl Detached {
    pub(super) fn diagnose(&self, result: &mut WorldDiagnostics) {
        result.pending_detached_values = self.pending.len();
        let bytes = &mut result.reserved;
        bytes.scratch_metadata = capacity_bytes(&self.columns);
        add(&mut bytes.scratch_metadata, capacity_bytes(&self.pending));
        for column in self.columns.iter().flatten() {
            result.scratch_columns += 1;
            add(&mut bytes.scratch_metadata, size_of_val(column.as_any()));
            add(
                &mut bytes.scratch_payload,
                payload_bytes(column.as_ref(), column.capacity()),
            );
        }
    }

    pub(super) fn prepare(
        &mut self,
        signature: &[ComponentId],
        registry: &ComponentRegistry,
        column_additional: usize,
    ) -> Result<(), EntityError> {
        debug_assert!(self.pending.is_empty());
        self.pending
            .try_reserve(signature.len())
            .map_err(EntityError::ReservationFailed)?;
        if let Some(last) = signature.last() {
            let len = last.0 as usize + 1;
            if len > self.columns.len() {
                self.columns
                    .try_reserve(len - self.columns.len())
                    .map_err(EntityError::ReservationFailed)?;
                self.columns.resize_with(len, || None);
            }
        }
        for &id in signature {
            let descriptor = registry.descriptor(id);
            let column = self.columns[id.0 as usize].get_or_insert_with(descriptor.factory);
            assert_eq!(column.component_type(), descriptor.type_id);
            assert_eq!(column.len(), 0);
            column
                .try_reserve(column_additional.max(1))
                .map_err(EntityError::ReservationFailed)?;
        }
        Ok(())
    }

    pub(super) fn detach_row(&mut self, table: &mut Archetype, row: usize) {
        for (&id, source) in table.signature.iter().zip(&mut table.columns) {
            source.move_row_to(row, self.column(id));
            self.pending.push(id);
        }
    }

    pub(super) fn finish(&mut self) {
        // Descending component ID order. Both pops happen before user Drop.
        while let Some(id) = self.pending.pop() {
            self.column(id).drop_last();
        }
    }

    fn column(&mut self, id: ComponentId) -> &mut dyn ErasedColumn {
        self.columns[id.0 as usize]
            .as_deref_mut()
            .expect("detached column was prepared")
    }

    #[cfg(test)]
    pub(super) fn assert_invariants(&self, registry: &ComponentRegistry) {
        let pending: std::collections::HashSet<_> = self.pending.iter().copied().collect();
        assert_eq!(pending.len(), self.pending.len());
        for (index, column) in self.columns.iter().enumerate() {
            let id = ComponentId(index as u32);
            if let Some(column) = column {
                assert_eq!(column.component_type(), registry.descriptor(id).type_id);
                assert_eq!(column.len(), usize::from(pending.contains(&id)));
            } else {
                assert!(!pending.contains(&id));
            }
        }
        assert!(
            pending
                .iter()
                .all(|id| (id.0 as usize) < self.columns.len())
        );
    }

    #[cfg(test)]
    pub(super) fn retained_component_bytes(&self) -> usize {
        self.columns
            .iter()
            .flatten()
            .map(|column| column.capacity() * column.component_layout().size())
            .sum()
    }
}
