//! Authoritative, headless 2D physics state in meters, seconds and kilograms.
//!
//! Coordinates are Y-up, angles are counterclockwise radians, and all physical
//! scalars are `f64`. Descriptors are validated at the world boundary. Bodies
//! and colliders have independent lifetimes and opaque world-scoped handles.
//!
//! ```
//! use gamorama5000_engine::physics::{
//!     BodyDesc2d, BodyMode2d, ColliderDesc2d, Force2d, MassProperties2d,
//!     PhysicsError, PhysicsWorld2d, Pose2d, RestitutionCombine2d, Shape2d, Velocity2d,
//! };
//!
//! let mut world = PhysicsWorld2d::new()?;
//! world.set_restitution_combine(RestitutionCombine2d::Minimum);
//! let ball = world.create_body(BodyDesc2d {
//!     pose: Pose2d { position: [0.0, 3.0], angle: 0.0 },
//!     mode: BodyMode2d::Dynamic {
//!         velocity: Velocity2d::default(),
//!         mass: MassProperties2d { mass: 2.0, bare_inertia: 1.0 },
//!     },
//! })?;
//! let disk = world.attach_collider(ball, ColliderDesc2d::new(Shape2d::Circle { radius: 0.5 }))?;
//! let floor = world.create_body(BodyDesc2d {
//!     pose: Pose2d { position: [0.0, -0.5], angle: 0.0 },
//!     mode: BodyMode2d::Static,
//! })?;
//! let floor_shape = world.attach_collider(
//!     floor, ColliderDesc2d::new(Shape2d::Box { half_extents: [5.0, 0.5] }),
//! )?;
//! assert_eq!(world.body(ball)?.inertia, 0.25);
//! world.apply_impulse(ball, [2.0, 0.0])?;
//! world.apply_impulse_at_point(ball, [0.0, 1.0], [0.25, 3.0])?;
//! world.apply_angular_impulse(ball, 0.25)?;
//! assert_eq!(world.body(ball)?.velocity, Velocity2d { linear: [1.0, 0.5], angular: 2.0 });
//! world.set_force(ball, Force2d { linear: [2.0, 0.0], torque: 0.0 })?;
//! world.teleport(ball, Pose2d { position: [1.0, 3.0], angle: 0.0 })?;
//! assert_eq!(world.body(ball)?.pose.position, [1.0, 3.0]);
//! world.destroy_collider(disk)?;
//! assert_eq!(world.body(ball)?.inertia, 1.0);
//! world.destroy_body(ball)?;
//! world.destroy_body(floor)?;
//! assert!(world.collider(floor_shape).is_err());
//! # Ok::<(), PhysicsError>(())
//! ```

use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

pub(in crate::physics) const MAX_WORKERS: usize = 24;

mod collision;
pub mod events;
mod geometry;
pub mod prediction;
mod simulation;
mod snapshot;
mod storage;
mod transaction;
mod types;
#[cfg(feature = "profiling")]
pub use collision::CollisionTimings;
pub use collision::query::{self, PhysicsQueries};
pub use collision::{
    ColliderPair, CollisionDetection, CollisionStats, CollisionStorage, ContactKind,
    ContactManifold2d, ContactPoint2d,
};
pub use events::ContactTransition;
pub use geometry::{Face as ContactFace, Feature as ContactFeature};
#[cfg(feature = "profiling")]
pub use simulation::StepTimings;
pub use simulation::ccd::{self, CcdConfig2d};
pub use simulation::execution::{PhysicsExecutionConfig2d, PhysicsExecutor2d};
pub use simulation::sensors::{
    ContinuousSensorConfig2d, ContinuousSensorStats2d, SensorObservation2d,
    SensorObservationBatch2d, SensorOrigin2d, SensorTransition2d,
};
pub use simulation::{
    ParallelSolverStats2d, ParallelSolverTimings2d, SolverIslandBody2d, SolverIslandContact2d,
};
pub use simulation::{StepConfig2d, StepReport, StepStorage};
pub use snapshot::{
    PhysicsBranch2d, PhysicsHandleMap2d, PhysicsSnapshotInfo2d, PhysicsWorldSnapshot2d,
};
pub use transaction::{
    BodyPatch2d, ClearancePolicy2d, ColliderPatch2d, PhysicsEdit2d, PhysicsEditError2d,
    PhysicsEditReport2d,
};
pub use types::*;

