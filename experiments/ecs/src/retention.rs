use std::collections::{BTreeSet, HashMap};
use std::io::{self, Write};

use gamorama5000_ecs_experiment::{
    Component, Components, EditError, Entity, Force, Health, Kind, LargePayload, Marker, Memory,
    Position, Query, ReferenceWorld, Velocity, World,
};

pub const MAX_POPULATION: usize = 100_000;
const SIGNATURE_ROUNDS: usize = 5;
const RECYCLE_ROUNDS: usize = 4;
const ANCHOR: u8 = 1 << 5;

const OPTIONAL: [Kind; 5] = [
    Kind::Velocity,
    Kind::Force,
    Kind::Health,
    Kind::Marker,
    Kind::LargePayload,
];

#[derive(Debug)]
struct Checkpoint {
    phase: &'static str,
    populated_signatures: usize,
    encountered_signatures: usize,
    added: usize,
    removed: usize,
    spawned: usize,
    despawned: usize,
    memory: Memory,
}

#[derive(Debug)]
pub struct Report {
    implementation: &'static str,
    peak: usize,
    seed: u64,
    churn_percent: usize,
    machine_control: String,
    checkpoints: Vec<Checkpoint>,
}

struct Row {
    handles: (Entity, Entity),
    components: Components,
    signature: u8,
}

struct Diagnostic<W> {
    world: W,
    reference: ReferenceWorld,
    rows: Vec<Row>,
    encountered: BTreeSet<u8>,
    checkpoints: Vec<Checkpoint>,
    seed: u64,
    added: usize,
    removed: usize,
    spawned: usize,
    despawned: usize,
}

pub fn measure<W: World>(
    peak: usize,
    seed: u64,
    churn_percent: usize,
    machine_control: String,
) -> Result<Report, String> {
    if !(1..=MAX_POPULATION).contains(&peak) || !(1..=100).contains(&churn_percent) {
        return Err(format!(
            "retention requires 1..={MAX_POPULATION} entities and 1..=100 churn percent"
        ));
    }
    let mut diagnostic = Diagnostic {
        world: W::default(),
        reference: ReferenceWorld::default(),
        rows: Vec::with_capacity(peak),
        encountered: BTreeSet::new(),
        checkpoints: Vec::with_capacity(6),
        seed,
        added: 0,
        removed: 0,
        spawned: 0,
        despawned: 0,
    };
    diagnostic.grow_to((peak / 4).max(1))?;
    diagnostic.checkpoint("initial")?;
    diagnostic.grow_to(peak)?;
    diagnostic.checkpoint("growth")?;
    for round in 0..SIGNATURE_ROUNDS {
        diagnostic.transition(round)?;
    }
    diagnostic.checkpoint("structural")?;
    let recycle_count = (peak * churn_percent).div_ceil(100);
    for round in 0..RECYCLE_ROUNDS {
        for offset in 0..recycle_count {
            let logical = (diagnostic.phase_offset(round) + offset) % peak;
            let (actual, expected) = diagnostic.rows[logical].handles;
            diagnostic.retire((actual, expected))?;
            let components = diagnostic.rows[logical].components;
            diagnostic.rows[logical].handles = diagnostic.spawn(components)?;
            if !rejects_stale(&mut diagnostic.world, actual)
                || !rejects_stale(&mut diagnostic.reference, expected)
            {
                return Err("retention accepted a stale handle after replacement".into());
            }
        }
    }
    diagnostic.checkpoint("churn")?;
    let floor = (peak / 8).max(1);
    while diagnostic.rows.len() > floor {
        let row = diagnostic.rows.pop().expect("contraction keeps a live row");
        diagnostic.retire(row.handles)?;
    }
    diagnostic.checkpoint("contraction")?;
    diagnostic.transition(0)?;
    diagnostic.checkpoint("final")?;
    Ok(Report {
        implementation: W::NAME,
        peak,
        seed,
        churn_percent,
        machine_control,
        checkpoints: diagnostic.checkpoints,
    })
}

impl<W: World> Diagnostic<W> {
    fn phase_offset(&self, round: usize) -> usize {
        (self.seed.wrapping_add(round as u64 * 137) % self.rows.len() as u64) as usize
    }

    fn grow_to(&mut self, size: usize) -> Result<(), String> {
        while self.rows.len() < size {
            let index = self.rows.len() as u32;
            let components = Components {
                position: Some(Position([index as f32, (self.seed % 1024) as f32])),
                ..Components::default()
            };
            let handles = self.spawn(components)?;
            self.rows.push(Row {
                handles,
                components,
                signature: ANCHOR,
            });
            self.encountered.insert(ANCHOR);
        }
        Ok(())
    }

