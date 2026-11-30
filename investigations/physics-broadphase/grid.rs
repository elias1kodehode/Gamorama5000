use std::mem::size_of;

use crate::contract::{
    Candidate, Change, Counts, Deadline, Error, MAX_LIVE, Memory, Output, Proxy, reserve_bounded,
    unordered_pairs,
};
use crate::shapes::Aabb;
use crate::state::State;
use crate::store::{Store, add_raw, filter};

const MIN_CELL: f64 = 0.001;
const MAX_CELL: f64 = 100_000.0;
const MAX_MEMBERSHIPS: usize = 1_048_576;
const MAX_FALLBACK_SCANS: usize = 8_000_000;

#[derive(Clone, Copy, Debug)]
pub struct GridSettings {
    pub cell: f64,
    pub large: usize,
}

impl Default for GridSettings {
    fn default() -> Self {
        Self {
            cell: 3.0,
            large: 64,
        }
    }
}

impl GridSettings {
    pub fn validate(self) -> Result<(), Error> {
        if !(MIN_CELL..=MAX_CELL).contains(&self.cell) {
            return Err(Error::BadConfig(
                "grid cell must be finite in 0.001..=100000 m",
            ));
        }
        if !(1..=4096).contains(&self.large) {
            return Err(Error::BadConfig(
                "grid membership threshold must be in 1..=4096",
            ));
        }
        Ok(())
    }
}

type Cell = [i32; 2];

