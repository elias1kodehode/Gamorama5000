use crate::contract::{Counts, Pair, eligible};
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
        } else if expected.binary_search(&pair).is_err() {
            faults.unexpected.add(pair);
        }
    }
    for &pair in expected {
        if keys.binary_search(&pair).is_err() {
            faults.missing.add(pair);
        }
    }
    faults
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