    fn spawn(&mut self, components: Components) -> Result<(Entity, Entity), String> {
        let handles = self
            .world
            .spawn(components)
            .zip(self.reference.spawn(components));
        self.spawned += 1;
        handles.ok_or_else(|| "retention spawn failed".into())
    }

    fn retire(&mut self, (actual, expected): (Entity, Entity)) -> Result<(), String> {
        if !retire(&mut self.world, actual) || !retire(&mut self.reference, expected) {
            return Err("retention despawn or stale-handle check failed".into());
        }
        self.despawned += 1;
        Ok(())
    }

    fn transition(&mut self, round: usize) -> Result<(), String> {
        let offset = self.phase_offset(round);
        for (logical, row) in self.rows.iter_mut().enumerate() {
            // Widen the available combinations from 2 to 32 across the five rounds.
            let mask = (1 << (round + 1)) - 1;
            let target = ANCHOR | (((logical * 13 + offset) & mask) as u8);
            let value = (logical as u64).wrapping_add(self.seed);
            let values = [
                Component::Velocity(Velocity([1.0, -1.0])),
                Component::Force(Force([2.0, 1.0])),
                Component::Health(Health((value % 100) as u32)),
                Component::Marker(Marker),
                Component::LargePayload(LargePayload([value; 16])),
            ];
            for (index, component) in values.into_iter().enumerate() {
                let bit = 1 << index;
                if (row.signature ^ target) & bit == 0 {
                    continue;
                }
                let kind = OPTIONAL[index];
                if target & bit != 0 {
                    if self.world.insert(row.handles.0, component) != Ok(None)
                        || self.reference.insert(row.handles.1, component) != Ok(None)
                    {
                        return Err(format!("retention add {kind:?} for logical row {logical}"));
                    }
                    row.components.insert(component);
                    self.added += 1;
                } else {
                    let previous = row.components.remove(kind);
                    if previous.is_none()
                        || self.world.remove(row.handles.0, kind) != Ok(previous)
                        || self.reference.remove(row.handles.1, kind) != Ok(previous)
                    {
                        return Err(format!(
                            "retention remove {kind:?} for logical row {logical}"
                        ));
                    }
                    self.removed += 1;
                }
                row.signature ^= bit;
                self.encountered.insert(row.signature);
            }
        }
        Ok(())
    }

    fn checkpoint(&mut self, phase: &'static str) -> Result<(), String> {
        check_world(&self.world, &self.rows, |row| row.handles.0)
            .and_then(|()| check_world(&self.reference, &self.rows, |row| row.handles.1))
            .map_err(|detail| format!("retention checkpoint {phase}: {detail}"))?;
        let populated: BTreeSet<_> = self.rows.iter().map(|row| row.signature).collect();
        self.checkpoints.push(Checkpoint {
            phase,
            populated_signatures: populated.len(),
            encountered_signatures: self.encountered.len(),
            added: self.added,
            removed: self.removed,
            spawned: self.spawned,
            despawned: self.despawned,
            memory: self.world.memory(),
        });
        Ok(())
    }
}

fn retire(world: &mut impl World, handle: Entity) -> bool {
    world.despawn(handle) && rejects_stale(world, handle)
}

fn rejects_stale(world: &mut impl World, handle: Entity) -> bool {
    !world.is_alive(handle)
        && world.get(handle, Kind::Position).is_none()
        && world.insert(handle, Component::Marker(Marker)) == Err(EditError::InvalidEntity)
        && world.remove(handle, Kind::Position) == Err(EditError::InvalidEntity)
        && !world.despawn(handle)
}

fn check_world(
    world: &impl World,
    rows: &[Row],
    handle_for: impl Fn(&Row) -> Entity,
) -> Result<(), String> {
    let mut reverse = HashMap::with_capacity(rows.len());
    for (logical, row) in rows.iter().enumerate() {
        let handle = handle_for(row);
        if !world.is_alive(handle) || reverse.insert(handle, logical).is_some() {
            return Err(format!("invalid or duplicate live logical row {logical}"));
        }
        for kind in Kind::ALL {
            if world.get(handle, kind) != row.components.get(kind) {
                return Err(format!("wrong {kind:?} for logical row {logical}"));
            }
        }
    }
    let mut matches = vec![false; rows.len()];
    let queries = [
        Query::All,
        Query::Movement,
        Query::Integration,
        Query::Gameplay,
        Query::Particle,
    ];
    for query in queries.into_iter().chain(Kind::ALL.map(Query::Single)) {
        matches.fill(false);
        let mut invalid = false;
        world.for_each_match(query, |handle| match reverse.get(&handle) {
            Some(&logical) if !matches[logical] => matches[logical] = true,
            _ => invalid = true,
        });
        if invalid
            || rows
                .iter()
                .zip(&matches)
                .any(|(row, &actual)| query.matches(&row.components) != actual)
        {
            return Err(format!("wrong {query:?} membership"));
        }
    }
    let memory = world.memory();
    let payload: usize = rows.iter().map(|row| row.components.payload_bytes()).sum();
    if memory.live_entities != rows.len() || memory.live_payload != payload {
        return Err("memory live-entity or live-payload count differs from logical rows".into());
    }
    Ok(())
}

