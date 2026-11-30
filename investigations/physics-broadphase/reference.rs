use std::mem::size_of;

use crate::contract::{
    Candidate, Change, ColliderId, Counts, Deadline, Error, MAX_EXAMINATIONS, MAX_LIVE, Memory,
    Output, Pair, Proxy, eligible, unordered_pairs,
};
use crate::state::State;

/// Exhaustive correctness oracle. The supplied slice contains one entry per
/// live slot. Enumeration performs no spatial pruning or deduplication.
pub fn enumerate(
    live: &[Proxy],
    output: &mut Output,
    deadline: &Deadline,
) -> Result<Counts, Error> {
    if unordered_pairs(live.len() as u64).is_none_or(|count| count > MAX_EXAMINATIONS) {
        return Err(Error::Limit("reference examinations"));
    }
    let mut considered = 0;
    let mut ineligible = 0;
    let mut disjoint = 0;
    let mut accepted = 0;
    for (i, &a) in live.iter().enumerate() {
        deadline.check()?;
        for &b in &live[i + 1..] {
            considered += 1;
            if !eligible(a, b) {
                ineligible += 1;
            } else if !a.bounds.overlaps(b.bounds) {
                disjoint += 1;
            } else {
                output.push(Pair::canonical(a.id, b.id))?;
                accepted += 1;
            }
        }
    }
    Ok(Counts {
        raw: accepted as u64,
        accepted,
        considered: Some(considered),
        ineligible: Some(ineligible),
        disjoint: Some(disjoint),
    })
}

/// Straightforward owned live set for reference-only observations. Authoritative
/// operations are separately replayed by State, which owns generations.
pub struct Reference {
    live: Vec<Proxy>,
}

impl Reference {
    fn slot(&self, id: ColliderId) -> Result<usize, usize> {
        self.live
            .binary_search_by_key(&id.slot, |proxy| proxy.id.slot)
    }

    fn index(&self, id: ColliderId) -> Result<usize, Error> {
        self.slot(id)
            .ok()
            .filter(|&i| self.live[i].id == id)
            .ok_or(Error::Missing(id))
    }
}

impl Candidate for Reference {
    type Settings = ();

    fn configured(initial: &[Proxy], (): ()) -> Result<Self, Error> {
        if initial.len() > MAX_LIVE {
            return Err(Error::Limit("reference population"));
        }
        let mut live = initial.to_vec();
        live.sort_unstable_by_key(|proxy| proxy.id);
        if let Some(pair) = live.windows(2).find(|p| p[0].id.slot == p[1].id.slot) {
            return Err(Error::UnexpectedInsert(pair[1].id));
        }
        Ok(Self { live })
    }

    fn apply(&mut self, change: Change) -> Result<(), Error> {
        match change {
            Change::Insert(proxy) => {
                if self.live.len() == MAX_LIVE {
                    return Err(Error::Limit("reference population"));
                }
                let index = self
                    .slot(proxy.id)
                    .err()
                    .ok_or(Error::UnexpectedInsert(proxy.id))?;
                self.live.insert(index, proxy);
            }
            Change::Remove(id) => {
                let i = self.index(id)?;
                self.live.remove(i);
            }
            Change::Bounds(id, bounds) => {
                let i = self.index(id)?;
                self.live[i].bounds = bounds;
            }
            Change::Policy(id, policy) => {
                let i = self.index(id)?;
                self.live[i].policy = policy;
            }
        }
        Ok(())
    }

    fn enumerate(&mut self, output: &mut Output, deadline: &Deadline) -> Result<Counts, Error> {
        enumerate(&self.live, output, deadline)
    }

    fn memory(&self) -> Memory {
        Memory {
            live_proxy_bytes: self.live.len() * size_of::<Proxy>(),
            reserved_proxy_bytes: self.live.capacity() * size_of::<Proxy>(),
            ..Memory::default()
        }
    }

    fn validate(&self, state: &State) -> Result<(), Error> {
        if self.live.iter().copied().eq(state.iter()) {
            Ok(())
        } else {
            Err(Error::Integrity("reference live set"))
        }
    }
}
