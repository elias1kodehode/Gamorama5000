use std::cmp::Ordering;
use std::mem::size_of;

use crate::contract::{
    Candidate, Change, Counts, Deadline, Error, MAX_LIVE, MAX_RAW, Memory, Output, Proxy,
    reserve_bounded,
};
use crate::state::State;
use crate::store::{Store, filter};

#[derive(Clone, Copy, Debug, Default)]
pub enum AxisPolicy {
    X,
    Y,
    #[default]
    Adaptive,
}

impl AxisPolicy {
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Adaptive => "adaptive",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SweepSettings {
    pub axis: AxisPolicy,
    pub repair: usize,
}

impl Default for SweepSettings {
    fn default() -> Self {
        Self {
            axis: AxisPolicy::Adaptive,
            repair: 4,
        }
    }
}

impl SweepSettings {
    pub fn validate(self) -> Result<(), Error> {
        if self.repair > 16 {
            return Err(Error::BadConfig(
                "sweep repair must be in 0..=16 swaps per proxy",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Entry {
    min: f64,
    index: usize,
}

pub struct Sweep {
    settings: SweepSettings,
    store: Store,
    order: Vec<Entry>,
    axis: Option<usize>,
    dirty: bool,
    structural: bool,
    diagnostics: [(&'static str, u64); 11],
}

fn adaptive(proxies: &[Proxy], previous: Option<usize>) -> usize {
    if proxies.is_empty() {
        return previous.unwrap_or(0);
    }
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    let mut span = [0.0; 2];
    for proxy in proxies {
        let (min, max) = (proxy.bounds.min(), proxy.bounds.max());
        for i in 0..2 {
            let width = max.component(i) - min.component(i);
            let center = min.component(i) + width * 0.5;
            low[i] = low[i].min(center);
            high[i] = high[i].max(center);
            span[i] += width;
        }
    }
    // The shared n factor cancels when comparing spread / mean interval width.
    let scores = [(high[0] - low[0]) / span[0], (high[1] - low[1]) / span[1]];
    if let Some(axis) = previous {
        let other = 1 - axis;
        if scores[other] > 1.25 * scores[axis] {
            other
        } else {
            axis
        }
    } else {
        usize::from(scores[1] > scores[0])
    }
}

fn order_key(a: &Entry, b: &Entry, proxies: &[Proxy]) -> Ordering {
    // The geometry guarantees finite bounds. Numeric equality also treats
    // the two signed zero encodings as the same endpoint for tie-breaking.
    if a.min == b.min {
        proxies[a.index].id.cmp(&proxies[b.index].id)
    } else {
        a.min.total_cmp(&b.min)
    }
}

impl Sweep {
    fn maintain(&mut self, deadline: &Deadline) -> Result<(), Error> {
        deadline.check()?;
        let proxies = &self.store.proxies;
        let axis = match self.settings.axis {
            AxisPolicy::X => 0,
            AxisPolicy::Y => 1,
            AxisPolicy::Adaptive => adaptive(proxies, self.axis),
        };
        let switched = self.axis.is_some_and(|current| current != axis);
        self.diagnostics[1].1 += u64::from(switched);
        let full = self.structural || switched || self.settings.repair == 0;
        if self.structural {
            self.order.clear();
            reserve_bounded(
                &mut self.order,
                proxies.len(),
                MAX_LIVE,
                "sweep order entries",
            )?;
            self.order
                .extend(proxies.iter().enumerate().map(|(index, proxy)| Entry {
                    index,
                    min: proxy.bounds.min().component(axis),
                }));
        } else {
            for entry in &mut self.order {
                entry.min = proxies[entry.index].bounds.min().component(axis);
            }
        }
        let compare = |a: &Entry, b: &Entry| order_key(a, b, proxies);
        let (mut swaps, mut fallback) = (0, false);
        if !full {
            let limit = proxies.len() * self.settings.repair;
            'repair: for i in 1..self.order.len() {
                let mut j = i;
                while j > 0 && compare(&self.order[j], &self.order[j - 1]).is_lt() {
                    if swaps == limit {
                        fallback = true;
                        break 'repair;
                    }
                    self.order.swap(j, j - 1);
                    swaps += 1;
                    j -= 1;
                }
            }
            self.diagnostics[4].1 += 1;
        }
        if full || fallback {
            self.order.sort_unstable_by(compare);
            self.diagnostics[3].1 += 1;
        }
        self.diagnostics[5].1 = swaps as u64;
        self.diagnostics[6].1 += u64::from(fallback);
        self.axis = Some(axis);
        self.dirty = false;
        self.structural = false;
        deadline.check()
    }
}

impl Candidate for Sweep {
    type Settings = SweepSettings;

    fn configured(initial: &[Proxy], settings: Self::Settings) -> Result<Self, Error> {
        settings.validate()?;
        Ok(Self {
            settings,
            store: Store::build(initial)?,
            order: Vec::new(),
            axis: None,
            dirty: true,
            structural: true,
            diagnostics: [
                ("sweep_axis", 0),
                ("sweep_switches_pass", 0),
                ("sweep_entries", 0),
                ("sweep_full_sorts_pass", 0),
                ("sweep_repairs_pass", 0),
                ("sweep_swaps_tick", 0),
                ("sweep_fallbacks_pass", 0),
                ("sweep_projected_encounters", 0),
                ("sweep_ineligible", 0),
                ("sweep_secondary_rejects", 0),
                ("sweep_accepted", 0),
            ],
        })
    }

    fn apply(&mut self, change: Change) -> Result<(), Error> {
        let changed = self.store.apply(change)?;
        self.dirty |= changed;
        self.structural |= matches!(change, Change::Insert(_) | Change::Remove(_));
        Ok(())
    }

    fn enumerate(&mut self, output: &mut Output, deadline: &Deadline) -> Result<Counts, Error> {
        self.diagnostics[5].1 = 0;
        if self.dirty {
            self.maintain(deadline)?;
        }
        let axis = self.axis.unwrap();
        let proxies = &self.store.proxies;
        let mut counts = Counts {
            ineligible: Some(0),
            disjoint: Some(0),
            ..Counts::default()
        };
        for (i, first) in self.order.iter().enumerate() {
            if i.is_multiple_of(256) {
                deadline.check()?;
            }
            let a = proxies[first.index];
            let upper = a.bounds.max().component(axis);
            for other in &self.order[i + 1..] {
                if other.min > upper {
                    break;
                }
                if counts.raw == MAX_RAW {
                    return Err(Error::Limit("sweep raw encounters"));
                }
                counts.raw += 1;
                filter(a, proxies[other.index], output, &mut counts)?;
            }
        }
        self.diagnostics[0].1 = axis as u64;
        self.diagnostics[2].1 = self.order.len() as u64;
        self.diagnostics[7].1 = counts.raw;
        self.diagnostics[8].1 = counts.ineligible.unwrap();
        self.diagnostics[9].1 = counts.disjoint.unwrap();
        self.diagnostics[10].1 = counts.accepted as u64;
        Ok(counts)
    }

    fn memory(&self) -> Memory {
        let mut memory = self.store.memory();
        memory.index_live_bytes += size_of_val(self.order.as_slice());
        memory.index_bytes += self.order.capacity() * size_of::<Entry>();
        memory
    }

    fn validate(&self, state: &State) -> Result<(), Error> {
        self.store.validate(state)?;
        let axis = self
            .axis
            .ok_or(Error::Integrity("sweep unpublished axis"))?;
        let proxies = &self.store.proxies;
        if self.dirty || self.structural || self.order.len() != proxies.len() {
            return Err(Error::Integrity("sweep index shape"));
        }
        let mut seen = vec![false; proxies.len()];
        for entry in &self.order {
            let proxy = proxies
                .get(entry.index)
                .ok_or(Error::Integrity("sweep index out of range"))?;
            if seen[entry.index] || entry.min != proxy.bounds.min().component(axis) {
                return Err(Error::Integrity("sweep repeated or stale entry"));
            }
            seen[entry.index] = true;
        }
        if self
            .order
            .windows(2)
            .any(|w| !order_key(&w[0], &w[1], proxies).is_lt())
        {
            return Err(Error::Integrity("sweep minimum order"));
        }
        Ok(())
    }

    fn diagnostics(&self) -> &[(&'static str, u64)] {
        &self.diagnostics
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_rejects_an_index_with_a_duplicated_order_entry() {
        use crate::contract::{BodyId, BodyKind, Policy};
        use crate::math::Vec2;
        use crate::shapes::{Circle, Shape};
        let mut state = State::default();
        for i in 0..2 {
            state
                .spawn(
                    BodyId(i),
                    Policy {
                        kind: BodyKind::Dynamic,
                        category: 1,
                        mask: 1,
                        sensor: false,
                    },
                    Shape::Circle(Circle::new(Vec2::new(f64::from(i), 0.0), 1.0).unwrap()),
                )
                .unwrap();
        }
        let mut sweep = Sweep::build(&state.iter().collect::<Vec<_>>()).unwrap();
        let deadline = Deadline::new(std::time::Duration::from_secs(1));
        sweep.enumerate(&mut Output::default(), &deadline).unwrap();
        sweep.order[1] = sweep.order[0];
        assert_eq!(
            sweep.validate(&state),
            Err(Error::Integrity("sweep repeated or stale entry"))
        );
    }
}
