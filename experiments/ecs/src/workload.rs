use crate::{
    Component, Components, Entity, Force, Gameplay, Health, InverseMass, Kernel, Kind,
    LargePayload, Lifetime, Marker, Position, Radius, Sprite, Velocity, World, position_bits,
};

mod advanced;

use advanced::{FragmentationRecipe, change_batch, shuffled_ids};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Movement,
    Integration,
    Gameplay,
    Sparse,
    Particles,
    Structural,
    Random,
    Lifecycle,
    Single,
    Fragmentation,
    StructuralBatch,
    MixedGameplay,
}

impl Family {
    pub const ALL: [Self; 9] = [
        Self::Movement,
        Self::Integration,
        Self::Gameplay,
        Self::Sparse,
        Self::Particles,
        Self::Structural,
        Self::Random,
        Self::Lifecycle,
        Self::Single,
    ];
    pub const V2: [Self; 3] = [
        Self::Fragmentation,
        Self::StructuralBatch,
        Self::MixedGameplay,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Movement => "movement",
            Self::Integration => "integration",
            Self::Gameplay => "gameplay",
            Self::Sparse => "sparse",
            Self::Particles => "particles",
            Self::Structural => "structural",
            Self::Random => "random",
            Self::Lifecycle => "lifecycle",
            Self::Single => "single",
            Self::Fragmentation => "fragmentation",
            Self::StructuralBatch => "structural-batch",
            Self::MixedGameplay => "mixed-gameplay",
        }
    }

    pub fn phase(self) -> &'static str {
        match self {
            Self::Movement
            | Self::Integration
            | Self::Gameplay
            | Self::Sparse
            | Self::Fragmentation => "steady-state",
            Self::Single => "single-component",
            Self::Structural => "component-insert-remove",
            Self::Random => "point-access",
            Self::Lifecycle => "entity-create-destroy",
            Self::Particles => "simulate-and-recycle",
            Self::StructuralBatch => "batched-insert-remove",
            Self::MixedGameplay => "mixed-simulation-step",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Ordered,
    Disordered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Hit,
    Absent,
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub family: Family,
    pub entities: usize,
    pub seed: u64,
    pub layout: Layout,
    pub active_percent: usize,
    pub churn_percent: usize,
    pub access: Access,
    pub large_payload: bool,
    pub signatures: usize,
    pub affected_percent: usize,
    pub trace_lanes: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            family: Family::Movement,
            entities: 1_000,
            seed: 12_345,
            layout: Layout::Ordered,
            active_percent: 5,
            churn_percent: 10,
            access: Access::Hit,
            large_payload: false,
            signatures: 32,
            affected_percent: 10,
            trace_lanes: 1,
        }
    }
}

impl Config {
    pub fn validate(self) -> Result<(), String> {
        if !(1..=1_000_000).contains(&self.entities) {
            return Err("entity count must be in 1..=1000000".into());
        }
        let minimum_active = usize::from(self.family != Family::Fragmentation);
        if !(minimum_active..=100).contains(&self.active_percent) {
            return Err(format!(
                "active percentage must be in {minimum_active}..=100"
            ));
        }
        if !(1..=100).contains(&self.churn_percent) {
            return Err("churn percentage must be in 1..=100".into());
        }
        if self.large_payload
            && !matches!(self.family, Family::Structural | Family::StructuralBatch)
        {
            return Err("large payload belongs to the structural workloads".into());
        }
        if self.access != Access::Hit && self.family != Family::Random {
            return Err("access modes belong to the random workload".into());
        }
        if !(1..=256).contains(&self.signatures) {
            return Err("signature count must be in 1..=256".into());
        }
        if !(1..=100).contains(&self.affected_percent) {
            return Err("affected percentage must be in 1..=100".into());
        }
        if !(1..=64).contains(&self.trace_lanes) || self.entities * self.trace_lanes > 4_000_000 {
            return Err("access traces need 1..=64 lanes and at most 4000000 indices".into());
        }
        if self.trace_lanes != 1 && self.family != Family::Random {
            return Err("rotating trace lanes belong to the random workload".into());
        }
        Ok(())
    }