fn coordinate(value: f64, cell: f64) -> Result<i32, Error> {
    let index = (value / cell).floor();
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&index) {
        return Err(Error::BadConfig("unrepresentable grid cell coordinate"));
    }
    Ok(index as i32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Coverage {
    low: Cell,
    high: Cell,
    count: u64,
}

impl Coverage {
    fn new(bounds: Aabb, cell: f64) -> Result<Self, Error> {
        let scale = |point: crate::math::Vec2| -> Result<Cell, Error> {
            Ok([coordinate(point.x, cell)?, coordinate(point.y, cell)?])
        };
        let low: Cell = scale(bounds.min())?;
        let high: Cell = scale(bounds.max())?;
        let length = |i: usize| {
            u64::try_from(i64::from(high[i]) - i64::from(low[i]) + 1)
                .map_err(|_| Error::Integrity("inverted grid range"))
        };
        let count = length(0)?
            .checked_mul(length(1)?)
            .ok_or(Error::Limit("grid footprint"))?;
        Ok(Self { low, high, count })
    }

    fn owns(self, other: Self, cell: Cell) -> bool {
        [self.low[0].max(other.low[0]), self.low[1].max(other.low[1])] == cell
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Membership {
    cell: Cell,
    index: u32,
}

pub struct Grid {
    store: Store,
    settings: GridSettings,
    coverage: Vec<Coverage>,
    members: Vec<Membership>,
    outside: Vec<usize>,
    dirty: bool,
    diagnostics: [(&'static str, u64); 15],
}

impl Grid {
    fn rebuild(&mut self, deadline: &Deadline) -> Result<(), Error> {
        let n = self.store.proxies.len();
        reserve_bounded(&mut self.coverage, n, MAX_LIVE, "grid coverage")?;
        self.coverage.clear();
        self.members.clear();
        self.outside.clear();
        let mut avoided = 0_u128;
        let mut max_footprint = 0;
        for (index, proxy) in self.store.proxies.iter().enumerate() {
            if index.is_multiple_of(1024) {
                deadline.check()?;
            }
            let range = Coverage::new(proxy.bounds, self.settings.cell)?;
            self.coverage.push(range);
            if range.count > self.settings.large as u64 {
                let target = self.outside.len() + 1;
                reserve_bounded(
                    &mut self.outside,
                    target,
                    MAX_LIVE,
                    "grid oversized storage",
                )?;
                self.outside.push(index);
                avoided += u128::from(range.count);
                continue;
            }
            max_footprint = max_footprint.max(range.count);
            let target = self.members.len() + range.count as usize;
            reserve_bounded(
                &mut self.members,
                target,
                MAX_MEMBERSHIPS,
                "grid memberships",
            )?;
            for x in range.low[0]..=range.high[0] {
                for y in range.low[1]..=range.high[1] {
                    self.members.push(Membership {
                        cell: [x, y],
                        index: index as u32,
                    });
                }
            }
        }
        self.members.sort_unstable();
        deadline.check()?;
        self.dirty = false;
        self.diagnostics[4].1 = max_footprint;
        self.diagnostics[5].1 = self.outside.len() as u64;
        self.diagnostics[6].1 = u64::try_from(avoided).unwrap_or(u64::MAX);
        self.diagnostics[7].1 = u64::from(avoided > u128::from(u64::MAX));
        self.diagnostics[13].1 += 1;
        Ok(())
    }
}

impl Candidate for Grid {
    type Settings = GridSettings;

    fn configured(initial: &[Proxy], settings: Self::Settings) -> Result<Self, Error> {
        settings.validate()?;
        Ok(Self {
            store: Store::build(initial)?,
            settings,
            coverage: Vec::new(),
            members: Vec::new(),
            outside: Vec::new(),
            dirty: true,
            diagnostics: [
                ("grid_proxies", 0),
                ("grid_cells", 0),
                ("grid_memberships", 0),
                ("grid_max_cell_occupancy", 0),
                ("grid_max_footprint", 0),
                ("grid_oversized", 0),
                ("grid_avoided_memberships", 0),
                ("grid_avoided_saturated", 0),
                ("grid_cell_encounters", 0),
                ("grid_duplicate_encounters", 0),
                ("grid_oversized_examinations", 0),
                ("grid_ineligible", 0),
                ("grid_disjoint", 0),
                ("grid_rebuilds_pass", 0),
                ("grid_accepted", 0),
            ],
        })
    }

    fn apply(&mut self, change: Change) -> Result<(), Error> {
        self.dirty |= self.store.apply(change)?;
        Ok(())
    }

    fn enumerate(&mut self, output: &mut Output, deadline: &Deadline) -> Result<Counts, Error> {
        if self.dirty {
            self.rebuild(deadline)?;
        }
        let live = &self.store.proxies;
        let mut counts = Counts {
            ineligible: Some(0),
            disjoint: Some(0),
            ..Counts::default()
        };
        // Bound the fallback's full probe loop, including branches that skip
        // self and already-owned oversized pairs.
        if live.len() * self.outside.len() > MAX_FALLBACK_SCANS {
            return Err(Error::Limit("grid oversized work"));
        }
        let oversized = self.outside.len() as u64;
        let cross =
            oversized * (live.len() as u64 - oversized) + unordered_pairs(oversized).unwrap();
        add_raw(&mut counts, cross, "grid raw encounters")?;

        let (mut cells, mut occupancy, mut duplicates) = (0, 0, 0);
        for cell in self.members.chunk_by(|a, b| a.cell == b.cell) {
            if cells % 1024 == 0 {
                deadline.check()?;
            }
            cells += 1;
            occupancy = occupancy.max(cell.len());
            add_raw(
                &mut counts,
                unordered_pairs(cell.len() as u64).unwrap(),
                "grid raw encounters",
            )?;
            for (offset, first) in cell.iter().enumerate() {
                let a = first.index as usize;
                for second in &cell[offset + 1..] {
                    let b = second.index as usize;
                    if self.coverage[a].owns(self.coverage[b], first.cell) {
                        filter(live[a], live[b], output, &mut counts)?;
                    } else {
                        duplicates += 1;
                    }
                }
            }
        }

        for &a in &self.outside {
            deadline.check()?;
            for (b, range) in self.coverage.iter().enumerate() {
                if range.count <= self.settings.large as u64 || b > a {
                    filter(live[a], live[b], output, &mut counts)?;
                }
            }
        }
        self.diagnostics[0].1 = live.len() as u64;
        self.diagnostics[1].1 = cells;
        self.diagnostics[2].1 = self.members.len() as u64;
        self.diagnostics[3].1 = occupancy as u64;
        self.diagnostics[8].1 = counts.raw - cross;
        self.diagnostics[9].1 = duplicates;
        self.diagnostics[10].1 = cross;
        self.diagnostics[11].1 = counts.ineligible.unwrap();
        self.diagnostics[12].1 = counts.disjoint.unwrap();
        self.diagnostics[14].1 = counts.accepted as u64;
        Ok(counts)
    }

    fn memory(&self) -> Memory {
        let mut memory = self.store.memory();
        memory.index_live_bytes += size_of_val(self.coverage.as_slice())
            + size_of_val(self.members.as_slice())
            + size_of_val(self.outside.as_slice());
        memory.index_bytes += self.coverage.capacity() * size_of::<Coverage>()
            + self.members.capacity() * size_of::<Membership>()
            + self.outside.capacity() * size_of::<usize>();
        memory
    }

    fn validate(&self, state: &State) -> Result<(), Error> {
        self.store.validate(state)?;
        if self.dirty
            || self.coverage.len() != state.len()
            || self.members.windows(2).any(|w| w[0] >= w[1])
            || self.outside.windows(2).any(|w| w[0] >= w[1])
            || self.outside.last().is_some_and(|&i| i >= state.len())
        {
            return Err(Error::Integrity("grid index shape or order"));
        }
        let mut tally = vec![0_u64; state.len()];
        for &Membership { cell, index } in &self.members {
            let index = index as usize;
            let range = self
                .coverage
                .get(index)
                .ok_or(Error::Integrity("grid member index"))?;
            if (0..2).any(|axis| !(range.low[axis]..=range.high[axis]).contains(&cell[axis])) {
                return Err(Error::Integrity("grid membership outside proxy coverage"));
            }
            tally[index] += 1;
        }
        for (i, proxy) in self.store.proxies.iter().enumerate() {
            let range = Coverage::new(proxy.bounds, self.settings.cell)?;
            let large = range.count > self.settings.large as u64;
            if self.coverage[i] != range
                || self.outside.binary_search(&i).is_ok() != large
                || tally[i] != if large { 0 } else { range.count }
            {
                return Err(Error::Integrity("grid missing or invalid cover"));
            }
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
    fn validation_rejects_an_index_missing_a_required_cell() {
        use crate::contract::{BodyId, BodyKind, Policy};
        use crate::math::Vec2;
        use crate::shapes::{Circle, Shape};
        let mut state = State::default();
        let p = state
            .spawn(
                BodyId(0),
                Policy {
                    kind: BodyKind::Dynamic,
                    category: 1,
                    mask: 1,
                    sensor: false,
                },
                Shape::Circle(Circle::new(Vec2::ZERO, 1.0).unwrap()),
            )
            .unwrap();
        let mut grid = Grid::build(&[p]).unwrap();
        let deadline = Deadline::new(std::time::Duration::from_secs(1));
        grid.enumerate(&mut Output::default(), &deadline).unwrap();
        grid.members.pop().unwrap();
        assert_eq!(
            grid.validate(&state),
            Err(Error::Integrity("grid missing or invalid cover"))
        );
    }

    #[test]
    fn floor_mapping_preserves_signed_and_adjacent_cells() {
        for (value, expected) in [
            (-1.0_f64.next_up(), -2),
            (-1.0, -1),
            ((-1.0_f64).next_up(), -1),
            (1.0_f64.next_down(), 0),
            (1.0, 1),
            (1.0_f64.next_up(), 1),
        ] {
            assert_eq!(coordinate(value, 1.0), Ok(expected));
        }
        assert_eq!(coordinate(-1e6, MIN_CELL), Ok(-1_000_000_000));
        assert_eq!(coordinate(1e6, MAX_CELL), Ok(10));
        assert!(coordinate(f64::INFINITY, 1.0).is_err());
        for cell in [MIN_CELL, MAX_CELL] {
            assert!(GridSettings { cell, large: 1 }.validate().is_ok());
        }
        for cell in [
            MIN_CELL.next_down(),
            MAX_CELL.next_up(),
            f64::NAN,
            f64::INFINITY,
            -1.0,
            0.0,
        ] {
            assert!(GridSettings { cell, large: 1 }.validate().is_err());
        }
        assert!(
            GridSettings {
                cell: 1.0,
                large: 4097
            }
            .validate()
            .is_err()
        );
    }
}
