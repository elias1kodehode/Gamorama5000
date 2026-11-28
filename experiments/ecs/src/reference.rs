use crate::{
    Component, Components, EditError, Entity, Kernel, Kind, Memory, Query, World, apply_force,
    move_position, position_bits,
};

/// A row per entity slot with optional fields. Intended for inspection and
/// correctness checks in the experiment.
#[derive(Default)]
pub struct ReferenceWorld {
    slots: Vec<Slot>,
    free: Vec<u32>,
}

struct Slot {
    generation: u32,
    components: Option<Components>,
}

impl ReferenceWorld {
    fn lookup(&self, entity: Entity) -> Option<&Components> {
        let slot = self.slots.get(entity.index as usize)?;
        if slot.generation == entity.generation {
            slot.components.as_ref()
        } else {
            None
        }
    }

    fn lookup_mut(&mut self, entity: Entity) -> Result<&mut Components, EditError> {
        self.slots
            .get_mut(entity.index as usize)
            .filter(|slot| slot.generation == entity.generation)
            .and_then(|slot| slot.components.as_mut())
            .ok_or(EditError::InvalidEntity)
    }
}

impl World for ReferenceWorld {
    const NAME: &'static str = "reference";

    fn spawn(&mut self, components: Components) -> Option<Entity> {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.components = Some(components);
            return Some(Entity {
                index,
                generation: slot.generation,
            });
        }
        let index = u32::try_from(self.slots.len()).ok()?;
        self.slots.push(Slot {
            generation: 0,
            components: Some(components),
        });
        Some(Entity {
            index,
            generation: 0,
        })
    }

    fn despawn(&mut self, entity: Entity) -> bool {
        let Some(slot) = self.slots.get_mut(entity.index as usize) else {
            return false;
        };
        if slot.generation != entity.generation || slot.components.take().is_none() {
            return false;
        }
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(entity.index);
        }
        true
    }

    fn is_alive(&self, entity: Entity) -> bool {
        self.lookup(entity).is_some()
    }

    fn insert(&mut self, entity: Entity, value: Component) -> Result<Option<Component>, EditError> {
        Ok(self.lookup_mut(entity)?.insert(value))
    }

    fn remove(&mut self, entity: Entity, kind: Kind) -> Result<Option<Component>, EditError> {
        Ok(self.lookup_mut(entity)?.remove(kind))
    }

    fn get(&self, entity: Entity, kind: Kind) -> Option<Component> {
        self.lookup(entity)?.get(kind)
    }

    fn for_each_match(&self, query: Query, mut visit: impl FnMut(Entity)) {
        for (index, slot) in self.slots.iter().enumerate() {
            if slot
                .components
                .as_ref()
                .is_some_and(|row| query.matches(row))
            {
                visit(Entity {
                    index: index as u32,
                    generation: slot.generation,
                });
            }
        }
    }

    fn execute(&mut self, kernel: Kernel, expired: &mut Vec<Entity>) -> (usize, u64) {
        let mut count = 0;
        let mut checksum = 0_u64;
        let query = kernel.query();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(row) = slot.components.as_mut().filter(|row| query.matches(row)) else {
                continue;
            };
            count += 1;
            match kernel {
                Kernel::PositionChecksum => {
                    checksum = checksum.wrapping_add(position_bits(row.position.unwrap()));
                }
                Kernel::Movement => {
                    move_position(row.position.as_mut().unwrap(), row.velocity.unwrap())
                }
                Kernel::Integration => {
                    let velocity = row.velocity.as_mut().unwrap();
                    apply_force(velocity, row.force.unwrap(), row.inverse_mass.unwrap());
                    move_position(row.position.as_mut().unwrap(), *velocity);
                }
                Kernel::Gameplay => {
                    move_position(row.position.as_mut().unwrap(), row.velocity.unwrap());
                    let health = row.health.as_mut().unwrap();
                    health.0 = health.0.saturating_sub(1);
                }
                Kernel::Particle => {
                    move_position(row.position.as_mut().unwrap(), row.velocity.unwrap());
                    let lifetime = row.lifetime.as_mut().unwrap();
                    lifetime.0 = lifetime.0.saturating_sub(1);
                    if lifetime.0 == 0 {
                        expired.push(Entity {
                            index: index as u32,
                            generation: slot.generation,
                        });
                    }
                }
            }
        }
        (count, checksum)
    }

    fn memory(&self) -> Memory {
        let rows = self
            .slots
            .iter()
            .filter_map(|slot| slot.components.as_ref());
        let live_entities = rows.clone().count();
        let live_payload = rows.map(Components::payload_bytes).sum();
        let metadata_per_slot = size_of::<Slot>() - size_of::<Components>();
        let component_capacity = self.slots.capacity() * size_of::<Components>();
        let free_list = self.free.capacity() * size_of::<u32>();
        Memory {
            live_entities,
            live_payload,
            entity_metadata: self.slots.capacity() * metadata_per_slot,
            component_capacity,
            free_list,
            auxiliary: size_of::<Self>(),
            reserved_unused: Some(
                component_capacity - live_payload
                    + (self.slots.capacity() - self.slots.len()) * metadata_per_slot
                    + (self.free.capacity() - self.free.len()) * size_of::<u32>(),
            ),
            ..Memory::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Force, InverseMass, Position, Velocity};

    #[test]
    fn slots_reuse_indices_and_reject_stale_and_invalid_handles() {
        let mut world = ReferenceWorld::default();
        let original = world.spawn_empty().unwrap();
        let p = Component::Position(Position([1.0, 2.0]));
        assert_eq!(world.insert(original, p), Ok(None));
        assert!(world.despawn(original));
        assert!(!world.despawn(original));
        let next = world.spawn_empty().unwrap();
        assert_eq!(next.index, original.index);
        assert_eq!(next.generation, original.generation + 1);
        assert_eq!(world.get(next, Kind::Position), None);
        for invalid in [
            original,
            Entity {
                index: u32::MAX,
                generation: 0,
            },
        ] {
            assert!(!world.is_alive(invalid));
            assert!(!world.despawn(invalid));
            assert_eq!(world.insert(invalid, p), Err(EditError::InvalidEntity));
            assert_eq!(
                world.remove(invalid, Kind::Position),
                Err(EditError::InvalidEntity)
            );
            assert_eq!(
                world.modify(invalid, Kind::Position, |_| p),
                Err(EditError::InvalidEntity)
            );
            assert_eq!(world.get(invalid, Kind::Position), None);
        }
    }

    #[test]
    fn exhausted_generation_retires_the_slot() {
        let mut world = ReferenceWorld::default();
        let first = world.spawn_empty().unwrap();
        world.slots[first.index as usize].generation = u32::MAX - 1;
        assert!(world.despawn(Entity {
            generation: u32::MAX - 1,
            ..first
        }));
        let last = world.spawn_empty().unwrap();
        assert_eq!(
            last,
            Entity {
                generation: u32::MAX,
                ..first
            }
        );
        assert!(world.despawn(last));
        assert!(!world.is_alive(last));
        assert_ne!(world.spawn_empty().unwrap().index, first.index);
    }

    #[test]
    fn insert_replace_modify_and_remove_have_distinct_outcomes() {
        let mut world = ReferenceWorld::default();
        let entity = world.spawn_empty().unwrap();
        let first = Component::Position(Position([1.0, 2.0]));
        let second = Component::Position(Position([5.0, 6.0]));
        assert_eq!(world.modify(entity, Kind::Position, |_| second), Ok(false));
        assert_eq!(world.insert(entity, first), Ok(None));
        assert_eq!(world.insert(entity, second), Ok(Some(first)));
        assert_eq!(
            world.modify(entity, Kind::Position, |_| Component::Velocity(Velocity(
                [0.0; 2]
            ))),
            Err(EditError::ChangedKind)
        );
        assert_eq!(world.get(entity, Kind::Position), Some(second));
        assert_eq!(world.modify(entity, Kind::Position, |_| first), Ok(true));
        assert_eq!(world.remove(entity, Kind::Position), Ok(Some(first)));
        assert_eq!(world.remove(entity, Kind::Position), Ok(None));
    }

    #[test]
    fn integration_matches_expected_mathematics_and_query_membership() {
        let mut world = ReferenceWorld::default();
        let position = Some(Position([1.0, 2.0]));
        let passive = world
            .spawn(Components {
                position,
                ..Components::default()
            })
            .unwrap();
        let active = world
            .spawn(Components {
                position,
                velocity: Some(Velocity([2.0, -4.0])),
                force: Some(Force([64.0, -128.0])),
                inverse_mass: Some(InverseMass(0.5)),
                ..Components::default()
            })
            .unwrap();
        let mut matching = Vec::new();
        world.for_each_match(Query::Integration, |id| matching.push(id));
        assert_eq!(matching, [active]);
        assert_eq!(world.execute(Kernel::Integration, &mut Vec::new()), (1, 0));
        assert_eq!(
            world.get(active, Kind::Velocity),
            Some(Component::Velocity(Velocity([2.5, -5.0])))
        );
        assert_eq!(
            world.get(active, Kind::Position),
            Some(Component::Position(Position([
                1.0 + 2.5 / 64.0,
                2.0 - 5.0 / 64.0
            ])))
        );
        assert_eq!(
            world.get(passive, Kind::Position),
            position.map(Component::Position)
        );
    }
}