    pub(crate) fn churn(self) -> usize {
        (self.entities * self.churn_percent).div_ceil(100)
    }

    fn affected(self) -> usize {
        (self.entities * self.affected_percent).div_ceil(100)
    }

    pub(crate) fn variant(self) -> &'static str {
        match self.family {
            Family::Fragmentation | Family::StructuralBatch | Family::MixedGameplay => {
                self.family.name()
            }
            Family::Random if self.trace_lanes > 1 => "rotating-trace",
            _ => "legacy",
        }
    }

    pub(crate) fn check_work(self, work: Work) -> Result<(), String> {
        let n = self.entities;
        let recycle = Work {
            spawned: self.churn(),
            despawned: self.churn(),
            ..Work::default()
        };
        let expected = match self.family {
            Family::Movement | Family::Integration | Family::Single => Work {
                visited: n,
                ..Work::default()
            },
            Family::Gameplay => Work {
                visited: (n / 5) * 2 + (n % 5).min(2),
                ..Work::default()
            },
            Family::Sparse | Family::Fragmentation => Work {
                visited: n * self.active_percent / 100,
                ..Work::default()
            },
            Family::Particles => Work {
                visited: n,
                ..recycle
            },
            Family::Lifecycle => recycle,
            Family::Structural => Work {
                inserted: n,
                removed: n,
                ..Work::default()
            },
            Family::StructuralBatch => Work {
                inserted: self.affected(),
                removed: self.affected(),
                ..Work::default()
            },
            Family::MixedGameplay => {
                let count = self.churn();
                Work {
                    visited: (n / 5) * 2 + (n % 5).min(2),
                    lookups: count,
                    hits: count,
                    inserted: count,
                    removed: count,
                    ..recycle
                }
            }
            Family::Random => {
                let hits = if self.access == Access::Hit { n } else { 0 };
                Work {
                    lookups: n,
                    hits,
                    writes: hits,
                    ..Work::default()
                }
            }
        };
        if (Work {
            checksum: 0,
            ..work
        }) != expected
        {
            return Err(format!("expected work {expected:?}, received {work:?}"));
        }
        Ok(())
    }

    pub fn distribution(self) -> &'static str {
        match self.family {
            Family::Movement => "Position+Velocity on every entity",
            Family::Integration => "Position+Velocity+Force+InverseMass on every entity",
            Family::Gameplay => "Equal cyclic player/enemy/projectile/pickup/scenery roles",
            Family::Sparse => "Position throughout, periodic Velocity at active-percent",
            Family::Particles => "Position+Velocity+Lifetime, short-lived prefix at churn-percent",
            Family::Structural if self.large_payload => {
                "Position+LargePayload throughout, Marker added and removed"
            }
            Family::Structural => "Position throughout, Marker added and removed",
            Family::Random => "Position throughout, selected point-access outcome",
            Family::Lifecycle => "Empty entities, fixed prefix recycled at churn-percent",
            Family::Single => "Position throughout",
            Family::Fragmentation => {
                "Seeded eleven-component signatures, cyclic within interleaved movement and nonmovement populations"
            }
            Family::StructuralBatch if self.large_payload => {
                "Position+LargePayload throughout, Marker added to the selected batch and then removed"
            }
            Family::StructuralBatch => {
                "Position throughout, Marker added to the selected batch and then removed"
            }
            Family::MixedGameplay => {
                "Five gameplay roles, native gameplay updates, rotating point reads, temporary InverseMass and role-preserving recycling"
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkloadDescriptors {
    pub(crate) populated_signatures: Option<usize>,
    pub(crate) matching_signatures: Option<usize>,
    pub(crate) matching_entities: Option<usize>,
    pub(crate) encountered_signatures: Option<usize>,
    pub(crate) trace_indices: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub visited: usize,
    pub lookups: usize,
    pub hits: usize,
    pub writes: usize,
    pub inserted: usize,
    pub removed: usize,
    pub spawned: usize,
    pub despawned: usize,
    pub checksum: u64,
}

impl Work {
    pub fn operations(self) -> usize {
        self.visited
            + self.lookups
            + self.writes
            + self.inserted
            + self.removed
            + self.spawned
            + self.despawned
    }
}

/// One logical entity table and reusable workload scratch space per world.
/// The table's offsets are logical IDs, independent of allocator indices.
pub struct Scenario<W> {
    pub(crate) config: Config,
    pub(crate) world: W,
    pub(crate) handles: Vec<Entity>,
    indices: Vec<usize>,
    pub(crate) stale: Vec<Entity>,
    pub(crate) removed: Vec<Entity>,
    replacements: Vec<Entity>,
    replacement_row: Components,
    mixed_rows: Option<Box<[Components; 5]>>,
    selection_offset: usize,
    descriptors: WorkloadDescriptors,
}

impl<W: World> Scenario<W> {
    pub fn new(config: Config) -> Result<Self, String> {
        config.validate()?;
        let fragmentation =
            (config.family == Family::Fragmentation).then(|| FragmentationRecipe::new(config));
        let prepared_row = |logical| {
            if let Some(recipe) = &fragmentation {
                recipe.row(config, logical)
            } else {
                initial_row(config, logical)
            }
        };
        let mut world = W::default();
        let mut handles = Vec::with_capacity(config.entities);
        let deferred = match config.family {
            Family::Movement
            | Family::Integration
            | Family::Gameplay
            | Family::Sparse
            | Family::Particles
            | Family::Fragmentation
            | Family::MixedGameplay => Kind::Velocity,
            _ => Kind::Position,
        };
        for logical in 0..config.entities {
            let mut row = prepared_row(logical);
            if config.layout == Layout::Disordered {
                row.remove(deferred);
            }
            handles.push(
                world
                    .spawn(row)
                    .ok_or("entity allocation exhausted during setup")?,
            );
        }

        let mut rng = Rng(config.seed ^ 0x2d38_358c_34ea_95c7);
        if config.layout == Layout::Disordered && config.family != Family::Lifecycle {
            let mut order: Vec<_> = (0..config.entities).collect();
            for i in (1..order.len()).rev() {
                order.swap(i, rng.index(i + 1));
            }
            for logical in order {
                if let Some(value) = prepared_row(logical).get(deferred) {
                    world
                        .insert(handles[logical], value)
                        .map_err(|_| "invalid setup entity")?;
                }
            }
            for &entity in handles.iter().step_by(5) {
                if let Some(value) = world
                    .remove(entity, deferred)
                    .map_err(|_| "invalid setup entity")?
                {
                    world
                        .insert(entity, value)
                        .map_err(|_| "invalid setup entity")?;
                }
            }
        }

        let mut stale = Vec::new();
        let mut indices = Vec::new();
        if config.family == Family::Random {
            let mut pool = config.entities;
            if config.access == Access::Stale {
                pool = pool.min(1_024);
                stale.reserve(pool);
                for (i, entity) in handles[..pool].iter_mut().enumerate() {
                    if !world.despawn(*entity) {
                        return Err("could not set up stale handles".into());
                    }
                    stale.push(*entity);
                    *entity = world
                        .spawn(initial_row(config, i))
                        .ok_or("could not replace stale entity")?;
                }
            }
            // Ordinal access sequence is invariant to the physical setup order.
            let mut access_rng = Rng(config.seed ^ 0x7494_9e49_c37a_36d1);
            indices = (0..config.entities * config.trace_lanes)
                .map(|_| access_rng.index(pool))
                .collect();
        } else if config.family == Family::StructuralBatch {
            indices = shuffled_ids(config.entities, config.seed ^ 0x6d18_91e4_1f63_173b);
            indices.truncate(config.affected());
        } else if config.family == Family::MixedGameplay {
            indices = shuffled_ids(config.entities, config.seed ^ 0x21b0_d293_5d28_a14e);
        }

        let recycled_batch = if matches!(config.family, Family::Particles | Family::Lifecycle) {
            config.churn()
        } else {
            0
        };
        let removed_count = if config.family == Family::MixedGameplay {
            config.churn()
        } else {
            recycled_batch
        };
        let mut descriptors = fragmentation
            .as_ref()
            .map_or_else(WorkloadDescriptors::default, |recipe| {
                recipe.descriptors(config.layout)
            });
        if config.family == Family::Random {
            descriptors.trace_indices = Some(indices.len());
        }
        Ok(Self {
            config,
            world,
            handles,
            indices,
            stale,
            removed: Vec::with_capacity(removed_count),
            replacements: Vec::with_capacity(recycled_batch),
            replacement_row: if config.family == Family::Particles {
                initial_row(config, 0)
            } else {
                Components::default()
            },
            mixed_rows: (config.family == Family::MixedGameplay)
                .then(|| Box::new(std::array::from_fn(|role| initial_row(config, role)))),
            selection_offset: 0,
            descriptors,
        })
    }

    pub fn world(&self) -> &W {
        &self.world
    }

    pub(crate) fn descriptors(&self) -> WorkloadDescriptors {
        self.descriptors
    }

    /// Executes one sample, with the population and component presence restored
    /// for churn workloads. The world retains its evolved simulation values.
    pub fn step(&mut self) -> Result<Work, String> {
        self.removed.clear();
        let kernel = match self.config.family {
            Family::Movement | Family::Sparse | Family::Fragmentation => Kernel::Movement,
            Family::Integration => Kernel::Integration,
            Family::Gameplay => Kernel::Gameplay,
            Family::Particles => Kernel::Particle,
            Family::Single => Kernel::PositionChecksum,
            Family::Structural => return self.change_components(),
            Family::StructuralBatch => {
                let mut work = Work::default();
                change_batch(
                    &mut self.world,
                    &self.handles,
                    self.indices.iter().copied(),
                    Component::Marker(Marker),
                    &mut work,
                )?;
                return Ok(work);
            }
            Family::MixedGameplay => return self.mixed_gameplay(),
            Family::Random => return Ok(self.access_components()),
            Family::Lifecycle => {
                self.removed
                    .extend_from_slice(&self.handles[..self.config.churn()]);
                return self.recycle(Work::default());
            }
        };
        let (visited, checksum) = self.world.execute(kernel, &mut self.removed);
        let work = Work {
            visited,
            checksum,
            ..Work::default()
        };
        if self.config.family == Family::Particles {
            self.recycle(work)
        } else {
            Ok(work)
        }
    }

    fn recycle(&mut self, mut work: Work) -> Result<Work, String> {
        let count = self.config.churn();
        if self.removed.len() != count {
            return Err(format!(
                "expected {count} expiring entities, received {}",
                self.removed.len()
            ));
        }
        self.replacements.clear();
        work.despawned = self.world.despawn_batch(&self.removed);
        work.spawned = self
            .world
            .spawn_batch(self.replacement_row, count, &mut self.replacements);
        if work.spawned != count || work.despawned != count || self.replacements.len() != count {
            return Err("recycling failed to restore the requested population".into());
        }
        self.handles[..count].copy_from_slice(&self.replacements);
        Ok(work)
    }

    fn change_components(&mut self) -> Result<Work, String> {
        let mut work = Work::default();
        for &entity in &self.handles {
            if self
                .world
                .insert(entity, Component::Marker(Marker))
                .map_err(|_| "structural insert failed")?
                .is_none()
            {
                work.inserted += 1;
            }
            if self
                .world
                .remove(entity, Kind::Marker)
                .map_err(|_| "structural removal failed")?
                .is_some()
            {
                work.removed += 1;
            }
        }
        Ok(work)
    }

    fn access_components(&mut self) -> Work {
        let indices = if self.config.trace_lanes == 1 {
            self.indices.as_slice()
        } else {
            let start = self.selection_offset;
            let end = start + self.config.entities;
            self.selection_offset = if end == self.indices.len() { 0 } else { end };
            &self.indices[start..end]
        };
        let mut work = Work {
            lookups: indices.len(),
            ..Work::default()
        };
        for &index in indices {
            match self.config.access {
                Access::Hit => {
                    // Native point-update implementations can combine lookup and write.
                    let result = self
                        .world
                        .modify(self.handles[index], Kind::Position, |value| {
                            if let Component::Position(mut position) = value {
                                work.checksum = work.checksum.wrapping_add(position_bits(position));
                                position.0[0] += 0.125;
                                Component::Position(position)
                            } else {
                                value
                            }
                        });
                    work.writes += usize::from(result == Ok(true));
                    work.hits += usize::from(result == Ok(true));
                }
                Access::Absent => {
                    work.hits += usize::from(
                        self.world
                            .get(self.handles[index], Kind::Velocity)
                            .is_some(),
                    );
                }
                Access::Stale => {
                    work.hits +=
                        usize::from(self.world.get(self.stale[index], Kind::Position).is_some());
                }
            }
        }
        work
    }

    fn mixed_gameplay(&mut self) -> Result<Work, String> {
        let count = self.config.churn();
        let population = self.config.entities;
        let first = self.selection_offset;
        self.selection_offset = (first + count) % population;
        let selection = |start| {
            let (before, after) = self.indices.split_at(start);
            after.iter().chain(before).copied().take(count)
        };
        let read_start = first;
        let edit_start = (first + population / 3) % population;
        let recycle_start = (first + population * 2 / 3) % population;
        let (visited, checksum) = self.world.execute(Kernel::Gameplay, &mut self.removed);
        let mut work = Work {
            visited,
            checksum,
            ..Work::default()
        };
        for logical in selection(read_start) {
            work.lookups += 1;
            if let Some(Component::Position(position)) =
                self.world.get(self.handles[logical], Kind::Position)
            {
                work.hits += 1;
                work.checksum = work.checksum.wrapping_add(position_bits(position));
            }
        }
        change_batch(
            &mut self.world,
            &self.handles,
            selection(edit_start),
            Component::InverseMass(InverseMass(1.0)),
            &mut work,
        )?;

        self.removed
            .extend(selection(recycle_start).map(|logical| self.handles[logical]));
        work.despawned = self.world.despawn_batch(&self.removed);
        if work.despawned != count {
            return Err("gameplay could not despawn the requested population".into());
        }
        let templates = self.mixed_rows.as_ref().expect("gameplay replacement rows");
        for logical in selection(recycle_start) {
            self.handles[logical] = self
                .world
                .spawn(templates[logical % templates.len()])
                .ok_or("gameplay could not respawn the requested population")?;
            work.spawned += 1;
        }
        Ok(work)
    }
}

pub(crate) fn initial_row(config: Config, logical: usize) -> Components {
    if config.family == Family::Lifecycle {
        return Components::default();
    }
    let mut rng = Rng(config.seed ^ (logical as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let coordinate = |rng: &mut Rng| (rng.index(1_025) as f32 - 512.0) * 0.125;
    let mut row = Components {
        position: Some(Position([coordinate(&mut rng), coordinate(&mut rng)])),
        ..Components::default()
    };
    let velocity = Velocity([coordinate(&mut rng), coordinate(&mut rng)]);
    match config.family {
        Family::Movement | Family::Integration | Family::Particles => row.velocity = Some(velocity),
        Family::Sparse
            if (logical + 1) * config.active_percent / 100
                > logical * config.active_percent / 100 =>
        {
            row.velocity = Some(velocity);
        }
        Family::Gameplay | Family::MixedGameplay => {
            let role = logical % 5;
            row.velocity = (role < 3).then_some(velocity);
            row.health = (role < 2).then_some(Health(100));
            row.force = (role == 1).then_some(Force([1.0, -0.5]));
            row.lifetime = (role == 2).then_some(Lifetime(16));
            row.gameplay = (role < 2 || role == 3).then_some(Gameplay {
                faction: role as u16,
                score: 0,
            });
            row.radius = (role >= 2).then_some(Radius(1.25));
            row.sprite = (role == 0 || role == 4).then_some(Sprite {
                image: role as u16,
                layer: 1,
            });
            row.marker = (role == 3).then_some(Marker);
        }
        Family::Structural | Family::StructuralBatch if config.large_payload => {
            row.large = Some(LargePayload(std::array::from_fn(|_| rng.next())));
        }
        _ => {}
    }
    if config.family == Family::Integration {
        row.force = Some(Force([coordinate(&mut rng), coordinate(&mut rng)]));
        row.inverse_mass = Some(InverseMass(0.5));
    }
    if config.family == Family::Particles {
        row.lifetime = Some(Lifetime(if logical < config.churn() {
            1
        } else {
            u32::MAX
        }));
    }
    row
}

// SplitMix64 with wrapping arithmetic. Modulo reduction is intentional for
// reproducibility here, with no statistical-uniformity requirement.
pub(crate) struct Rng(pub u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ (bits >> 31)
    }

    pub(crate) fn index(&mut self, upper: usize) -> usize {
        (self.next() % upper as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{ArchetypeWorld, Query, ReferenceWorld, SparseSetWorld, verify};

    #[test]
    fn fragmentation_reports_actual_match_and_signature_counts_in_both_layouts() {
        for (entities, signatures, percent, populated) in [
            (1_000, 256, 1, 256),
            (100, 32, 0, 32),
            (100, 32, 100, 32),
            (5, 256, 50, 5),
            (10, 1, 50, 2),
        ] {
            for layout in [Layout::Ordered, Layout::Disordered] {
                let config = Config {
                    family: Family::Fragmentation,
                    layout,
                    entities,
                    signatures,
                    active_percent: percent,
                    ..Config::default()
                };
                let mut scene = Scenario::<ReferenceWorld>::new(config).unwrap();
                let descriptors = scene.descriptors();
                assert_eq!(descriptors.populated_signatures, Some(populated));
                assert_eq!(
                    descriptors.matching_entities,
                    Some(entities * percent / 100)
                );
                let signature = |entity| {
                    Kind::ALL.iter().fold(0_u16, |mask, &kind| {
                        mask | (u16::from(scene.world.get(entity, kind).is_some()) << kind as u16)
                    })
                };
                let actual: BTreeSet<_> = scene.handles.iter().copied().map(signature).collect();
                let mut matching = BTreeSet::new();
                scene.world.for_each_match(Query::Movement, |entity| {
                    matching.insert(signature(entity));
                });
                assert_eq!(descriptors.populated_signatures, Some(actual.len()));
                assert_eq!(descriptors.matching_signatures, Some(matching.len()));
                let velocity_bit = 1_u16 << Kind::Velocity as u16;
                let mut encountered = actual.clone();
                if layout == Layout::Disordered {
                    encountered.extend(actual.iter().map(|mask| mask & !velocity_bit));
                }
                assert_eq!(descriptors.encountered_signatures, Some(encountered.len()));
                config.check_work(scene.step().unwrap()).unwrap();
            }
        }
    }

    #[test]
    fn structural_batches_restore_values_and_charge_only_the_selected_entities() {
        for large_payload in [false, true] {
            let config = Config {
                family: Family::StructuralBatch,
                entities: 31,
                affected_percent: 13,
                large_payload,
                layout: Layout::Disordered,
                ..Config::default()
            };
            let mut scene = Scenario::<ReferenceWorld>::new(config).unwrap();
            assert_eq!(scene.indices.len(), 5);
            assert_eq!(
                scene.indices.iter().copied().collect::<BTreeSet<_>>().len(),
                5
            );
            assert_eq!(
                scene.indices,
                Scenario::<ReferenceWorld>::new(config).unwrap().indices
            );
            let actual = scene.step().unwrap();
            assert_eq!((actual.inserted, actual.removed), (5, 5));
            config.check_work(actual).unwrap();
            for (logical, &entity) in scene.handles.iter().enumerate() {
                let expected = initial_row(config, logical);
                for kind in Kind::ALL {
                    assert_eq!(scene.world.get(entity, kind), expected.get(kind));
                }
            }
        }
    }

    #[test]
    fn new_workloads_match_the_oracle_in_both_candidates() {
        for layout in [Layout::Ordered, Layout::Disordered] {
            for family in Family::V2 {
                let config = Config {
                    family,
                    layout,
                    entities: 71,
                    active_percent: 23,
                    churn_percent: 60,
                    ..Config::default()
                };
                verify::<SparseSetWorld>(config, 12).unwrap();
                verify::<ArchetypeWorld>(config, 12).unwrap();
            }
        }
        for churn_percent in [1, 100] {
            let config = Config {
                family: Family::MixedGameplay,
                entities: 17,
                churn_percent,
                ..Config::default()
            };
            let mut scene = Scenario::<ReferenceWorld>::new(config).unwrap();
            let original = scene.handles.clone();
            let work = scene.step().unwrap();
            config.check_work(work).unwrap();
            assert_eq!(work.spawned, config.churn());
            assert_eq!(
                original
                    .iter()
                    .filter(|&&id| !scene.world.is_alive(id))
                    .count(),
                config.churn()
            );
            assert_eq!(scene.world.memory().live_entities, config.entities);
        }
    }

    #[test]
    fn rotating_random_trace_keeps_legacy_lane_then_repeats_the_bounded_cycle() {
        for access in [Access::Hit, Access::Absent, Access::Stale] {
            let config = Config {
                family: Family::Random,
                entities: 43,
                access,
                ..Config::default()
            };
            let mut old = Scenario::<ReferenceWorld>::new(config).unwrap();
            let rotated = Config {
                trace_lanes: 3,
                ..config
            };
            let mut new = Scenario::<ReferenceWorld>::new(rotated).unwrap();
            assert_eq!(old.indices, new.indices[..config.entities]);
            assert_ne!(
                old.indices,
                new.indices[config.entities..config.entities * 2]
            );
            assert_eq!(new.descriptors().trace_indices, Some(config.entities * 3));
            assert_eq!(old.step().unwrap(), new.step().unwrap());
            assert_eq!(new.selection_offset, config.entities);
            for offset in [2 * config.entities, 0, config.entities] {
                rotated.check_work(new.step().unwrap()).unwrap();
                assert_eq!(new.selection_offset, offset);
            }
            verify::<SparseSetWorld>(rotated, 6).unwrap();
            verify::<ArchetypeWorld>(rotated, 6).unwrap();
        }
    }

    #[test]
    fn rejects_unbounded_or_invalid_workload_controls() {
        for config in [
            Config {
                family: Family::Fragmentation,
                signatures: 257,
                ..Config::default()
            },
            Config {
                family: Family::StructuralBatch,
                affected_percent: 0,
                ..Config::default()
            },
            Config {
                family: Family::Random,
                trace_lanes: 0,
                ..Config::default()
            },
            Config {
                family: Family::Random,
                entities: 1_000_000,
                trace_lanes: 5,
                ..Config::default()
            },
            Config {
                family: Family::MixedGameplay,
                trace_lanes: 2,
                ..Config::default()
            },
        ] {
            assert!(config.validate().is_err());
        }
    }
}
