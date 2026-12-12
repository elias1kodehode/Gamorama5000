use std::io;

use super::ccd::{GeometryExecutor2d, GeometryExecutorStorage2d};
use super::islands::{SolverIslandBody2d, SolverIslandContact2d};

/// Select execution phases independently. The default runs both on the caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhysicsExecutionConfig2d {
    pub angular_geometry: bool,
    pub velocity_islands: bool,
}

/// One finite, reusable worker set for opt-in geometry and velocity solving.
/// Each phase completes before the next begins. A world never owns a pool.
pub struct PhysicsExecutor2d {
    pool: GeometryExecutor2d,
    config: PhysicsExecutionConfig2d,
}

impl PhysicsExecutor2d {
    /// Create with 1 through 24 workers. One uses the caller.
    pub fn new(workers: usize, config: PhysicsExecutionConfig2d) -> io::Result<Self> {
        Ok(Self {
            pool: GeometryExecutor2d::new(workers)?,
            config,
        })
    }

    pub fn config(&self) -> PhysicsExecutionConfig2d {
        self.config
    }

    /// Changes phase selection without changing the world or recreating threads.
    pub fn set_config(&mut self, config: PhysicsExecutionConfig2d) {
        self.config = config;
    }

    /// Capture optional component identifiers from the last inspected solver stage.
    /// IDs are stage-local. Callers should refresh their view after stepping a world.
    pub fn set_island_inspection(&mut self, enabled: bool) {
        self.pool.islands.inspect = enabled;
        self.pool.islands.records.clear();
        self.pool.islands.contacts.clear();
    }

    pub fn inspected_islands(&self) -> &[SolverIslandBody2d] {
        &self.pool.islands.records
    }

    pub fn inspected_contacts(&self) -> &[SolverIslandContact2d] {
        &self.pool.islands.contacts
    }

    pub fn geometry_storage(&self) -> GeometryExecutorStorage2d {
        self.pool.storage()
    }

    /// Reserved graph vectors and reusable solver job buffers, excluding stacks.
    pub fn solver_reserved_bytes(&self) -> usize {
        self.pool.solver_reserved_bytes()
    }

    pub(in crate::physics) fn active(&mut self) -> ActiveExecution<'_> {
        ActiveExecution {
            pool: &mut self.pool,
            config: self.config,
        }
    }
}

pub(in crate::physics) struct ActiveExecution<'a> {
    pub pool: &'a mut GeometryExecutor2d,
    config: PhysicsExecutionConfig2d,
}

impl<'a> ActiveExecution<'a> {
    pub(in crate::physics) fn geometry_only(pool: &'a mut GeometryExecutor2d) -> Self {
        Self {
            pool,
            config: PhysicsExecutionConfig2d {
                angular_geometry: true,
                velocity_islands: false,
            },
        }
    }

    pub(in crate::physics) fn reborrow(&mut self) -> ActiveExecution<'_> {
        ActiveExecution {
            pool: self.pool,
            config: self.config,
        }
    }

    pub(super) fn geometry(&mut self) -> Option<&mut GeometryExecutor2d> {
        self.config.angular_geometry.then_some(self.pool)
    }

    pub(super) fn solver(&mut self) -> Option<(&mut GeometryExecutor2d, bool)> {
        (self.config.velocity_islands || self.pool.islands.inspect)
            .then_some((self.pool, self.config.velocity_islands))
    }
}
