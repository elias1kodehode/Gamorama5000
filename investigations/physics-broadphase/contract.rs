use std::mem::size_of;
use std::time::{Duration, Instant};

use crate::shapes::{self, Aabb, Shape};
use crate::state::State;

pub const MAX_LIVE: usize = 100_000;
pub const MAX_DENSE: usize = 256;
pub const MAX_TICKS: usize = 120;
pub const MAX_OPERATIONS: usize = 1_000_000;
pub const MAX_PAIRS: usize = 262_144;
pub const MAX_EXPECTED_PAIRS: usize = 1_048_576;
pub const MAX_EXAMINATIONS: u64 = 600_000_000;
pub const MAX_RAW: u64 = 5_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    BadConfig(&'static str),
    Limit(&'static str),
    Geometry(shapes::Error),
    Missing(ColliderId),
    UnexpectedInsert(ColliderId),
    Allocation,
    Deadline,
    Integrity(&'static str),
}

impl From<shapes::Error> for Error {
    fn from(error: shapes::Error) -> Self {
        Self::Geometry(error)
    }
}

pub struct Deadline(Instant);

impl Deadline {
    pub fn new(duration: Duration) -> Self {
        Self(Instant::now() + duration)
    }

    pub fn check(&self) -> Result<(), Error> {
        if Instant::now() >= self.0 {
            Err(Error::Deadline)
        } else {
            Ok(())
        }
    }
}

pub fn unordered_pairs(n: u64) -> Option<u64> {
    if n < 2 {
        return Some(0);
    }
    if n.is_multiple_of(2) {
        (n / 2).checked_mul(n - 1)
    } else {
        n.checked_mul((n - 1) / 2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColliderId {
    pub(crate) slot: u32,
    pub(crate) generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Static,
    Kinematic,
    Dynamic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub kind: BodyKind,
    pub category: u16,
    pub mask: u16,
    pub sensor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proxy {
    pub id: ColliderId,
    pub body: BodyId,
    pub policy: Policy,
    pub bounds: Aabb,
}

impl Proxy {
    pub fn new(id: ColliderId, body: BodyId, policy: Policy, shape: Shape) -> Self {
        Self {
            id,
            body,
            policy,
            bounds: shape.aabb(),
        }
    }
}

pub fn eligible(a: Proxy, b: Proxy) -> bool {
    a.id != b.id
        && a.body != b.body
        && a.policy.category & b.policy.mask != 0
        && b.policy.category & a.policy.mask != 0
        && (a.policy.kind == BodyKind::Dynamic
            || b.policy.kind == BodyKind::Dynamic
            || ((a.policy.sensor || b.policy.sensor)
                && (a.policy.kind == BodyKind::Kinematic || b.policy.kind == BodyKind::Kinematic)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pair(pub ColliderId, pub ColliderId);

impl Pair {
    pub fn canonical(a: ColliderId, b: ColliderId) -> Self {
        Self(a.min(b), a.max(b))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Remove(ColliderId),
    Insert(Proxy),
    Bounds(ColliderId, Aabb),
    Policy(ColliderId, Policy),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub raw: u64,
    pub accepted: usize,
    // Meaningful for exhaustive enumeration. Other candidates can report
    // their own traversal counters in diagnostics.
    pub considered: Option<u64>,
    pub ineligible: Option<u64>,
    pub disjoint: Option<u64>,
}

#[derive(Default)]
pub struct Memory {
    pub live_proxy_bytes: usize,
    pub reserved_proxy_bytes: usize,
    pub index_bytes: usize,
    pub scratch_bytes: usize,
    pub index_live_bytes: usize,
    pub scratch_live_bytes: usize,
}

// The caller owns final output memory and clears it before each enumeration.
// A failed enumeration has no complete output, even if some pairs were written.
#[derive(Default)]
pub struct Output {
    pairs: Vec<Pair>,
}

impl Output {
    pub fn clear(&mut self) {
        self.pairs.clear();
    }

    pub fn as_slice(&self) -> &[Pair] {
        &self.pairs
    }

    pub fn reserved_bytes(&self) -> usize {
        self.pairs.capacity() * size_of::<Pair>()
    }

    pub fn push(&mut self, pair: Pair) -> Result<(), Error> {
        if self.pairs.len() == MAX_PAIRS {
            return Err(Error::Limit("final output pairs"));
        }
        if self.pairs.len() == self.pairs.capacity() {
            let capacity = (self.pairs.capacity() * 2).clamp(8, MAX_PAIRS);
            self.pairs
                .try_reserve_exact(capacity - self.pairs.len())
                .map_err(|_| Error::Allocation)?;
        }
        self.pairs.push(pair);
        Ok(())
    }
}

/// The caller provides checked proxies and authoritative operations. Apply each
/// operation in order, including all index changes needed before final output.
/// Building a fresh instance resets candidate state.
pub trait Candidate: Sized {
    type Settings: Copy + Default;

    #[cfg(test)]
    fn build(initial: &[Proxy]) -> Result<Self, Error> {
        Self::configured(initial, Self::Settings::default())
    }

    fn configured(initial: &[Proxy], settings: Self::Settings) -> Result<Self, Error>;
    fn apply(&mut self, change: Change) -> Result<(), Error>;
    fn enumerate(&mut self, output: &mut Output, deadline: &Deadline) -> Result<Counts, Error>;
    fn memory(&self) -> Memory;
    // Run outside timing, after each enumeration publishes a current index.
    fn validate(&self, state: &State) -> Result<(), Error>;

    fn diagnostics(&self) -> &[(&'static str, u64)] {
        &[]
    }

    // Spatial quality costs belong to research reporting, outside the timers.
    fn quality(&self) -> impl Iterator<Item = (&'static str, f64)> {
        std::iter::empty()
    }
}

pub fn reserve_bounded<T>(
    buffer: &mut Vec<T>,
    len: usize,
    limit: usize,
    label: &'static str,
) -> Result<(), Error> {
    if len > limit {
        return Err(Error::Limit(label));
    }
    if len > buffer.capacity() {
        let target = len.next_power_of_two().max(8).min(limit);
        buffer
            .try_reserve_exact(target - buffer.len())
            .map_err(|_| Error::Allocation)?;
    }
    Ok(())
}
