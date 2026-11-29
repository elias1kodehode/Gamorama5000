use crate::{Entity, Memory};

const LIVE: u16 = 1 << 15;

#[derive(Default)]
pub(super) struct Allocator {
    slots: Vec<Slot>,
    free: Vec<u32>,
    live: usize,
}

// The low bits mirror component membership. The live bit distinguishes an
// empty live entity from either a reusable or a permanently retired slot.
struct Slot {
    generation: u32,
    state: u16,
}

impl Allocator {
    pub fn spawn(&mut self, components: u16) -> Option<Entity> {
        let entity = if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.state = LIVE | components;
            Entity {
                index,
                generation: slot.generation,
            }
        } else {
            let index = new_index(self.slots.len())?;
            self.slots.push(Slot {
                generation: 0,
                state: LIVE | components,
            });
            Entity {
                index,
                generation: 0,
            }
        };
        self.live += 1;
        Some(entity)
    }

    pub fn is_alive(&self, entity: Entity) -> bool {
        self.slots
            .get(entity.index as usize)
            .is_some_and(|slot| slot.generation == entity.generation && slot.state & LIVE != 0)
    }

    /// Returns the live membership bits, including the private live flag.
    pub fn state_mut(&mut self, entity: Entity) -> Option<&mut u16> {
        let slot = self.slots.get_mut(entity.index as usize)?;
        (slot.generation == entity.generation && slot.state & LIVE != 0).then_some(&mut slot.state)
    }

    pub fn despawn(&mut self, entity: Entity) -> Option<u16> {
        let slot = self.slots.get_mut(entity.index as usize)?;
        if slot.generation != entity.generation || slot.state & LIVE == 0 {
            return None;
        }
        let components = std::mem::take(&mut slot.state) & !LIVE;
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(entity.index);
        }
        self.live -= 1;
        Some(components)
    }

    pub fn contains_components(&self, index: u32, required: u16) -> bool {
        self.slots[index as usize].state & required == required
    }

    pub fn live(&self) -> impl Iterator<Item = Entity> + '_ {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            (slot.state & LIVE != 0).then_some(Entity {
                index: index as u32,
                generation: slot.generation,
            })
        })
    }

    pub fn add_memory(&self, memory: &mut Memory) {
        memory.live_entities = self.live;
        memory.entity_metadata = self.slots.capacity() * size_of::<Slot>();
        memory.free_list = self.free.capacity() * size_of::<u32>();
        if let Some(unused) = &mut memory.reserved_unused {
            // Existing vacant slots still hold their generations or retirement state.
            *unused += (self.slots.capacity() - self.slots.len()) * size_of::<Slot>()
                + (self.free.capacity() - self.free.len()) * size_of::<u32>();
        }
    }
}

fn new_index(count: usize) -> Option<u32> {
    // Cap the live universe at u32::MAX slots, so every dense index fits below
    // the sparse mapping's sentinel even when all slots have a component.
    let index = u32::try_from(count).ok()?;
    (index != u32::MAX).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuse_increments_generation_and_keeps_live_membership_separate() {
        let mut slots = Allocator::default();
        let old = slots.spawn(0b101).unwrap();
        assert!(slots.is_alive(old));
        assert_eq!(slots.despawn(old), Some(0b101));
        assert_eq!(slots.despawn(old), None);
        let new = slots.spawn(0).unwrap();
        assert_eq!(new.index, old.index);
        assert_eq!(new.generation, old.generation + 1);
        assert!(!slots.is_alive(old));
        assert!(slots.is_alive(new));
        assert_eq!(slots.live().collect::<Vec<_>>(), [new]);
        assert_eq!(slots.despawn(new), Some(0));
    }

    #[test]
    fn max_generation_retires_permanently() {
        let mut slots = Allocator::default();
        let entity = slots.spawn(0).unwrap();
        slots.slots[entity.index as usize].generation = u32::MAX - 1;
        let entity = Entity {
            generation: u32::MAX - 1,
            ..entity
        };
        assert_eq!(slots.despawn(entity), Some(0));
        let last = slots.spawn(0).unwrap();
        assert_eq!(
            last,
            Entity {
                generation: u32::MAX,
                ..entity
            }
        );
        assert_eq!(slots.despawn(last), Some(0));
        assert!(!slots.is_alive(last));
        assert_eq!(slots.despawn(last), None);
        assert_ne!(slots.spawn(0).unwrap().index, last.index);
    }

    #[test]
    fn reserves_the_sentinel_index_without_requiring_a_huge_allocation() {
        assert_eq!(new_index(u32::MAX as usize - 1), Some(u32::MAX - 1));
        assert_eq!(new_index(u32::MAX as usize), None);
        let mut slots = Allocator::default();
        assert_eq!(
            slots.despawn(Entity {
                index: u32::MAX,
                generation: 0
            }),
            None
        );
    }
}
