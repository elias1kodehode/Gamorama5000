use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;

use super::{Entity, LocalEntity, WorldToken};

const SLOT_LIMIT: usize = u32::MAX as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ecs) struct Location {
    pub(in crate::ecs) table: u32,
    pub(in crate::ecs) row: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState {
    Live(Location),
    Vacant,
    Retired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    generation: u32,
    state: SlotState,
}

#[derive(Debug)]
pub(in crate::ecs) enum EntityError {
    ForeignWorld,
    InvalidIndex,
    StaleOrNotLive,
    CapacityExhausted,
    ReservationFailed(TryReserveError),
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignWorld => f.write_str("entity belongs to a different world"),
            Self::InvalidIndex => f.write_str("entity index is outside the allocated slots"),
            Self::StaleOrNotLive => {
                f.write_str("entity generation is stale or the slot is not live")
            }
            Self::CapacityExhausted => f.write_str("entity slot index capacity exhausted"),
            Self::ReservationFailed(error) => {
                write!(f, "could not reserve entity allocator space: {error}")
            }
        }
    }
}

impl Error for EntityError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReservationFailed(error) => Some(error),
            _ => None,
        }
    }
}

pub(in crate::ecs) struct EntityAllocator {
    world: WorldToken,
    slots: Vec<Slot>,
    free: Vec<u32>,
    live: usize,
}

impl EntityAllocator {
    pub(in crate::ecs) fn new(world: WorldToken) -> Self {
        Self {
            world,
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }

    pub(in crate::ecs) fn prepare_allocate(
        &mut self,
    ) -> Result<PreparedAllocation<'_>, EntityError> {
        self.prepare_allocate_with(SLOT_LIMIT, 1)
    }

    fn prepare_allocate_with(
        &mut self,
        limit: usize,
        additional: usize,
    ) -> Result<PreparedAllocation<'_>, EntityError> {
        let (index, reuse) = if let Some(&index) = self.free.last() {
            (index, true)
        } else {
            let len = self.slots.len();
            if len >= limit {
                return Err(EntityError::CapacityExhausted);
            }
            let index = u32::try_from(len).map_err(|_| EntityError::CapacityExhausted)?;
            self.slots
                .try_reserve(additional.max(1))
                .map_err(EntityError::ReservationFailed)?;
            (index, false)
        };
        Ok(PreparedAllocation {
            allocator: self,
            index,
            reuse,
        })
    }

    pub(in crate::ecs) fn location(&self, entity: Entity) -> Result<Location, EntityError> {
        self.live_slot(entity).map(|(_, location)| location)
    }

    pub(in crate::ecs) fn set_location(
        &mut self,
        entity: Entity,
        location: Location,
    ) -> Result<Location, EntityError> {
        let (index, previous) = self.live_slot(entity)?;
        self.slots[index].state = SlotState::Live(location);
        Ok(previous)
    }

    pub(in crate::ecs) fn prepare_release(
        &mut self,
        entity: Entity,
    ) -> Result<PreparedRelease<'_>, EntityError> {
        self.prepare_release_with(entity, 1)
    }

    fn prepare_release_with(
        &mut self,
        entity: Entity,
        additional: usize,
    ) -> Result<PreparedRelease<'_>, EntityError> {
        let (_, location) = self.live_slot(entity)?;
        let next_generation = entity.local.generation.checked_add(1);
        if next_generation.is_some() {
            self.free
                .try_reserve(additional.max(1))
                .map_err(EntityError::ReservationFailed)?;
        }
        Ok(PreparedRelease {
            allocator: self,
            index: entity.local.index,
            location,
            next_generation,
        })
    }

    fn live_slot(&self, entity: Entity) -> Result<(usize, Location), EntityError> {
        if entity.world != self.world {
            return Err(EntityError::ForeignWorld);
        }
        let index = entity.local.index as usize;
        let slot = self.slots.get(index).ok_or(EntityError::InvalidIndex)?;
        match slot.state {
            SlotState::Live(location) if slot.generation == entity.local.generation => {
                Ok((index, location))
            }
            _ => Err(EntityError::StaleOrNotLive),
        }
    }
}

/// Holds the exclusive allocator borrow from preflight through commit.
pub(in crate::ecs) struct PreparedAllocation<'a> {
    allocator: &'a mut EntityAllocator,
    index: u32,
    reuse: bool,
}

impl PreparedAllocation<'_> {
    pub(in crate::ecs) fn commit(self, location: Location) -> Entity {
        let allocator = self.allocator;
        let generation = if self.reuse {
            let index = allocator.free.pop();
            debug_assert_eq!(index, Some(self.index));
            let slot = &mut allocator.slots[self.index as usize];
            debug_assert_eq!(slot.state, SlotState::Vacant);
            slot.state = SlotState::Live(location);
            slot.generation
        } else {
            debug_assert!(allocator.slots.len() < allocator.slots.capacity());
            allocator.slots.push(Slot {
                generation: 0,
                state: SlotState::Live(location),
            });
            0
        };
        allocator.live += 1;
        Entity {
            world: allocator.world,
            local: LocalEntity {
                index: self.index,
                generation,
            },
        }
    }
}

/// Keeps the validated live identity and reserved release capacity together.
pub(in crate::ecs) struct PreparedRelease<'a> {
    allocator: &'a mut EntityAllocator,
    index: u32,
    location: Location,
    next_generation: Option<u32>,
}

impl PreparedRelease<'_> {
    pub(in crate::ecs) fn location(&self) -> Location {
        self.location
    }

    pub(in crate::ecs) fn commit(self) {
        let slot = &mut self.allocator.slots[self.index as usize];
        if let Some(generation) = self.next_generation {
            debug_assert!(self.allocator.free.len() < self.allocator.free.capacity());
            slot.generation = generation;
            slot.state = SlotState::Vacant;
            self.allocator.free.push(self.index);
        } else {
            slot.state = SlotState::Retired;
        }
        self.allocator.live -= 1;
    }
}

#[cfg(test)]
mod tests;
