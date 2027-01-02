use std::mem::size_of;

use super::{PhysicsError, StorageStats};

const SLOT_LIMIT: usize = u32::MAX as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct LocalId {
    slot: u32,
    generation: u32,
}

impl LocalId {
    pub(super) fn slot(self) -> u32 {
        self.slot
    }

    pub(super) fn generation(self) -> u32 {
        self.generation
    }
}

#[derive(Clone, Copy)]
enum SlotState {
    Live(u32),
    Vacant(Option<u32>),
    Retired,
}

#[derive(Clone, Copy)]
struct Slot {
    generation: u32,
    state: SlotState,
}

#[derive(Clone)]
struct Entry<T> {
    id: LocalId,
    value: T,
}

impl<T: Clone> Dense<T> {
    pub(super) fn copy_live(&self) -> Result<Self, PhysicsError> {
        use super::snapshot::copy_slice;
        Ok(Self {
            entries: copy_slice(&self.entries)?,
            slots: copy_slice(&self.slots)?,
            free: self.free,
            vacancies: self.vacancies,
        })
    }
}

pub(super) struct Dense<T> {
    entries: Vec<Entry<T>>,
    slots: Vec<Slot>,
    free: Option<u32>,
    vacancies: usize,
}

impl<T> Dense<T> {
    pub(super) fn new() -> Self {
        Self {
            entries: Vec::new(),
            slots: Vec::new(),
            free: None,
            vacancies: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn reserve(&mut self, additional: usize) -> Result<(), PhysicsError> {
        let new_slots = additional.saturating_sub(self.vacancies);
        if additional > SLOT_LIMIT - self.entries.len() || new_slots > SLOT_LIMIT - self.slots.len()
        {
            return Err(PhysicsError::CapacityExhausted);
        }
        self.entries.try_reserve(additional)?;
        self.slots.try_reserve(new_slots)?;
        Ok(())
    }

    pub(super) fn insert(&mut self, value: T) -> Result<LocalId, PhysicsError> {
        self.reserve(1)?;
        let row = self.entries.len() as u32;
        let id = if let Some(index) = self.free {
            let slot = &mut self.slots[index as usize];
            let SlotState::Vacant(next) = slot.state else {
                unreachable!("free head must be vacant")
            };
            self.free = next;
            self.vacancies -= 1;
            slot.state = SlotState::Live(row);
            LocalId {
                slot: index,
                generation: slot.generation,
            }
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 0,
                state: SlotState::Live(row),
            });
            LocalId {
                slot: index,
                generation: 0,
            }
        };
        self.entries.push(Entry { id, value });
        Ok(id)
    }

    pub(super) fn index(&self, id: LocalId) -> Result<usize, PhysicsError> {
        if let Some(Slot {
            generation,
            state: SlotState::Live(row),
        }) = self.slots.get(id.slot as usize)
            && *generation == id.generation
        {
            return Ok(*row as usize);
        }
        Err(PhysicsError::StaleIdentity)
    }

    pub(super) fn get(&self, row: usize) -> &T {
        &self.entries[row].value
    }
    pub(super) fn get_mut(&mut self, row: usize) -> &mut T {
        &mut self.entries[row].value
    }

    /// Prepared solver indices can use this without repeating slot lookup.
    /// The exclusive borrow prevents any relocation until the pair is released.
    pub(super) fn pair_mut(&mut self, rows: [usize; 2]) -> Option<[&mut T; 2]> {
        self.entries
            .get_disjoint_mut(rows)
            .ok()
            .map(|pair| pair.map(|entry| &mut entry.value))
    }

    /// The caller resolves this row while holding exclusive store access.
    pub(super) fn remove(&mut self, row: usize) -> T {
        let entry = self.entries.swap_remove(row);
        if let Some(moved) = self.entries.get(row) {
            self.slots[moved.id.slot as usize].state = SlotState::Live(row as u32);
        }
        let slot = &mut self.slots[entry.id.slot as usize];
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            slot.state = SlotState::Vacant(self.free);
            self.free = Some(entry.id.slot);
            self.vacancies += 1;
        } else {
            slot.state = SlotState::Retired;
        }
        entry.value
    }

    pub(super) fn iter(&self) -> impl ExactSizeIterator<Item = (LocalId, &T)> {
        self.entries.iter().map(|entry| (entry.id, &entry.value))
    }

    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.entries.iter_mut().map(|entry| &mut entry.value)
    }

    pub(super) fn stats(&self) -> StorageStats {
        StorageStats {
            live: self.entries.len(),
            slots: self.slots.len(),
            vacant: self.vacancies,
            retired: self.slots.len() - self.entries.len() - self.vacancies,
            dense_capacity: self.entries.capacity(),
            slot_capacity: self.slots.capacity(),
            live_record_bytes: self.entries.len() * size_of::<Entry<T>>(),
            slot_bytes: self.slots.len() * size_of::<Slot>(),
            reserved_bytes: self.entries.capacity() * size_of::<Entry<T>>()
                + self.slots.capacity() * size_of::<Slot>(),
        }
    }

    #[cfg(test)]
    pub(super) fn assert_valid(&self) {
        use std::collections::HashSet;
        let mut free = HashSet::new();
        let mut cursor = self.free;
        while let Some(index) = cursor {
            assert!(free.insert(index));
            let SlotState::Vacant(next) = self.slots[index as usize].state else {
                panic!("occupied free link")
            };
            cursor = next;
        }
        assert_eq!(free.len(), self.vacancies);
        let mut live = 0;
        for (index, slot) in self.slots.iter().enumerate() {
            match slot.state {
                SlotState::Live(row) => {
                    live += 1;
                    assert_eq!(
                        self.entries[row as usize].id,
                        LocalId {
                            slot: index as u32,
                            generation: slot.generation
                        }
                    );
                }
                SlotState::Vacant(_) => assert!(free.contains(&(index as u32))),
                SlotState::Retired => assert_eq!(slot.generation, u32::MAX),
            }
        }
        assert_eq!(live, self.entries.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_generation_retires_and_pair_access_checks_disjointness() {
        let mut store = Dense::new();
        let first = store.insert(10).unwrap();
        let other = store.insert(20).unwrap();
        store.slots[0].generation = u32::MAX - 1;
        store.entries[0].id.generation = u32::MAX - 1;
        store.remove(0);
        assert_eq!(store.index(other).unwrap(), 0);
        let last = store.insert(30).unwrap();
        assert_eq!(
            last,
            LocalId {
                slot: 0,
                generation: u32::MAX
            }
        );
        let [a, b] = store.pair_mut([1, 0]).unwrap();
        *a += 1;
        *b += 2;
        assert!(store.pair_mut([0, 0]).is_none());
        assert!(store.pair_mut([0, 2]).is_none());
        assert_eq!(store.remove(1), 31);
        assert_eq!(*store.get(0), 22);
        assert_eq!(store.stats().retired, 1);
        assert_ne!(store.insert(40).unwrap().slot, first.slot);
        assert!(store.index(last).is_err() && store.index(first).is_err());
        store.assert_valid();
    }
}
