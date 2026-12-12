//! Tick-local accounting for causally dependent impact solves.

use std::mem::size_of;

use super::{CcdStats, MAX_BODIES, reserve};
use crate::physics::PhysicsError;

/// The scalable policy still has one finite global chronological envelope.
pub(super) const MAX_BATCHES: usize = 256;

#[derive(Clone, Copy, Default)]
struct Member {
    parent: u32,
    size: u32,
    /// Length of the longest chain ending at this body's last solve.
    depth: u8,
    /// Longest incoming chain in this batch's component.
    incoming: u8,
    charged: bool,
}

#[derive(Default)]
pub(super) struct ImpactGroups {
    members: Vec<Member>,
}

impl ImpactGroups {
    pub fn reset(&mut self, bodies: usize) -> Result<(), PhysicsError> {
        self.members.clear();
        reserve(
            &mut self.members,
            bodies,
            MAX_BODIES,
            "CCD impact group storage",
        )?;
        self.members.resize(bodies, Member::default());
        Ok(())
    }

    pub fn admit(&mut self, row: usize) {
        let member = &mut self.members[row];
        *member = Member {
            parent: row as u32,
            size: 1,
            depth: member.depth,
            incoming: member.depth,
            charged: false,
        };
    }

    fn root(&mut self, mut row: usize) -> usize {
        // Union by size bounds the height even before path halving.
        while self.members[row].parent as usize != row {
            let parent = self.members[row].parent as usize;
            self.members[row].parent = self.members[parent].parent;
            row = self.members[row].parent as usize;
        }
        row
    }

    pub fn link(&mut self, a: usize, b: usize, stats: &mut CcdStats) {
        let (mut a, mut b) = (self.root(a), self.root(b));
        if a == b {
            return;
        }
        if (self.members[a].size, std::cmp::Reverse(a))
            < (self.members[b].size, std::cmp::Reverse(b))
        {
            std::mem::swap(&mut a, &mut b);
        }
        let other = self.members[b];
        let root = &mut self.members[a];
        root.incoming = root.incoming.max(other.incoming);
        root.size += other.size;
        self.members[b].parent = a as u32;
        stats.causal_unions += 1;
    }

    pub fn charge(
        &mut self,
        row: usize,
        maximum: u8,
        stats: &mut CcdStats,
    ) -> Result<(), PhysicsError> {
        let root = self.root(row);
        let group = &mut self.members[root];
        let depth = group.incoming + 1;
        if depth > maximum {
            return Err(PhysicsError::SimulationLimit("CCD causal path advances"));
        }
        if !group.charged {
            group.charged = true;
            stats.causal_groups += 1;
            stats.peak_group_advances = stats.peak_group_advances.max(usize::from(depth));
            stats.largest_causal_group = stats.largest_causal_group.max(group.size as usize);
        }
        self.members[row].depth = depth;
        Ok(())
    }

    pub fn reserved_bytes(&self) -> usize {
        self.members.capacity() * size_of::<Member>()
    }
}

#[cfg(test)]
mod tests {
    use super::super::CcdAdvancement2d;
    use super::*;

    #[test]
    fn chronological_and_legacy_limits_have_distinct_failures() {
        assert!(CcdAdvancement2d::CausalGroups.check_next(255, 1).is_ok());
        assert!(matches!(
            CcdAdvancement2d::CausalGroups.check_next(256, 1),
            Err(PhysicsError::SimulationLimit("CCD chronological batches"))
        ));
        assert!(CcdAdvancement2d::Global.check_next(15, 16).is_ok());
        assert!(matches!(
            CcdAdvancement2d::Global.check_next(16, 16),
            Err(PhysicsError::SimulationLimit("CCD impact advances"))
        ));
    }

    #[test]
    fn joining_and_splitting_propagates_depth_without_charging_parallel_history_twice() {
        let mut groups = ImpactGroups::default();
        let mut stats = CcdStats::default();
        groups.reset(3).unwrap();
        for row in 0..2 {
            groups.admit(row);
            groups.charge(row, 2, &mut stats).unwrap();
        }
        groups.admit(0);
        groups.admit(1);
        groups.link(0, 1, &mut stats);
        groups.charge(0, 2, &mut stats).unwrap();
        groups.charge(1, 2, &mut stats).unwrap();
        assert_eq!(stats.causal_groups, 3);
        assert_eq!(stats.largest_causal_group, 2);
        assert_eq!(stats.peak_group_advances, 2);

        groups.admit(1);
        groups.admit(2);
        groups.link(1, 2, &mut stats);
        assert!(matches!(
            groups.charge(2, 2, &mut stats),
            Err(PhysicsError::SimulationLimit("CCD causal path advances"))
        ));
    }
}
