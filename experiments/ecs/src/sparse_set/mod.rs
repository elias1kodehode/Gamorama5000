mod allocator;
mod kernels;
mod storage;

use crate::{
    Component, Components, EditError, Entity, Force, Gameplay, Health, InverseMass, Kernel, Kind,
    LargePayload, Lifetime, Marker, Memory, Position, Query, Radius, Sprite, Velocity, World,
};

use self::allocator::Allocator;
use self::storage::SparseSet;

/// Sparse-set candidate for the isolated ECS comparison.
#[derive(Default)]
pub struct SparseSetWorld {
    allocator: Allocator,
    stores: Stores,
}

const _: () = assert!(Kind::ALL.len() <= 15);

fn bit(kind: Kind) -> u16 {
    1 << kind as u16
}

// The closed schema gets one set of typed columns and exhaustive boundary
// matches. The bit identities follow the same Kind used for point operations.
macro_rules! stores {
    ($($column:ident : $bundle:ident => $ty:ident),+ $(,)?) => {
        #[derive(Default)]
        struct Stores { $($column: SparseSet<$ty>),+ }

        impl Stores {
            fn bundle_mask(row: &Components) -> u16 {
                0 $(| if row.$bundle.is_some() { bit(Kind::$ty) } else { 0 })+
            }

            fn attach(&mut self, entity: Entity, row: &Components) {
                $(if let Some(value) = row.$bundle {
                    self.$column.insert(entity, value);
                })+
            }

            fn insert(&mut self, entity: Entity, value: Component) -> Option<Component> {
                match value {
                    $(Component::$ty(value) => self.$column.insert(entity, value).map(Component::$ty)),+
                }
            }

            fn remove(&mut self, index: u32, kind: Kind) -> Option<Component> {
                match kind {
                    $(Kind::$ty => self.$column.remove(index).map(Component::$ty)),+
                }
            }

            fn detach(&mut self, index: u32, mask: u16) {
                $(if mask & bit(Kind::$ty) != 0 {
                    self.$column.remove(index);
                })+
            }

            fn get(&self, index: u32, kind: Kind) -> Option<Component> {
                match kind {
                    $(Kind::$ty => self.$column.get(index).copied().map(Component::$ty)),+
                }
            }

            fn modify(
                &mut self,
                index: u32,
                kind: Kind,
                edit: impl FnOnce(Component) -> Component,
            ) -> Result<bool, EditError> {
                match kind {
                    $(Kind::$ty => {
                        let Some(value) = self.$column.get_mut(index) else { return Ok(false) };
                        let Component::$ty(replacement) = edit(Component::$ty(*value)) else {
                            return Err(EditError::ChangedKind);
                        };
                        *value = replacement;
                        Ok(true)
                    }),+
                }
            }

            fn entities(&self, kind: Kind) -> &[Entity] {
                match kind { $(Kind::$ty => self.$column.entities()),+ }
            }

            fn add_memory(&self, memory: &mut Memory) {
                $(self.$column.add_memory(memory);)+
            }
        }
    };
}

stores! {
    positions: position => Position,
    velocities: velocity => Velocity,
    forces: force => Force,
    inverse_masses: inverse_mass => InverseMass,
    lifetimes: lifetime => Lifetime,
    health: health => Health,
    radii: radius => Radius,
    sprites: sprite => Sprite,
    gameplay: gameplay => Gameplay,
    markers: marker => Marker,
    large: large => LargePayload,
}

impl SparseSetWorld {
    fn spawn_with_mask(&mut self, row: &Components, mask: u16) -> Option<Entity> {
        let entity = self.allocator.spawn(mask)?;
        if mask != 0 {
            self.stores.attach(entity, row);
        }
        Some(entity)
    }
}

impl World for SparseSetWorld {
    const NAME: &'static str = "sparse-set";

    fn spawn(&mut self, components: Components) -> Option<Entity> {
        self.spawn_with_mask(&components, Stores::bundle_mask(&components))
    }

    fn spawn_empty(&mut self) -> Option<Entity> {
        self.allocator.spawn(0)
    }

    fn spawn_batch(&mut self, row: Components, count: usize, out: &mut Vec<Entity>) -> usize {
        let mask = Stores::bundle_mask(&row);
        let start = out.len();
        for _ in 0..count {
            let Some(entity) = self.spawn_with_mask(&row, mask) else {
                break;
            };
            out.push(entity);
        }
        out.len() - start
    }

    fn despawn(&mut self, entity: Entity) -> bool {
        let Some(mask) = self.allocator.despawn(entity) else {
            return false;
        };
        self.stores.detach(entity.index, mask);
        true
    }

    fn is_alive(&self, entity: Entity) -> bool {
        self.allocator.is_alive(entity)
    }

    fn insert(&mut self, entity: Entity, value: Component) -> Result<Option<Component>, EditError> {
        let state = self
            .allocator
            .state_mut(entity)
            .ok_or(EditError::InvalidEntity)?;
        let mask = bit(value.kind());
        let previous = self.stores.insert(entity, value);
        *state |= mask;
        Ok(previous)
    }

    fn remove(&mut self, entity: Entity, kind: Kind) -> Result<Option<Component>, EditError> {
        let state = self
            .allocator
            .state_mut(entity)
            .ok_or(EditError::InvalidEntity)?;
        let mask = bit(kind);
        if *state & mask == 0 {
            return Ok(None);
        }
        let previous = self.stores.remove(entity.index, kind);
        *state &= !mask;
        Ok(previous)
    }

    fn get(&self, entity: Entity, kind: Kind) -> Option<Component> {
        if self.is_alive(entity) {
            self.stores.get(entity.index, kind)
        } else {
            None
        }
    }

    fn modify(
        &mut self,
        entity: Entity,
        kind: Kind,
        edit: impl FnOnce(Component) -> Component,
    ) -> Result<bool, EditError> {
        if !self.is_alive(entity) {
            return Err(EditError::InvalidEntity);
        }
        self.stores.modify(entity.index, kind, edit)
    }

    fn for_each_match(&self, query: Query, mut visit: impl FnMut(Entity)) {
        use Kind::*;
        let required: &[Kind] = match query {
            Query::All => {
                self.allocator.live().for_each(visit);
                return;
            }
            Query::Single(kind) => {
                self.stores.entities(kind).iter().copied().for_each(visit);
                return;
            }
            Query::Movement => &[Position, Velocity],
            Query::Integration => &[Position, Velocity, Force, InverseMass],
            Query::Gameplay => &[Position, Velocity, Health, Gameplay],
            Query::Particle => &[Position, Velocity, Lifetime],
        };
        let mask = required.iter().fold(0, |mask, &kind| mask | bit(kind));
        let driver = required
            .iter()
            .map(|&kind| self.stores.entities(kind))
            .min_by_key(|entities| entities.len())
            .expect("multi-component query is nonempty");
        for &entity in driver {
            if self.allocator.contains_components(entity.index, mask) {
                visit(entity);
            }
        }
    }

    fn execute(&mut self, kernel: Kernel, expired: &mut Vec<Entity>) -> (usize, u64) {
        self.execute_kernel(kernel, expired)
    }

    fn memory(&self) -> Memory {
        let mut memory = Memory {
            auxiliary: size_of::<Self>(),
            reserved_unused: Some(0),
            ..Memory::default()
        };
        self.allocator.add_memory(&mut memory);
        self.stores.add_memory(&mut memory);
        memory
    }
}

#[cfg(test)]
mod tests;
