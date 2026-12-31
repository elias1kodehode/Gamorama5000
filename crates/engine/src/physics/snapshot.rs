//! In-memory copies of committed world state, independent of runtime state.

use std::num::NonZeroU64;

use super::storage::LocalId;
use super::{BodyId, ColliderId, ColliderPair, PhysicsError, PhysicsWorld2d, next_world_token};

/// Reusable image of a world, including its solver and observation histories.
/// This type is opaque and has no serialized representation.
pub struct PhysicsWorldSnapshot2d {
    state: PhysicsWorld2d,
}

/// Estimated retained vector payload, excluding allocator and type overhead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhysicsSnapshotInfo2d {
    pub tick: u64,
    pub bodies: usize,
    pub colliders: usize,
    pub reserved_bytes: usize,
}

/// An independent world and the translation for handles alive at capture.
pub struct PhysicsBranch2d {
    pub world: PhysicsWorld2d,
    pub handles: PhysicsHandleMap2d,
}

/// Maps source handles to their corresponding identities at a restore or fork.
/// The returned handles can become stale after edits to the destination.
pub struct PhysicsHandleMap2d {
    source: NonZeroU64,
    destination: NonZeroU64,
    bodies: Vec<LocalId>,
    colliders: Vec<LocalId>,
}

impl PhysicsHandleMap2d {
    pub fn body(&self, id: BodyId) -> Result<BodyId, PhysicsError> {
        self.resolve(id.token, id.local, &self.bodies)?;
        Ok(BodyId {
            token: self.destination,
            ..id
        })
    }

    pub fn collider(&self, id: ColliderId) -> Result<ColliderId, PhysicsError> {
        self.resolve(id.token, id.local, &self.colliders)?;
        Ok(ColliderId {
            token: self.destination,
            ..id
        })
    }

    fn resolve(
        &self,
        token: NonZeroU64,
        local: LocalId,
        captured: &[LocalId],
    ) -> Result<(), PhysicsError> {
        if token != self.source {
            return Err(PhysicsError::ForeignWorld);
        }
        captured
            .binary_search(&local)
            .map_err(|_| PhysicsError::StaleIdentity)?;
        Ok(())
    }
}

impl PhysicsWorldSnapshot2d {
    pub fn info(&self) -> PhysicsSnapshotInfo2d {
        self.state.snapshot_info()
    }

    /// Create a new world with fresh identities from this reusable image.
    pub fn fork(&self) -> Result<PhysicsBranch2d, PhysicsError> {
        self.state.fork()
    }
}

impl PhysicsWorld2d {
    /// Capture the committed physics world and inputs already applied to it.
    pub fn capture_snapshot(&self) -> Result<PhysicsWorldSnapshot2d, PhysicsError> {
        Ok(PhysicsWorldSnapshot2d {
            state: self.copy_persistent(self.state.token)?,
        })
    }

    /// Deep-copy the world without retaining an intermediate snapshot.
    pub fn fork(&self) -> Result<PhysicsBranch2d, PhysicsError> {
        let destination = next_world_token()?;
        let mut handles = PhysicsHandleMap2d {
            source: self.state.token,
            destination,
            bodies: Vec::new(),
            colliders: Vec::new(),
        };
        handles.bodies.try_reserve_exact(self.body_count())?;
        handles.colliders.try_reserve_exact(self.collider_count())?;
        handles
            .bodies
            .extend(self.state.bodies.iter().map(|(id, _)| id));
        handles
            .colliders
            .extend(self.state.colliders.iter().map(|(id, _)| id));
        handles.bodies.sort_unstable();
        handles.colliders.sort_unstable();
        Ok(PhysicsBranch2d {
            world: self.copy_persistent(destination)?,
            handles,
        })
    }

    /// Atomically replace this world from a reusable in-process image.
    /// The returned mapping takes handles from the snapshot's source world.
    /// All handles previously issued by the destination are invalidated.
    pub fn restore_snapshot(
        &mut self,
        snapshot: &PhysicsWorldSnapshot2d,
    ) -> Result<PhysicsHandleMap2d, PhysicsError> {
        let PhysicsBranch2d { world, handles } = snapshot.fork()?;
        *self = world;
        Ok(handles)
    }

    fn copy_persistent(&self, token: NonZeroU64) -> Result<Self, PhysicsError> {
        Ok(Self {
            state: super::WorldState {
                token,
                bodies: self.state.bodies.copy_live()?,
                colliders: self.state.colliders.copy_live()?,
            },
            detection: Default::default(),
            simulation: self.simulation.copy_persistent(token)?,
            contact_history: self
                .contact_history
                .as_ref()
                .map(|h| h.copy_persistent(token))
                .transpose()?,
            contact_details: self
                .contact_details
                .as_ref()
                .map(|h| h.copy_persistent(token))
                .transpose()?,
            spatial_results: Vec::new(),
            geometry_results: Vec::new(),
        })
    }

    /// Estimated payload of state included in an in-memory snapshot.
    pub fn snapshot_info(&self) -> PhysicsSnapshotInfo2d {
        let bodies = self.body_storage();
        let colliders = self.collider_storage();
        PhysicsSnapshotInfo2d {
            tick: self.completed_ticks(),
            bodies: bodies.live,
            colliders: colliders.live,
            reserved_bytes: bodies.live_record_bytes
                + bodies.slot_bytes
                + colliders.live_record_bytes
                + colliders.slot_bytes
                + self.simulation.persistent_bytes()
                + self.contact_event_storage().map_or(0, |s| s.live_bytes)
                + self
                    .contact_details
                    .as_ref()
                    .map_or(0, |h| h.persistent_bytes()),
        }
    }
}

pub(super) fn copy_slice<T: Clone>(values: &[T]) -> Result<Vec<T>, PhysicsError> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(values.len())?;
    copy.extend_from_slice(values);
    Ok(copy)
}

pub(super) fn retoken_pair(pair: &mut ColliderPair, token: NonZeroU64) {
    pair.a.token = token;
    pair.b.token = token;
}

pub(super) fn retoken_bodies(bodies: &mut [BodyId; 2], token: NonZeroU64) {
    for id in bodies {
        id.token = token;
    }
}
