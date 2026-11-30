use std::mem::size_of;

use crate::contract::{
    Change, ColliderId, Counts, Error, MAX_LIVE, Memory, Output, Pair, Proxy, eligible,
    reserve_bounded,
};
use crate::state::State;

const EMPTY: usize = usize::MAX;

#[derive(Default)]
pub struct Store {
    pub proxies: Vec<Proxy>,
    slots: Vec<usize>,
}

impl Store {
    pub fn build(initial: &[Proxy]) -> Result<Self, Error> {
        let mut store = Self::default();
        reserve_bounded(
            &mut store.proxies,
            initial.len(),
            MAX_LIVE,
            "candidate proxies",
        )?;
        for &proxy in initial {
            store.insert(proxy)?;
        }
        Ok(store)
    }

    fn insert(&mut self, proxy: Proxy) -> Result<(), Error> {
        let slot = proxy.id.slot as usize;
        if self.slots.get(slot).is_some_and(|&index| index != EMPTY) {
            return Err(Error::UnexpectedInsert(proxy.id));
        }
        let target = self.proxies.len() + 1;
        reserve_bounded(&mut self.proxies, target, MAX_LIVE, "candidate proxies")?;
        if slot >= self.slots.len() {
            reserve_bounded(
                &mut self.slots,
                slot + 1,
                MAX_LIVE,
                "candidate lookup slots",
            )?;
            self.slots.resize(slot + 1, EMPTY);
        }
        self.slots[slot] = self.proxies.len();
        self.proxies.push(proxy);
        Ok(())
    }

    pub(crate) fn index(&self, id: ColliderId) -> Result<usize, Error> {
        self.slots
            .get(id.slot as usize)
            .copied()
            .filter(|&index| self.proxies.get(index).is_some_and(|p| p.id == id))
            .ok_or(Error::Missing(id))
    }

    pub fn apply(&mut self, change: Change) -> Result<bool, Error> {
        match change {
            Change::Insert(proxy) => self.insert(proxy)?,
            Change::Remove(id) => {
                let index = self.index(id)?;
                self.proxies.swap_remove(index);
                self.slots[id.slot as usize] = EMPTY;
                if let Some(proxy) = self.proxies.get(index) {
                    self.slots[proxy.id.slot as usize] = index;
                }
            }
            Change::Bounds(id, bounds) => {
                let index = self.index(id)?;
                let proxy = &mut self.proxies[index];
                let changed = proxy.bounds != bounds;
                proxy.bounds = bounds;
                return Ok(changed);
            }
            Change::Policy(id, policy) => {
                let index = self.index(id)?;
                self.proxies[index].policy = policy;
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn validate(&self, state: &State) -> Result<(), Error> {
        if self.proxies.len() != state.len() {
            return Err(Error::Integrity("live count"));
        }
        for (index, proxy) in self.proxies.iter().enumerate() {
            if self.index(proxy.id) != Ok(index) || state.get(proxy.id).as_ref() != Some(proxy) {
                return Err(Error::Integrity("proxy differs from authority or lookup"));
            }
        }
        for (slot, &index) in self.slots.iter().enumerate() {
            if index != EMPTY
                && self
                    .proxies
                    .get(index)
                    .is_none_or(|p| p.id.slot as usize != slot)
            {
                return Err(Error::Integrity("lookup references wrong proxy"));
            }
        }
        Ok(())
    }

    pub fn memory(&self) -> Memory {
        Memory {
            live_proxy_bytes: size_of_val(self.proxies.as_slice()),
            reserved_proxy_bytes: self.proxies.capacity() * size_of::<Proxy>(),
            index_live_bytes: size_of_val(self.slots.as_slice()),
            index_bytes: self.slots.capacity() * size_of::<usize>(),
            ..Memory::default()
        }
    }
}

pub fn filter(a: Proxy, b: Proxy, output: &mut Output, counts: &mut Counts) -> Result<(), Error> {
    if !eligible(a, b) {
        *counts.ineligible.get_or_insert(0) += 1;
    } else if !a.bounds.overlaps(b.bounds) {
        *counts.disjoint.get_or_insert(0) += 1;
    } else {
        output.push(Pair::canonical(a.id, b.id))?;
        counts.accepted += 1;
    }
    Ok(())
}

pub fn add_raw(counts: &mut Counts, more: u64, label: &'static str) -> Result<(), Error> {
    use crate::contract::MAX_RAW;
    counts.raw = counts
        .raw
        .checked_add(more)
        .filter(|&n| n <= MAX_RAW)
        .ok_or(Error::Limit(label))?;
    Ok(())
}
