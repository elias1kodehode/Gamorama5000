use crate::presentation::{WorldAttachmentStats, WorldRenderIssue as Issue};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const BUDGET: u64 = 128 * 1024 * 1024;

struct Slot<T> {
    size: [u32; 2],
    bytes: u64,
    resource: T,
    last_use: u64,
}

struct Retired<T> {
    slot: Slot<T>,
    done: Arc<AtomicBool>,
}

/// The candidate is local to replace. The additional slot is available
/// only after the previous retirement has been collected.
pub(super) struct Pool<T> {
    active: Option<Slot<T>>,
    retired: Option<Retired<T>>,
    stats: WorldAttachmentStats,
    last_submission: u64,
}

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Self {
            active: None,
            retired: None,
            stats: Default::default(),
            last_submission: 0,
        }
    }
}

impl<T> Pool<T> {
    pub fn matches(&self, size: [u32; 2]) -> bool {
        self.active.as_ref().is_some_and(|slot| slot.size == size)
    }

    pub fn reuse(&mut self) {
        self.stats.reuses = self.stats.reuses.saturating_add(1);
    }

    pub fn active(&self) -> Option<&T> {
        self.active.as_ref().map(|slot| &slot.resource)
    }

    pub fn has_retirement(&self) -> bool {
        self.retired.is_some()
    }

    pub fn note_submitted(&mut self) {
        self.last_submission = self.last_submission.saturating_add(1);
        self.active
            .as_mut()
            .expect("fixed frame has a world target")
            .last_use = self.last_submission;
    }

    pub fn replace(
        &mut self,
        size: [u32; 2],
        device_limit: u32,
        create: impl FnOnce() -> Result<T, Issue>,
        fence: impl FnOnce(Arc<AtomicBool>),
    ) -> Result<(), Issue> {
        if self.retired.is_some() {
            return Err(Issue::RetirementPending);
        }
        let bytes = payload(size, device_limit)?;
        let peak = reserve(self.stats.active_bytes, bytes, self.stats.retired_bytes)?;
        self.stats.peak_reserved_bytes = self.stats.peak_reserved_bytes.max(peak);
        let resource = create()?;
        if self.active.is_some() {
            self.retire(fence);
            self.stats.replacements = self.stats.replacements.saturating_add(1);
        }
        self.active = Some(Slot {
            size,
            bytes,
            resource,
            last_use: 0,
        });
        self.stats.active_bytes = bytes;
        self.stats.allocations = self.stats.allocations.saturating_add(1);
        Ok(())
    }

    pub fn retire(&mut self, fence: impl FnOnce(Arc<AtomicBool>)) {
        if self.retired.is_some() {
            return;
        }
        let Some(slot) = self.active.take() else {
            return;
        };
        self.stats.active_bytes = 0;
        self.stats.retirements = self.stats.retirements.saturating_add(1);
        self.stats.retired_last_use = slot.last_use;
        if slot.last_use == 0 {
            // An allocated target that never reached submit has no GPU use.
            self.stats.completed_last_use = 0;
            self.stats.retirement_completions = self.stats.retirement_completions.saturating_add(1);
            return;
        }
        let done = Arc::new(AtomicBool::new(false));
        self.stats.retired_bytes = slot.bytes;
        self.retired = Some(Retired {
            slot,
            done: Arc::clone(&done),
        });
        fence(done);
    }

    pub fn collect_completed(&mut self) {
        if self
            .retired
            .as_ref()
            .is_some_and(|old| old.done.load(Ordering::Acquire))
        {
            let retired = self
                .retired
                .take()
                .expect("completion belongs to retired slot");
            self.stats.completed_last_use = retired.slot.last_use;
            self.stats.retirement_completions = self.stats.retirement_completions.saturating_add(1);
            self.stats.retired_bytes = 0;
        }
    }

    pub fn reject(&mut self) {
        self.stats.allocation_rejections = self.stats.allocation_rejections.saturating_add(1);
    }

    pub fn skip(&mut self) {
        self.stats.skipped = self.stats.skipped.saturating_add(1);
    }
    pub fn stats(&self) -> WorldAttachmentStats {
        self.stats
    }
}

fn payload([w, h]: [u32; 2], device_limit: u32) -> Result<u64, Issue> {
    let limit = device_limit.min(4096);
    if !(1..=limit).contains(&w) || !(1..=limit).contains(&h) {
        return Err(Issue::DeviceDimensions);
    }
    u64::from(w)
        .checked_mul(u64::from(h))
        .and_then(|a| a.checked_mul(4))
        .ok_or(Issue::PayloadBudget)
}

fn reserve(active: u64, candidate: u64, retired: u64) -> Result<u64, Issue> {
    active
        .checked_add(candidate)
        .and_then(|n| n.checked_add(retired))
        .filter(|&n| n <= BUDGET)
        .ok_or(Issue::PayloadBudget)
}

#[cfg(test)]
mod tests;
