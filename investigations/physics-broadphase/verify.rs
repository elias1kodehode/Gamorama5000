use crate::contract::{ColliderId, Counts, Deadline, Error, Output, Pair, eligible};
use crate::state::{Digest, State};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Issue {
    pub count: usize,
    pub example: Option<Pair>,
}

impl Issue {
    fn add(&mut self, pair: Pair) {
        self.count += 1;
        self.example.get_or_insert(pair);
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Faults {
    pub missing: Issue,
    pub unexpected: Issue,
    pub duplicate: Issue,
    pub noncanonical: Issue,
    pub invalid: Issue,
    pub ineligible: Issue,
    pub disjoint: Issue,
    pub count_mismatch: bool,
}

impl Faults {
    pub fn clean(&self) -> bool {
        *self == Self::default()
    }
}

/// expected is the sorted canonical oracle output. The original candidate
/// order is inspected first. Sorting a scratch copy cannot hide duplicates.
pub fn compare(state: &State, expected: &[Pair], actual: &[Pair], counts: Counts) -> Faults {
    let (keys, mut faults) = inspect(state, actual, counts);
    compare_keys(expected, &keys, &mut faults);
    faults
}

pub fn inspect(state: &State, actual: &[Pair], counts: Counts) -> (Vec<Pair>, Faults) {
    let mut faults = Faults {
        count_mismatch: counts.accepted != actual.len() || counts.raw < actual.len() as u64,
        ..Faults::default()
    };
    let mut keys = Vec::with_capacity(actual.len());
    for &pair @ Pair(a, b) in actual {
        if a >= b {
            faults.noncanonical.add(pair);
        }
        if let (Some(a), Some(b)) = (state.get(a), state.get(b)) {
            if !eligible(a, b) {
                faults.ineligible.add(pair);
            }
            if !a.bounds.overlaps(b.bounds) {
                faults.disjoint.add(pair);
            }
        } else {
            faults.invalid.add(pair);
        }
        keys.push(Pair::canonical(a, b));
    }
    keys.sort_unstable();
    for (i, &pair) in keys.iter().enumerate() {
        if i > 0 && keys[i - 1] == pair {
            faults.duplicate.add(pair);
        }
    }
    (keys, faults)
}

fn compare_keys(expected: &[Pair], keys: &[Pair], faults: &mut Faults) {
    for (i, &pair) in keys.iter().enumerate() {
        if (i == 0 || keys[i - 1] != pair) && expected.binary_search(&pair).is_err() {
            faults.unexpected.add(pair);
        }
    }
    for &pair in expected {
        if keys.binary_search(&pair).is_err() {
            faults.missing.add(pair);
        }
    }
}

pub const MAX_SAMPLED: usize = 128;
pub const MAX_NEIGHBOR_CHECKS: u64 = 60_000_000;

pub fn select(state: &State, sample_count: usize, seed: u64) -> Vec<ColliderId> {
    // Reserve one hash-ranked representative per populated stratum, then fill
    // from rank order. This samples independently of candidate output.
    let mut strata = [None; 3 * 4 * 3];
    let mut ranks = Vec::with_capacity(state.len());
    for p in state.iter() {
        let lo = p.bounds.min();
        let hi = p.bounds.max();
        let center = (hi + lo) * 0.5;
        let quadrant = usize::from(center.x >= 0.0) + 2 * usize::from(center.y >= 0.0);
        let size = (hi - lo).max_abs();
        let class = if size < 0.1 {
            0
        } else if size > 8.0 {
            2
        } else {
            1
        };
        let index = p.policy.kind as usize * 12 + quadrant * 3 + class;
        let mut hash = seed ^ ((u64::from(p.id.slot) << 32) | u64::from(p.id.generation));
        hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let rank = (hash ^ (hash >> 31), p.id);
        if strata[index].is_none_or(|current| rank < current) {
            strata[index] = Some(rank);
        }
        ranks.push(rank);
    }
    let mut reps: Vec<_> = strata.into_iter().flatten().collect();
    reps.sort_unstable();
    reps.truncate(sample_count);
    if reps.len() < sample_count {
        ranks.sort_unstable();
        let first = reps.len();
        reps.extend(
            ranks
                .into_iter()
                .filter(|rank| !strata.contains(&Some(*rank)))
                .take(sample_count - first),
        );
    }
    let mut ids: Vec<_> = reps.into_iter().map(|(_, id)| id).collect();
    ids.sort_unstable();
    ids
}

pub fn check_neighborhoods(
    state: &State,
    ids: &[ColliderId],
    keys: &[Pair],
    deadline: &Deadline,
) -> Result<(u64, usize, Faults), Error> {
    let mut expected = Output::default();
    let mut comparisons = 0;
    for &id in ids {
        deadline.check()?;
        let a = state.get(id).ok_or(Error::Missing(id))?;
        for b in state.iter().filter(|b| b.id != id) {
            comparisons += 1;
            if eligible(a, b)
                && a.bounds.overlaps(b.bounds)
                && (id < b.id || ids.binary_search(&b.id).is_err())
            {
                expected.push(Pair::canonical(id, b.id))?;
            }
        }
    }
    let mut expected = expected.as_slice().to_vec();
    expected.sort_unstable();
    let observed: Vec<_> = keys
        .iter()
        .copied()
        .filter(|&Pair(a, b)| ids.binary_search(&a).is_ok() || ids.binary_search(&b).is_ok())
        .collect();
    let mut faults = Faults::default();
    compare_keys(&expected, &observed, &mut faults);
    Ok((comparisons, expected.len(), faults))
}

/// Diagnostic only. Call with a sorted complete canonical output.
pub fn pair_digest(pairs: &[Pair]) -> u64 {
    let mut hash = Digest::new();
    for &Pair(a, b) in pairs {
        hash.id(a);
        hash.id(b);
    }
    hash.finish()
}