use storage::{Dense, LocalId};

pub mod runtime;

/// Runtime body identity. Destroying the body invalidates all copies.
///
/// ```compile_fail
/// use gamorama5000_engine::physics::BodyId;
/// let _ = BodyId::from_raw(1, 0, 0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyId {
    token: NonZeroU64,
    local: LocalId,
}

impl BodyId {
    /// Deterministic, world-token-independent body identifier for replay traces.
    pub(crate) fn replay_key(self) -> u64 {
        ((u64::from(self.local.generation()) << 32) | u64::from(self.local.slot())) + 1
    }
}

/// Runtime collider identity, distinct from its owning body identity.
///
/// ```compile_fail
/// use gamorama5000_engine::physics::{BodyId, ColliderId};
/// fn use_body(_: BodyId) {}
/// fn use_collider_as_body(id: ColliderId) { use_body(id); }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ColliderId {
    token: NonZeroU64,
    local: LocalId,
}

/// Tight, conservatively rounded bounds in physical coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColliderBounds2d {
    pub min: [f64; 2],
    pub max: [f64; 2],
}

/// Failure to create, resolve or edit authoritative physics state.
#[derive(Debug)]
#[non_exhaustive]
pub enum PhysicsError {
    WorldIdentityExhausted,
    ForeignWorld,
    StaleIdentity,
    AlreadyAttached,
    BodyKindMismatch,
    InvalidNumber(&'static str),
    CapacityExhausted,
    RevisionExhausted,
    ReservationFailed(TryReserveError),
    CollisionLimit(&'static str),
    CollisionGeometry(&'static str),
    CollisionIntegrity(&'static str),
    SimulationLimit(&'static str),
    EventLimit(&'static str),
    QueryLimit(&'static str),
    SimulationNumerical(&'static str),
    SimulationTickExhausted,
    GeometryWorkerFailed,
    SolverWorkerFailed,
}

impl fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorldIdentityExhausted => f.write_str("physics world identities exhausted"),
            Self::ForeignWorld => f.write_str("physics handle belongs to another world"),
            Self::StaleIdentity => f.write_str("physics handle no longer resolves"),
            Self::AlreadyAttached => f.write_str("body already has a collider"),
            Self::BodyKindMismatch => f.write_str("operation is unsupported for this body kind"),
            Self::InvalidNumber(field) => write!(f, "unsupported physics value for {field}"),
            Self::CapacityExhausted => f.write_str("physics slot capacity exhausted"),
            Self::RevisionExhausted => f.write_str("physics revision exhausted"),
            Self::ReservationFailed(error) => {
                write!(f, "could not reserve physics storage: {error}")
            }
            Self::CollisionLimit(resource) => write!(f, "collision detection exceeded {resource}"),
            Self::CollisionGeometry(reason) => write!(f, "collision geometry failed: {reason}"),
            Self::CollisionIntegrity(reason) => {
                write!(f, "collision index failed validation: {reason}")
            }
            Self::SimulationLimit(resource) => write!(f, "physics step exceeded {resource}"),
            Self::EventLimit(resource) => write!(f, "contact event tracking exceeded {resource}"),
            Self::QueryLimit(resource) => write!(f, "spatial query exceeded {resource}"),
            Self::SimulationNumerical(reason) => {
                write!(f, "physics step failed numerically: {reason}")
            }
            Self::SimulationTickExhausted => f.write_str("physics step counter exhausted"),
            Self::GeometryWorkerFailed => f.write_str("parallel physics geometry worker failed"),
            Self::SolverWorkerFailed => f.write_str("parallel physics solver worker failed"),
        }
    }
}

impl Error for PhysicsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReservationFailed(error) => Some(error),
            _ => None,
        }
    }
}

impl From<TryReserveError> for PhysicsError {
    fn from(error: TryReserveError) -> Self {
        Self::ReservationFailed(error)
    }
}

/// Storage counts and estimated vector bytes. Excludes allocator overhead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StorageStats {
    pub live: usize,
    pub slots: usize,
    pub vacant: usize,
    pub retired: usize,
    pub dense_capacity: usize,
    pub slot_capacity: usize,
    pub live_record_bytes: usize,
    /// Bytes occupied by all allocated slot records, including retired slots.
    pub slot_bytes: usize,
    /// Combined dense and slot vector capacity in bytes.
    pub reserved_bytes: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct Body {
    kind: BodyKind,
    pose: Pose2d,
    velocity: Velocity2d,
    mass: Option<MassProperties2d>,
    inertia: f64,
    force: Force2d,
    collider: Option<LocalId>,
    user_data: u64,
    motion_revision: u32,
    teleport_revision: u32,
    mass_revision: u32,
}

impl Body {
    fn replace_velocity(&mut self, velocity: Velocity2d) -> Result<(), PhysicsError> {
        velocity.validate()?;
        self.motion_revision = next_revision(self.motion_revision, self.velocity != velocity)?;
        self.velocity = velocity;
        Ok(())
    }

    fn snapshot(self, token: NonZeroU64) -> BodyState2d {
        BodyState2d {
            kind: self.kind,
            pose: self.pose,
            velocity: self.velocity,
            force: self.force,
            collider: self.collider.map(|local| ColliderId { token, local }),
            mass: self.mass,
            inertia: self.inertia,
            user_data: self.user_data,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Collider {
    body: LocalId,
    desc: ColliderDesc2d,
    shape_revision: u32,
    policy_revision: u32,
}

struct WorldState {
    token: NonZeroU64,
    bodies: Dense<Body>,
    colliders: Dense<Collider>,
}

impl WorldState {
    fn body_count(&self) -> usize {
        self.bodies.len()
    }

    fn collider_count(&self) -> usize {
        self.colliders.len()
    }

    fn check_token(&self, token: NonZeroU64) -> Result<(), PhysicsError> {
        if self.token == token {
            Ok(())
        } else {
            Err(PhysicsError::ForeignWorld)
        }
    }

    fn body_index(&self, id: BodyId) -> Result<usize, PhysicsError> {
        self.check_token(id.token)?;
        self.bodies.index(id.local)
    }

    fn collider_index(&self, id: ColliderId) -> Result<usize, PhysicsError> {
        self.check_token(id.token)?;
        self.colliders.index(id.local)
    }

    fn collider(&self, id: ColliderId) -> Result<ColliderState2d, PhysicsError> {
        let collider = self.colliders.get(self.collider_index(id)?);
        Ok(ColliderState2d {
            body: BodyId {
                token: self.token,
                local: collider.body,
            },
            desc: collider.desc,
            user_data: collider.desc.user_data,
        })
    }
}

/// Owns authoritative body and collider state for one 2D world.
///
/// Holds authoritative state for fixed stepping, collision detection and
/// lifecycle edits. Keep handles on the application side and read snapshots
/// without exposing mutable storage.
pub struct PhysicsWorld2d {
    state: WorldState,
    detection: collision::Detection,
    simulation: simulation::Simulation,
    contact_history: Option<events::ContactHistory>,
    contact_details: Option<simulation::detail::DetailHistory>,
    spatial_results: Vec<query::QueryHit>,
    geometry_results: Vec<query::GeometryHit2d>,
}

impl PhysicsWorld2d {
    /// Create a distinct empty world.
    pub fn new() -> Result<Self, PhysicsError> {
        Self::with_step_config(StepConfig2d::default())
    }

    /// Create an empty world with a validated fixed simulation interval.
    pub fn with_step_config(config: StepConfig2d) -> Result<Self, PhysicsError> {
        let simulation = simulation::Simulation::new(config)?;
        Ok(Self {
            state: WorldState {
                token: next_world_token()?,
                bodies: Dense::new(),
                colliders: Dense::new(),
            },
            detection: collision::Detection::default(),
            simulation,
            contact_history: None,
            contact_details: None,
            spatial_results: Vec::new(),
            geometry_results: Vec::new(),
        })
    }

    pub fn body_count(&self) -> usize {
        self.state.body_count()
    }
    pub fn collider_count(&self) -> usize {
        self.state.collider_count()
    }
    pub fn body_storage(&self) -> StorageStats {
        self.state.bodies.stats()
    }
    pub fn collider_storage(&self) -> StorageStats {
        self.state.colliders.stats()
    }

    /// Reserve space for this many additional bodies.
    pub fn reserve_bodies(&mut self, additional: usize) -> Result<(), PhysicsError> {
        self.state.bodies.reserve(additional)
    }

    /// Reserve space for this many additional colliders.
    pub fn reserve_colliders(&mut self, additional: usize) -> Result<(), PhysicsError> {
        self.state.colliders.reserve(additional)
    }

    pub fn create_body(
        &mut self,
        desc: impl Into<TaggedBodyDesc2d>,
    ) -> Result<BodyId, PhysicsError> {
        let TaggedBodyDesc2d { desc, user_data } = desc.into();
        desc.pose.validate()?;
        let (kind, velocity, mass) = match desc.mode {
            BodyMode2d::Static => (BodyKind::Static, Velocity2d::default(), None),
            BodyMode2d::Kinematic { velocity } => (BodyKind::Kinematic, velocity, None),
            BodyMode2d::Dynamic { velocity, mass } => {
                mass.validate()?;
                (BodyKind::Dynamic, velocity, Some(mass))
            }
        };
        velocity.validate()?;
        let local = self.state.bodies.insert(Body {
            kind,
            pose: desc.pose,
            velocity,
            mass,
            inertia: mass.map_or(0.0, |mass| mass.bare_inertia),
            force: Force2d::default(),
            collider: None,
            user_data,
            motion_revision: 0,
            teleport_revision: 0,
            mass_revision: 0,
        })?;
        Ok(BodyId {
            token: self.state.token,
            local,
        })
    }

    /// Attach a centered collider to a body with no collider.
    pub fn attach_collider(
        &mut self,
        body: BodyId,
        desc: ColliderDesc2d,
    ) -> Result<ColliderId, PhysicsError> {
        let row = self.body_index(body)?;
        let owner = self.state.bodies.get(row);
        if owner.collider.is_some() {
            return Err(PhysicsError::AlreadyAttached);
        }
        desc.validate()?;
        let inertia = effective_inertia(owner.mass, Some(desc.shape))?;
        let local = self.state.colliders.insert(Collider {
            body: body.local,
            desc,
            shape_revision: 0,
            policy_revision: 0,
        })?;
        let owner = self.state.bodies.get_mut(row);
        owner.collider = Some(local);
        owner.inertia = inertia;
        self.detection.invalidate_spatial();
        Ok(ColliderId {
            token: self.state.token,
            local,
        })
    }

    pub fn body(&self, id: BodyId) -> Result<BodyState2d, PhysicsError> {
        Ok(self
            .state
            .bodies
            .get(self.body_index(id)?)
            .snapshot(self.state.token))
    }

    pub fn collider(&self, id: ColliderId) -> Result<ColliderState2d, PhysicsError> {
        self.state.collider(id)
    }

    /// Read the optional application-owned `u64` tag stored on a live body.
    pub fn body_user_data(&self, id: BodyId) -> Result<u64, PhysicsError> {
        Ok(self.state.bodies.get(self.body_index(id)?).user_data)
    }

    /// Replace the optional application-owned `u64` tag on a live body.
    /// Does not affect motion/mass revisions, warm-start caches, or spatial indices.
    pub fn set_body_user_data(&mut self, id: BodyId, user_data: u64) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        self.state.bodies.get_mut(row).user_data = user_data;
        Ok(())
    }

    /// Read the optional application-owned `u64` tag stored on a live collider.
    pub fn collider_user_data(&self, id: ColliderId) -> Result<u64, PhysicsError> {
        Ok(self
            .state
            .colliders
            .get(self.collider_index(id)?)
            .desc
            .user_data)
    }

    /// Replace the optional application-owned `u64` tag on a live collider.
    /// Does not affect shape/policy revisions, warm-start caches, or spatial indices.
    pub fn set_collider_user_data(
        &mut self,
        id: ColliderId,
        user_data: u64,
    ) -> Result<(), PhysicsError> {
        let row = self.collider_index(id)?;
        self.state.colliders.get_mut(row).desc.user_data = user_data;
        Ok(())
    }

    /// Read current bounds from the same checked geometry used by the detector.
    pub fn collider_bounds(&self, id: ColliderId) -> Result<ColliderBounds2d, PhysicsError> {
        let collider = self.state.colliders.get(self.collider_index(id)?);
        let owner = self
            .state
            .bodies
            .get(self.state.bodies.index(collider.body)?);
        let bounds = geometry::shape(owner.pose, collider.desc.shape)?.aabb();
        Ok(ColliderBounds2d {
            min: bounds.min().into(),
            max: bounds.max().into(),
        })
    }

    /// Read current bodies in dense order. Deletion can change this order.
    pub fn bodies(&self) -> impl ExactSizeIterator<Item = (BodyId, BodyState2d)> + '_ {
        self.state.bodies.iter().map(|(local, body)| {
            (
                BodyId {
                    token: self.state.token,
                    local,
                },
                body.snapshot(self.state.token),
            )
        })
    }

    /// Destroy a body and its collider, if attached.
    pub fn destroy_body(&mut self, id: BodyId) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        if let Some(local) = self.state.bodies.get(row).collider {
            let collider_row = self.state.colliders.index(local)?;
            debug_assert_eq!(self.state.colliders.get(collider_row).body, id.local);
            self.state.colliders.remove(collider_row);
            if let Some(sensors) = &mut self.simulation.sensors {
                sensors.remove(local);
            }
            self.detection.invalidate_spatial();
        }
        if let Some(ccd) = &mut self.simulation.ccd {
            ccd.remove_body(id.local);
        }
        self.state.bodies.remove(row);
        Ok(())
    }

    /// Detach and destroy a collider. The body returns to its bare inertia.
    pub fn destroy_collider(&mut self, id: ColliderId) -> Result<(), PhysicsError> {
        let row = self.collider_index(id)?;
        let owner_row = self
            .state
            .bodies
            .index(self.state.colliders.get(row).body)?;
        let owner = self.state.bodies.get_mut(owner_row);
        debug_assert_eq!(owner.collider, Some(id.local));
        owner.collider = None;
        owner.inertia = owner.mass.map_or(0.0, |mass| mass.bare_inertia);
        self.state.colliders.remove(row);
        if let Some(sensors) = &mut self.simulation.sensors {
            sensors.remove(id.local);
        }
        self.detection.invalidate_spatial();
        Ok(())
    }

    /// Replace pose as a discontinuity while preserving velocity and force.
    pub fn teleport(&mut self, id: BodyId, pose: Pose2d) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        pose.validate()?;
        let body = self.state.bodies.get_mut(row);
        body.motion_revision = next_revision(body.motion_revision, true)?;
        body.teleport_revision = body.motion_revision;
        body.pose = pose;
        if let Some(collider) = body.collider {
            self.detection.invalidate_collider(collider);
        }
        Ok(())
    }

    /// Set prescribed kinematic or current dynamic velocities. A changed
    /// value invalidates warm-start history at this endpoint.
    pub fn set_velocity(&mut self, id: BodyId, value: Velocity2d) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        let body = self.state.bodies.get_mut(row);
        if body.kind == BodyKind::Static {
            return Err(PhysicsError::BodyKindMismatch);
        }
        body.replace_velocity(value)
    }

