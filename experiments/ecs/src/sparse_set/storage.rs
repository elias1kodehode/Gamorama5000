use crate::{Entity, Memory};

const ABSENT: u32 = u32::MAX;

/// One typed component column. The dense entity and value vectors are
/// parallel, and each present sparse entry points back to its dense slot.
/// By-index operations require the world to have validated the generation
/// or an internal query to have obtained the index from a live dense entity.
pub(super) struct SparseSet<T> {
    sparse: Vec<u32>,
    entities: Vec<Entity>,
    values: Vec<T>,
}

impl<T> Default for SparseSet<T> {
    fn default() -> Self {
        Self {
            sparse: Vec::new(),
            entities: Vec::new(),
            values: Vec::new(),
        }
    }
}

impl<T> SparseSet<T> {
    pub(super) fn len(&self) -> usize {
        self.entities.len()
    }

    pub(super) fn dense(&self) -> (&[Entity], &[T]) {
        (&self.entities, &self.values)
    }

    pub(super) fn dense_mut(&mut self) -> (&[Entity], &mut [T]) {
        (&self.entities, &mut self.values)
    }

    pub(super) fn entities(&self) -> &[Entity] {
        &self.entities
    }

    fn slot(&self, index: u32) -> Option<usize> {
        let slot = *self.sparse.get(index as usize)?;
        (slot != ABSENT).then_some(slot as usize)
    }

    pub(super) fn get(&self, index: u32) -> Option<&T> {
        self.values.get(self.slot(index)?)
    }

    pub(super) fn get_mut(&mut self, index: u32) -> Option<&mut T> {
        let slot = self.slot(index)?;
        self.values.get_mut(slot)
    }

    pub(super) fn contains(&self, index: u32) -> bool {
        self.slot(index).is_some()
    }

    pub(super) fn insert(&mut self, entity: Entity, value: T) -> Option<T> {
        assert_ne!(entity.index, ABSENT, "entity index is reserved");
        if let Some(slot) = self.slot(entity.index) {
            assert_eq!(
                self.entities[slot], entity,
                "previous entity generation still owns this component"
            );
            return Some(std::mem::replace(&mut self.values[slot], value));
        }

        // The maximum compact value represents absence, so dense slots stop
        // one entry below it, even on platforms with a wider usize.
        let slot =
            u32::try_from(self.len()).expect("component storage exceeds the dense slot limit");
        assert_ne!(
            slot, ABSENT,
            "component storage exceeds the dense slot limit"
        );
        let index = entity.index as usize;
        if index >= self.sparse.len() {
            self.sparse.resize(index + 1, ABSENT);
        }
        self.entities.push(entity);
        self.values.push(value);
        self.sparse[index] = slot;
        None
    }

    pub(super) fn remove(&mut self, index: u32) -> Option<T> {
        let slot = self.slot(index)?;
        let removed = self.entities.swap_remove(slot);
        debug_assert_eq!(removed.index, index);
        let value = self.values.swap_remove(slot);
        self.sparse[index as usize] = ABSENT;

        // If the last dense row moved, repoint that entity's sparse entry.
        if let Some(moved) = self.entities.get(slot) {
            self.sparse[moved.index as usize] = slot as u32;
        }
        Some(value)
    }

