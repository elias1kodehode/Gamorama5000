use std::sync::atomic::{AtomicU64, Ordering};

use super::AudioError;

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

pub(super) fn owner() -> Result<u64, AudioError> {
    NEXT_OWNER
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .map_err(|_| AudioError::Capacity("audio owner identities"))
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Id {
    owner: u64,
    index: u16,
    generation: u32,
}

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

pub(super) struct Slots<T, const LIMIT: usize> {
    owner: u64,
    slots: Vec<Slot<T>>,
}

impl<T, const LIMIT: usize> Slots<T, LIMIT> {
    pub fn new(owner: u64) -> Self {
        Self {
            owner,
            slots: Vec::new(),
        }
    }

    pub fn reserve(&mut self) -> Result<Id, AudioError> {
        // A terminal generation is never reused, including at the storage limit.
        let index = if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.value.is_none() && slot.generation != u32::MAX)
        {
            index
        } else {
            if self.slots.len() == LIMIT {
                return Err(AudioError::Capacity("audio record slots"));
            }
            self.slots
                .try_reserve(1)
                .map_err(|_| AudioError::Capacity("audio record allocation"))?;
            self.slots.push(Slot {
                generation: 0,
                value: None,
            });
            self.slots.len() - 1
        };
        Ok(self.id(index))
    }

    pub fn insert(&mut self, id: Id, value: T) {
        self.slots[usize::from(id.index)].value = Some(value);
    }

    pub fn get_mut(&mut self, id: Id) -> Result<&mut T, AudioError> {
        if id.owner != self.owner {
            return Err(AudioError::ForeignHandle);
        }
        self.slots
            .get_mut(usize::from(id.index))
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.value.as_mut())
            .ok_or(AudioError::StaleHandle)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.slots.iter_mut().filter_map(|slot| slot.value.as_mut())
    }

    pub fn iter(&self) -> impl Iterator<Item = (Id, &T)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| slot.value.as_ref().map(|value| (self.id(index), value)))
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        for slot in &mut self.slots {
            if slot.value.as_ref().is_some_and(|value| !keep(value)) {
                slot.value = None;
                slot.generation = slot.generation.saturating_add(1);
            }
        }
    }

    fn id(&self, index: usize) -> Id {
        Id {
            owner: self.owner,
            index: u16::try_from(index).expect("bounded slot index"),
            generation: self.slots[index].generation,
        }
    }
}
