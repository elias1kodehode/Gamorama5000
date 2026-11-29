use crate::{Entity, Memory};

pub(super) const MISSING_TABLE: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Location {
    pub table: u16,
    pub row: u32,
}

struct Slot {
    generation: u32,
    location: Location,
}

#[derive(Default)]
pub(super) struct Allocator {
    slots: Vec<Slot>,
    free: Vec<u32>,
    live: usize,
}

impl Allocator {
    pub fn spawn(&mut self, location: Location) -> Option<Entity> {
        let entity = if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.location = location;
            Entity {
                index,
                generation: slot.generation,
            }
        } else {
            let index = u32::try_from(self.slots.len()).ok()?;
            self.slots.push(Slot {
                generation: 0,
                location,
            });
            Entity {
                index,
                generation: 0,
            }
        };
        self.live += 1;
        Some(entity)
    }

    pub fn location(&self, entity: Entity) -> Option<Location> {
        let slot = self.slots.get(entity.index as usize)?;
        (slot.generation == entity.generation && slot.location.table != MISSING_TABLE)
            .then_some(slot.location)
    }

    pub fn relocate(&mut self, entity: Entity, location: Location) {
        let slot = &mut self.slots[entity.index as usize];
        debug_assert_eq!(slot.generation, entity.generation);
        debug_assert_ne!(slot.location.table, MISSING_TABLE);
        slot.location = location;
    }

    pub fn despawn(&mut self, entity: Entity) -> Option<Location> {
        let slot = self.slots.get_mut(entity.index as usize)?;
        if slot.generation != entity.generation || slot.location.table == MISSING_TABLE {
            return None;
        }
        let source = slot.location;
        slot.location.table = MISSING_TABLE;
        if let Some(generation) = slot.generation.checked_add(1) {
            slot.generation = generation;
            self.free.push(entity.index);
        }
        self.live -= 1;
        Some(source)
    }

    pub fn add_memory(&self, memory: &mut Memory) {
        memory.live_entities = self.live;
        memory.entity_metadata = self.slots.capacity() * size_of::<Slot>();
        memory.free_list = self.free.capacity() * size_of::<u32>();
        if let Some(unused) = &mut memory.reserved_unused {
            // Vacant slots keep the generation or retirement state.
            *unused += (self.slots.capacity() - self.slots.len()) * size_of::<Slot>()
                + (self.free.capacity() - self.free.len()) * size_of::<u32>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_tracks_relocation_and_rejects_stale_or_invalid_ids() {
        let mut slots = Allocator::default();
        let start = Location { table: 0, row: 7 };
        let finish = Location { table: 17, row: 2 };
        let entity = slots.spawn(start).unwrap();
        assert_eq!(slots.location(entity), Some(start));
        slots.relocate(entity, finish);
        assert_eq!(slots.location(entity), Some(finish));
        assert_eq!(slots.despawn(entity), Some(finish));
        assert_eq!(slots.despawn(entity), None);
        let reused = slots.spawn(start).unwrap();
        assert_eq!(reused.index, entity.index);
        assert_eq!(reused.generation, entity.generation + 1);
        assert_eq!(slots.location(entity), None);
        assert_eq!(slots.location(reused), Some(start));
        assert_eq!(
            slots.location(Entity {
                index: u32::MAX,
                generation: 0
            }),
            None
        );
    }

    #[test]
    fn generation_exhaustion_retires_the_slot() {
        let mut slots = Allocator::default();
        let location = Location { table: 0, row: 0 };
        let first = slots.spawn(location).unwrap();
        slots.slots[first.index as usize].generation = u32::MAX - 1;
        assert_eq!(
            slots.despawn(Entity {
                generation: u32::MAX - 1,
                ..first
            }),
            Some(location)
        );
        let last = slots.spawn(location).unwrap();
        assert_eq!(
            last,
            Entity {
                generation: u32::MAX,
                ..first
            }
        );
        assert_eq!(slots.despawn(last), Some(location));
        assert_eq!(slots.despawn(last), None);
        assert_eq!(slots.location(last), None);
        assert_ne!(slots.spawn(location).unwrap().index, last.index);
    }
}
