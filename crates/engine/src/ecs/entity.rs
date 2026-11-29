use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) mod allocator;

pub(super) type WorldToken = NonZeroU64;

/// An opaque runtime identity scoped to its issuing world.
///
/// Copies refer to the same entity. Releasing an entity invalidates all copies
/// even when its slot is reused. Handles have no persistent serialization format.
///
/// ```compile_fail
/// use gamorama5000_engine::ecs::Entity;
///
/// let _ = Entity::from_raw(1, 0, 0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entity {
    world: WorldToken,
    local: LocalEntity,
}

impl Entity {
    pub(super) fn from_local(world: WorldToken, local: LocalEntity) -> Self {
        Self { world, local }
    }

    pub(super) fn local(self) -> LocalEntity {
        self.local
    }

    pub(super) fn in_same_world(self, local: LocalEntity) -> Self {
        Self::from_local(self.world, local)
    }
}

/// Dense table identities can omit the token shared by the entire world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct LocalEntity {
    pub(super) index: u32,
    generation: u32,
}

struct WorldTokens(AtomicU64);

impl WorldTokens {
    const fn after(last_issued: u64) -> Self {
        Self(AtomicU64::new(last_issued))
    }

    fn allocate(&self) -> Option<WorldToken> {
        // The counter only issues unique numbers. It publishes no world data.
        let mut last = self.0.load(Ordering::Relaxed);
        loop {
            let next = NonZeroU64::new(last.checked_add(1)?)?;
            match self.0.compare_exchange_weak(
                last,
                next.get(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(next),
                Err(observed) => last = observed,
            }
        }
    }
}

pub(super) fn next_world_token() -> Option<WorldToken> {
    static TOKENS: WorldTokens = WorldTokens::after(0);
    TOKENS.allocate()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn token_exhaustion_is_permanent() {
        let tokens = WorldTokens::after(u64::MAX - 1);
        assert_eq!(tokens.allocate().unwrap().get(), u64::MAX);
        assert_eq!(tokens.allocate(), None);
        assert_eq!(tokens.allocate(), None);
    }

    #[test]
    fn concurrent_allocations_are_unique() {
        let tokens = WorldTokens::after(0);
        let start = std::sync::Barrier::new(8);
        let allocated = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        (0..128)
                            .map(|_| tokens.allocate().unwrap())
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            threads
                .into_iter()
                .flat_map(|thread| thread.join().unwrap())
                .collect::<HashSet<_>>()
        });
        assert_eq!(allocated.len(), 8 * 128);
        assert_eq!(tokens.allocate().unwrap().get(), 8 * 128 + 1);
    }
}