    /// Apply a world-space linear impulse in N·s through the center of mass.
    ///
    /// Changes only linear velocity, by impulse divided by mass. Like other
    /// impulses, it is immediate and leaves pose and persistent force intact.
    ///
    /// All impulse operations require a live dynamic body in this world.
    /// An immovable body returns [`PhysicsError::BodyKindMismatch`]. An
    /// invalid input or resulting velocity returns [`PhysicsError::InvalidNumber`].
    /// Rejected operations leave the body untouched. A change to velocity
    /// invalidates warm-start history at that endpoint. Zero impulses are no-ops.
    pub fn apply_impulse(&mut self, id: BodyId, impulse: [f64; 2]) -> Result<(), PhysicsError> {
        self.apply_linear_impulse(id, impulse, None)
    }

    /// Apply a world-space linear impulse in N·s at a world-space point in meters.
    ///
    /// Changes linear velocity and adds `(point - center) × impulse / inertia`
    /// to angular velocity. Positive angular velocity is counterclockwise.
    /// The point can lie outside the collider, within ±100,000 m per axis.
    pub fn apply_impulse_at_point(
        &mut self,
        id: BodyId,
        impulse: [f64; 2],
        point: [f64; 2],
    ) -> Result<(), PhysicsError> {
        self.apply_linear_impulse(id, impulse, Some(point))
    }

