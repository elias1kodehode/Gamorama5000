use crate::{Component, Components, Force, InverseMass, Kind, Position, Velocity};

/// World-local generational ID. Its bits are meaningful only in its issuing world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entity {
    pub index: u32,
    pub generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    InvalidEntity,
    ChangedKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    All,
    Single(Kind),
    Movement,
    Integration,
    Gameplay,
    Particle,
}

impl Query {
    pub fn matches(self, row: &Components) -> bool {
        let moving = || row.position.is_some() && row.velocity.is_some();
        match self {
            Self::All => true,
            Self::Single(kind) => row.contains(kind),
            Self::Movement => moving(),
            Self::Integration => moving() && row.force.is_some() && row.inverse_mass.is_some(),
            Self::Gameplay => moving() && row.health.is_some() && row.gameplay.is_some(),
            Self::Particle => moving() && row.lifetime.is_some(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Kernel {
    Movement,
    Integration,
    Gameplay,
    Particle,
    PositionChecksum,
}

impl Kernel {
    pub fn query(self) -> Query {
        match self {
            Self::Movement => Query::Movement,
            Self::Integration => Query::Integration,
            Self::Gameplay => Query::Gameplay,
            Self::Particle => Query::Particle,
            Self::PositionChecksum => Query::Single(Kind::Position),
        }
    }
}

/// A static contract for independent experimental stores. Each kernel can use
/// the store's native iteration. Point access is a separate operation.
pub trait World: Default {
    const NAME: &'static str;

    fn spawn(&mut self, components: Components) -> Option<Entity>;
    fn despawn(&mut self, entity: Entity) -> bool;
    fn is_alive(&self, entity: Entity) -> bool;
    fn insert(&mut self, entity: Entity, value: Component) -> Result<Option<Component>, EditError>;
    fn remove(&mut self, entity: Entity, kind: Kind) -> Result<Option<Component>, EditError>;
    fn get(&self, entity: Entity, kind: Kind) -> Option<Component>;
    fn for_each_match(&self, query: Query, visit: impl FnMut(Entity));

    /// Returns matched entity count and checksum. A particle kernel also
    /// appends expired handles in native order to the provided scratch vector.
    fn execute(&mut self, kernel: Kernel, expired: &mut Vec<Entity>) -> (usize, u64);

    fn memory(&self) -> Memory;

    fn spawn_empty(&mut self) -> Option<Entity> {
        self.spawn(Components::default())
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
        let Some(old) = self.get(entity, kind) else {
            return Ok(false);
        };
        let new = edit(old);
        if new.kind() != kind {
            return Err(EditError::ChangedKind);
        }
        self.insert(entity, new)?;
        Ok(true)
    }

    /// Appends up to count identical rows and returns the number spawned.
    fn spawn_batch(&mut self, row: Components, count: usize, out: &mut Vec<Entity>) -> usize {
        let start = out.len();
        for _ in 0..count {
            let Some(entity) = self.spawn(row) else { break };
            out.push(entity);
        }
        out.len() - start
    }

    fn despawn_batch(&mut self, entities: &[Entity]) -> usize {
        entities
            .iter()
            .filter(|&&entity| self.despawn(entity))
            .count()
    }
}

/// Capacity-derived estimates, excluding allocator and process overhead.
/// Split any co-located allocation consistently so the categories can be
/// summed. None marks an aggregate that could not be estimated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub live_entities: usize,
    pub live_payload: usize,
    pub entity_metadata: usize,
    pub sparse_indices: usize,
    pub dense_indices: usize,
    pub archetype_metadata: usize,
    pub component_capacity: usize,
    pub free_list: usize,
    pub auxiliary: usize,
    pub reserved_unused: Option<usize>,
}

impl Memory {
    pub fn reserved(self) -> usize {
        self.entity_metadata
            + self.sparse_indices
            + self.dense_indices
            + self.archetype_metadata
            + self.component_capacity
            + self.free_list
            + self.auxiliary
    }
}

pub const DT: f32 = 1.0 / 64.0;

pub fn move_position(position: &mut Position, velocity: Velocity) {
    for (coordinate, speed) in position.0.iter_mut().zip(velocity.0) {
        *coordinate += speed * DT;
    }
}

pub fn apply_force(velocity: &mut Velocity, force: Force, inverse_mass: InverseMass) {
    for (speed, force) in velocity.0.iter_mut().zip(force.0) {
        *speed += (force * inverse_mass.0) * DT;
    }
}

/// Bitwise contribution for order-independent read-only traversal checksums.
pub fn position_bits(position: Position) -> u64 {
    u64::from(position.0[0].to_bits()) << 32 | u64::from(position.0[1].to_bits())
}
