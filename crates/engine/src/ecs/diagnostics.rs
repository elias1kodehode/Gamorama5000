use super::column::ErasedColumn;

/// An on-demand ECS snapshot. All counts refer to one world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorldDiagnostics {
    pub live_entities: usize,
    pub allocated_slots: usize,
    pub vacant_slots: usize,
    pub retired_slots: usize,
    pub slot_capacity: usize,
    pub free_list_capacity: usize,
    pub registered_components: usize,
    pub encountered_archetypes: usize,
    pub populated_archetypes: usize,
    pub empty_archetypes: usize,
    pub dense_rows: usize,
    pub scratch_columns: usize,
    pub pending_detached_values: usize,
    /// Inline live component bytes, excluding detached values and identities.
    pub live_payload_bytes: usize,
    pub reserved: StorageBytes,
}

/// Capacity-derived storage estimates in bytes, with saturating arithmetic.
///
/// Includes collection backing storage and boxed column headers where
/// accounted for. Excludes the World header, allocator and hash-table
/// overhead, heap allocations owned by components, and other subsystems.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StorageBytes {
    pub slots: usize,
    pub free_list: usize,
    pub dense_identities: usize,
    pub inline_payload: usize,
    /// Table vector and signature vectors, including index key buffers.
    pub tables_and_signatures: usize,
    /// Table column-owner arrays and boxed vector headers.
    pub column_owners: usize,
    pub registry_descriptors: usize,
    pub scratch_payload: usize,
    /// Scratch owner slots, pending IDs and boxed vector headers.
    pub scratch_metadata: usize,
}

impl StorageBytes {
    /// Sum the reported categories, saturating at `usize::MAX`.
    pub fn total(self) -> usize {
        [
            self.slots,
            self.free_list,
            self.dense_identities,
            self.inline_payload,
            self.tables_and_signatures,
            self.column_owners,
            self.registry_descriptors,
            self.scratch_payload,
            self.scratch_metadata,
        ]
        .into_iter()
        .fold(0, usize::saturating_add)
    }
}

pub(super) fn capacity_bytes<T>(values: &Vec<T>) -> usize {
    values.capacity().saturating_mul(size_of::<T>())
}

pub(super) fn payload_bytes(column: &dyn ErasedColumn, elements: usize) -> usize {
    elements.saturating_mul(column.component_layout().size())
}

pub(super) fn add(total: &mut usize, bytes: usize) {
    *total = total.saturating_add(bytes);
}
