//! A reusable predictive tree independent of the current-pose detector.

use super::{
    MAX_COLLIDERS, reserve_bounded,
    tree::{BulkLeaf, Tree},
};
use crate::physics::{PhysicsError, geometry::Aabb, storage::LocalId};
use std::mem::size_of;

#[derive(Default)]
pub(in crate::physics) struct SweptTree {
    tree: Tree,
    order: Vec<BulkLeaf>,
}

impl SweptTree {
    pub(in crate::physics) fn rebuild(
        &mut self,
        leaves: impl Iterator<Item = (LocalId, Aabb)>,
        count: usize,
    ) -> Result<(), PhysicsError> {
        self.tree.reset_bulk();
        self.order.clear();
        if count == 0 {
            return Ok(());
        }
        reserve_bounded(&mut self.order, count, MAX_COLLIDERS, "swept tree leaves")?;
        self.tree.reserve_bulk(count)?;
        for (id, aabb) in leaves {
            self.order.push(self.tree.add_bulk_leaf(id, aabb)?);
        }
        self.tree.finish_bulk(&mut self.order);
        Ok(())
    }

    pub(in crate::physics) fn search(
        &self,
        bounds: Aabb,
        budget: usize,
        leaf: impl FnMut(LocalId) -> Result<(), PhysicsError>,
    ) -> Result<usize, PhysicsError> {
        let low = bounds.min();
        let high = bounds.max();
        self.tree
            .search(
                budget,
                |min, max| low.x <= max.x && min.x <= high.x && low.y <= max.y && min.y <= high.y,
                leaf,
            )
            .map_err(|error| match error {
                PhysicsError::QueryLimit(_) => PhysicsError::SimulationLimit("CCD tree traversal"),
                error => error,
            })
    }

    pub(in crate::physics) fn reserved_bytes(&self) -> usize {
        self.tree.reserved_bytes() + self.order.capacity() * size_of::<BulkLeaf>()
    }
}