    /// Apply angular impulse in N·m·s (positive counterclockwise).
    ///
    /// Changes only angular velocity, by angular impulse divided by the
    /// current centered inertia.
    pub fn apply_angular_impulse(&mut self, id: BodyId, impulse: f64) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        let body = self.state.bodies.get_mut(row);
        if body.kind != BodyKind::Dynamic {
            return Err(PhysicsError::BodyKindMismatch);
        }
        if !impulse.is_finite() {
            return Err(PhysicsError::InvalidNumber("angular impulse"));
        }
        let mut velocity = body.velocity;
        velocity.angular += impulse * body.inertia.recip();
        if velocity != body.velocity {
            body.replace_velocity(velocity)?;
        }
        Ok(())
    }

    fn apply_linear_impulse(
        &mut self,
        id: BodyId,
        impulse: [f64; 2],
        point: Option<[f64; 2]>,
    ) -> Result<(), PhysicsError> {
        use geometry::Vec2;

        let row = self.body_index(id)?;
        let body = self.state.bodies.get_mut(row);
        let mass = body.mass.ok_or(PhysicsError::BodyKindMismatch)?;
        let impulse = Vec2::from(impulse);
        if !impulse.finite() {
            return Err(PhysicsError::InvalidNumber("linear impulse"));
        }
        let mut velocity = body.velocity;
        velocity.linear = (Vec2::from(velocity.linear) + impulse * mass.mass.recip()).into();
        if let Some(point) = point {
            types::bounded(point, types::MAX_CENTER, "impulse point")?;
            let arm = Vec2::from(point) - Vec2::from(body.pose.position);
            velocity.angular += arm.cross(impulse) * body.inertia.recip();
        }
        if velocity != body.velocity {
            body.replace_velocity(velocity)?;
        }
        Ok(())
    }

    /// Replace the applied force and torque on a dynamic body.
    pub fn set_force(&mut self, id: BodyId, value: Force2d) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        let body = self.state.bodies.get_mut(row);
        if body.kind != BodyKind::Dynamic {
            return Err(PhysicsError::BodyKindMismatch);
        }
        value.validate()?;
        body.force = value;
        Ok(())
    }

    /// Replace dynamic mass and bare inertia and recompute effective inertia.
    pub fn set_mass(&mut self, id: BodyId, mass: MassProperties2d) -> Result<(), PhysicsError> {
        let row = self.body_index(id)?;
        let body = self.state.bodies.get(row);
        let previous = body.mass.ok_or(PhysicsError::BodyKindMismatch)?;
        mass.validate()?;
        let shape = if let Some(local) = body.collider {
            Some(
                self.state
                    .colliders
                    .get(self.state.colliders.index(local)?)
                    .desc
                    .shape,
            )
        } else {
            None
        };
        let inertia = effective_inertia(Some(mass), shape)?;
        let revision = next_revision(body.mass_revision, mass != previous)?;
        let body = self.state.bodies.get_mut(row);
        body.mass_revision = revision;
        body.mass = Some(mass);
        body.inertia = inertia;
        Ok(())
    }

    /// Replace shape, material and filter settings, keeping identity and owner.
    pub fn edit_collider(
        &mut self,
        id: ColliderId,
        desc: ColliderDesc2d,
    ) -> Result<(), PhysicsError> {
        let row = self.collider_index(id)?;
        desc.validate()?;
        let original = *self.state.colliders.get(row);
        let owner_row = self.state.bodies.index(original.body)?;
        let inertia = effective_inertia(self.state.bodies.get(owner_row).mass, Some(desc.shape))?;
        let shape_revision =
            next_revision(original.shape_revision, desc.shape != original.desc.shape)?;
        let policy_revision = next_revision(
            original.policy_revision,
            desc.material != original.desc.material
                || desc.sensor != original.desc.sensor
                || desc.filter != original.desc.filter,
        )?;
        *self.state.colliders.get_mut(row) = Collider {
            desc,
            shape_revision,
            policy_revision,
            ..original
        };
        self.state.bodies.get_mut(owner_row).inertia = inertia;
        if !desc.sensor
            && let Some(sensors) = &mut self.simulation.sensors
        {
            sensors.remove(id.local);
        }
        if original.desc.shape != desc.shape
            || original.desc.sensor != desc.sensor
            || original.desc.filter != desc.filter
        {
            self.detection.invalidate_collider(id.local);
        }
        Ok(())
    }

    fn body_index(&self, id: BodyId) -> Result<usize, PhysicsError> {
        self.state.body_index(id)
    }

    fn collider_index(&self, id: ColliderId) -> Result<usize, PhysicsError> {
        self.state.collider_index(id)
    }
}

fn next_world_token() -> Result<NonZeroU64, PhysicsError> {
    static NEXT_WORLD: AtomicU64 = AtomicU64::new(0);
    issue_token(&NEXT_WORLD)
}

fn issue_token(counter: &AtomicU64) -> Result<NonZeroU64, PhysicsError> {
    // The token allocates a unique number and does not publish world data.
    let previous = counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| PhysicsError::WorldIdentityExhausted)?;
    Ok(NonZeroU64::new(previous + 1).expect("checked nonzero increment"))
}

fn next_revision(revision: u32, changed: bool) -> Result<u32, PhysicsError> {
    revision
        .checked_add(u32::from(changed))
        .ok_or(PhysicsError::RevisionExhausted)
}

fn effective_inertia(
    mass: Option<MassProperties2d>,
    shape: Option<Shape2d>,
) -> Result<f64, PhysicsError> {
    match (mass, shape) {
        (Some(mass), Some(shape)) => shape.inertia(mass.mass),
        (Some(mass), None) => Ok(mass.bare_inertia),
        (None, _) => Ok(0.0),
    }
}

#[cfg(test)]
mod tests;