    pub(super) fn add_memory(&self, memory: &mut Memory) {
        let count = self.len();
        let sparse_bytes = self.sparse.capacity() * size_of::<u32>();
        let dense_bytes = self.entities.capacity() * size_of::<Entity>();
        let component_bytes = self.values.capacity() * size_of::<T>();
        let live_payload = count * size_of::<T>();
        memory.sparse_indices += sparse_bytes;
        memory.dense_indices += dense_bytes;
        memory.component_capacity += component_bytes;
        memory.live_payload += live_payload;
        if let Some(unused) = &mut memory.reserved_unused {
            *unused += (sparse_bytes - count * size_of::<u32>())
                + (dense_bytes - count * size_of::<Entity>())
                + (component_bytes - live_payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(index: u32, generation: u32) -> Entity {
        Entity { index, generation }
    }

    #[test]
    fn inserts_and_replaces_components_without_a_default_bound() {
        #[derive(Debug, PartialEq)]
        struct Value(i32);

        let mut set = SparseSet::default();
        let id = entity(5, 2);
        assert_eq!(set.len(), 0);
        assert_eq!(set.get(id.index), None);
        assert_eq!(set.remove(id.index), None);
        assert!(!set.contains(id.index));
        assert_eq!(set.insert(id, Value(1)), None);
        assert!(!set.contains(4));
        assert_eq!(set.get_mut(4), None);
        assert_eq!(set.insert(id, Value(2)), Some(Value(1)));
        assert_eq!(set.dense(), (&[id][..], &[Value(2)][..]));
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn swap_removal_repairs_the_sparse_mapping_and_allows_a_new_generation() {
        let mut set = SparseSet::default();
        let first = entity(19, 1);
        let middle = entity(4, 2);
        let last = entity(50, 3);
        set.insert(first, 10);
        set.insert(middle, 20);
        set.insert(last, 30);

        assert_eq!(set.remove(middle.index), Some(20));
        assert_eq!(set.remove(middle.index), None);
        assert!(!set.contains(middle.index));
        assert_eq!(set.get(middle.index), None);
        assert_eq!(set.entities(), [first, last]);
        assert_eq!(set.get(last.index), Some(&30));

        *set.get_mut(last.index).unwrap() = 31;
        let new = entity(middle.index, middle.generation + 1);
        assert_eq!(set.insert(new, 40), None);
        let (entities, values) = set.dense_mut();
        assert_eq!(entities, [first, last, new]);
        assert_eq!(values, [10, 31, 40]);
        values[0] = 11;
        assert_eq!(set.get(first.index), Some(&11));
        assert_eq!(set.remove(new.index), Some(40));
        assert_eq!(set.dense(), (&[first, last][..], &[11, 31][..]));
    }

    #[test]
    fn removal_from_the_front_and_the_only_slot_leaves_no_live_mapping() {
        let mut set = SparseSet::default();
        let first = entity(2, 0);
        let second = entity(9, 0);
        set.insert(first, 7);
        set.insert(second, 8);
        assert_eq!(set.remove(first.index), Some(7));
        assert_eq!(set.dense(), (&[second][..], &[8][..]));
        assert_eq!(set.remove(second.index), Some(8));
        assert_eq!(set.dense(), (&[][..], &[][..]));
        assert!(!set.contains(first.index));
        assert!(!set.contains(second.index));
    }

    #[test]
    #[should_panic(expected = "previous entity generation still owns this component")]
    fn rejects_insertion_over_an_occupied_generation() {
        let mut set = SparseSet::default();
        set.insert(entity(4, 1), 11);
        set.insert(entity(4, 2), 22);
    }

    #[test]
    #[should_panic(expected = "entity index is reserved")]
    fn rejects_the_reserved_index_without_allocating_a_sparse_table() {
        let mut set = SparseSet::default();
        set.insert(entity(u32::MAX, 1), 11);
    }

    #[test]
    fn estimates_capacity_and_counts_sparse_holes_as_unused() {
        let mut set = SparseSet::default();
        set.insert(entity(3, 1), 1_u64);
        set.insert(entity(64, 1), 2_u64);
        assert_eq!(set.remove(3), Some(1));

        let original = Memory {
            live_payload: 4,
            sparse_indices: 16,
            dense_indices: 24,
            component_capacity: 32,
            reserved_unused: Some(12),
            ..Memory::default()
        };
        let mut memory = original;
        set.add_memory(&mut memory);

        let sparse_bytes = set.sparse.capacity() * size_of::<u32>();
        let dense_bytes = set.entities.capacity() * size_of::<Entity>();
        let component_bytes = set.values.capacity() * size_of::<u64>();
        assert_eq!(
            memory.sparse_indices - original.sparse_indices,
            sparse_bytes
        );
        assert_eq!(memory.dense_indices - original.dense_indices, dense_bytes);
        assert_eq!(
            memory.component_capacity - original.component_capacity,
            component_bytes
        );
        assert_eq!(
            memory.live_payload - original.live_payload,
            size_of::<u64>()
        );
        assert_eq!(
            memory.reserved_unused,
            Some(
                12 + sparse_bytes + dense_bytes + component_bytes
                    - size_of::<u32>()
                    - size_of::<Entity>()
                    - size_of::<u64>()
            )
        );
    }

    #[test]
    fn zero_sized_components_have_dense_membership_without_value_bytes() {
        let mut set = SparseSet::default();
        let id = entity(52, 7);
        set.insert(id, ());
        assert_eq!(set.dense(), (&[id][..], &[()][..]));
        assert_eq!(set.get(id.index), Some(&()));
        assert!(set.contains(id.index));

        let mut memory = Memory::default();
        set.add_memory(&mut memory);
        assert_eq!(memory.component_capacity, 0);
        assert_eq!(memory.live_payload, 0);
        assert_eq!(memory.reserved_unused, None);

        memory = Memory {
            reserved_unused: Some(0),
            ..Memory::default()
        };
        set.add_memory(&mut memory);
        assert_eq!(
            memory.reserved_unused,
            Some(memory.reserved() - size_of::<u32>() - size_of::<Entity>())
        );
        assert_eq!(set.remove(id.index), Some(()));
        assert!(set.entities().is_empty());
        assert!(!set.contains(id.index));
    }
}