impl Report {
    pub fn write_summary(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "Protocol 2 retention diagnostic for {} (peak {}, seed {}, churn {}%, {})",
            self.implementation, self.peak, self.seed, self.churn_percent, self.machine_control
        )?;
        writeln!(
            out,
            "All six untimed checkpoints passed state, membership and live-memory checks."
        )?;
        writeln!(
            out,
            "{:<12} {:>9} {:>9} {:>11} {:>12} {:>12} {:>12}",
            "phase", "live", "populated", "encountered", "payload B", "reserved B", "unused B"
        )?;
        for row in &self.checkpoints {
            let memory = row.memory;
            writeln!(
                out,
                "{:<12} {:>9} {:>9} {:>11} {:>12} {:>12} {:>12}",
                row.phase,
                memory.live_entities,
                row.populated_signatures,
                row.encountered_signatures,
                memory.live_payload,
                memory.reserved(),
                unused(memory)
            )?;
        }
        Ok(())
    }

    pub fn write_csv(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "protocol,implementation,family,measurement_mode,machine_control,peak_entities,seed,churn_percent,checkpoint,verification,populated_signatures,encountered_signatures,added,removed,spawned,despawned,live_entities,live_payload,reserved,reserved_unused,entity_metadata,sparse_indices,dense_indices,archetype_metadata,component_capacity,free_list,auxiliary"
        )?;
        for row in &self.checkpoints {
            let m = row.memory;
            writeln!(
                out,
                "2,{},retention,untimed,{},{},{},{},{},checkpoint,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                self.implementation,
                self.machine_control,
                self.peak,
                self.seed,
                self.churn_percent,
                row.phase,
                row.populated_signatures,
                row.encountered_signatures,
                row.added,
                row.removed,
                row.spawned,
                row.despawned,
                m.live_entities,
                m.live_payload,
                m.reserved(),
                unused(m),
                m.entity_metadata,
                m.sparse_indices,
                m.dense_indices,
                m.archetype_metadata,
                m.component_capacity,
                m.free_list,
                m.auxiliary
            )?;
        }
        Ok(())
    }
}

fn unused(memory: Memory) -> String {
    memory
        .reserved_unused
        .map_or_else(|| "unavailable".into(), |bytes| bytes.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gamorama5000_ecs_experiment::{ArchetypeWorld, SparseSetWorld};

    #[test]
    fn verifies_growth_churn_and_contraction_across_stores() {
        let expected = measure::<ReferenceWorld>(128, 21, 40, "test".into()).unwrap();
        for report in [
            measure::<SparseSetWorld>(128, 21, 40, "test".into()).unwrap(),
            measure::<ArchetypeWorld>(128, 21, 40, "test".into()).unwrap(),
        ] {
            assert_eq!(report.checkpoints.len(), 6);
            for (actual, expected) in report.checkpoints.iter().zip(&expected.checkpoints) {
                assert_eq!(actual.phase, expected.phase);
                assert_eq!(actual.added, expected.added);
                assert_eq!(actual.removed, expected.removed);
                assert_eq!(actual.spawned, expected.spawned);
                assert_eq!(actual.despawned, expected.despawned);
                assert_eq!(actual.memory.live_payload, expected.memory.live_payload);
            }
            assert_eq!(report.checkpoints[0].memory.live_entities, 32);
            assert_eq!(report.checkpoints[1].memory.live_entities, 128);
            assert_eq!(report.checkpoints[2].populated_signatures, 32);
            assert_eq!(report.checkpoints[3].despawned, 208);
            assert_eq!(report.checkpoints[5].memory.live_entities, 16);
            assert!(
                report.checkpoints[5].populated_signatures
                    < report.checkpoints[5].encountered_signatures
            );
            let mut csv = Vec::new();
            report.write_csv(&mut csv).unwrap();
            assert!(
                String::from_utf8(csv)
                    .unwrap()
                    .lines()
                    .all(|line| line.split(',').count() == 27)
            );
        }
    }

    #[test]
    fn bounds_population_and_supports_a_single_row() {
        assert!(measure::<ReferenceWorld>(0, 0, 1, "test".into()).is_err());
        assert!(measure::<ReferenceWorld>(MAX_POPULATION + 1, 0, 1, "test".into()).is_err());
        assert!(measure::<ReferenceWorld>(1, 0, 0, "test".into()).is_err());
        assert!(measure::<ArchetypeWorld>(1, u64::MAX, 100, "test".into()).is_ok());
    }
}
