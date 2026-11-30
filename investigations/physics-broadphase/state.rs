use std::mem::size_of;

use crate::contract::{BodyId, Change, ColliderId, Error, MAX_LIVE, Policy, Proxy};
use crate::shapes::Shape;

struct Slot {
    generation: u32,
    proxy: Option<Proxy>,
}

#[derive(Default)]
pub struct State {
    slots: Vec<Slot>,
    free: Vec<u32>,
    live: usize,
}

impl State {
    fn next_id(&self) -> Result<ColliderId, Error> {
        if let Some(&slot) = self.free.last() {
            Ok(ColliderId {
                slot,
                generation: self.slots[slot as usize].generation,
            })
        } else if self.slots.len() == MAX_LIVE {
            Err(Error::Limit("authoritative slots"))
        } else {
            Ok(ColliderId {
                slot: self.slots.len() as u32,
                generation: 1,
            })
        }
    }

    pub fn spawn(&mut self, body: BodyId, policy: Policy, shape: Shape) -> Result<Proxy, Error> {
        let proxy = Proxy::new(self.next_id()?, body, policy, shape);
        self.apply(Change::Insert(proxy))?;
        Ok(proxy)
    }

    pub fn from_initial(initial: &[Proxy]) -> Result<Self, Error> {
        let mut state = Self::default();
        for &proxy in initial {
            state.apply(Change::Insert(proxy))?;
        }
        Ok(state)
    }

    pub fn apply(&mut self, change: Change) -> Result<(), Error> {
        match change {
            Change::Insert(proxy) => {
                if proxy.id != self.next_id()? {
                    return Err(Error::UnexpectedInsert(proxy.id));
                }
                if let Some(slot) = self.free.pop() {
                    self.slots[slot as usize].proxy = Some(proxy);
                } else {
                    self.slots.push(Slot {
                        generation: 1,
                        proxy: Some(proxy),
                    });
                }
                self.live += 1;
            }
            Change::Remove(id) => {
                let slot = self
                    .slots
                    .get_mut(id.slot as usize)
                    .ok_or(Error::Missing(id))?;
                if slot.generation != id.generation || slot.proxy.is_none() {
                    return Err(Error::Missing(id));
                }
                slot.proxy = None;
                // A slot whose generation overflows is permanently retired.
                if let Some(next) = slot.generation.checked_add(1) {
                    slot.generation = next;
                    self.free.push(id.slot);
                }
                self.live -= 1;
            }
            Change::Bounds(id, bounds) => self.get_mut(id)?.bounds = bounds,
            Change::Policy(id, policy) => self.get_mut(id)?.policy = policy,
        }
        Ok(())
    }

    fn get_mut(&mut self, id: ColliderId) -> Result<&mut Proxy, Error> {
        self.slots
            .get_mut(id.slot as usize)
            .and_then(|slot| slot.proxy.as_mut())
            .filter(|proxy| proxy.id == id)
            .ok_or(Error::Missing(id))
    }

    pub fn get(&self, id: ColliderId) -> Option<Proxy> {
        self.slots
            .get(id.slot as usize)
            .and_then(|slot| slot.proxy)
            .filter(|proxy| proxy.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = Proxy> + '_ {
        self.slots.iter().filter_map(|slot| slot.proxy)
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn reserved_bytes(&self) -> usize {
        self.slots.capacity() * size_of::<Slot>() + self.free.capacity() * size_of::<u32>()
    }

    pub fn digest(&self) -> u64 {
        let mut digest = Digest::new();
        for proxy in self.iter() {
            digest.id(proxy.id);
            digest.write(u64::from(proxy.body.0));
            digest.write(proxy.policy.kind as u64);
            digest.write(u64::from(proxy.policy.category));
            digest.write(u64::from(proxy.policy.mask));
            digest.write(u64::from(proxy.policy.sensor));
            for corner in [proxy.bounds.min(), proxy.bounds.max()] {
                digest.write(corner.x.to_bits());
                digest.write(corner.y.to_bits());
            }
        }
        digest.finish()
    }
}

pub struct Digest(u64);

impl Digest {
    pub fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub fn write(&mut self, word: u64) {
        for byte in word.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }

    pub fn id(&mut self, id: ColliderId) {
        self.write((u64::from(id.slot) << 32) | u64::from(id.generation));
    }

    pub fn finish(self) -> u64 {
        self.0
    }
}
