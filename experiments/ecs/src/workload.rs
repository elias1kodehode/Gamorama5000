use crate::{
    Component, Components, Entity, Force, Gameplay, Health, InverseMass, Kernel, Kind,
    LargePayload, Lifetime, Marker, Position, Radius, Sprite, Velocity, World, position_bits,
};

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
        }
    }

    pub fn phase(self) -> &'static str {
        match self {
            Self::Movement | Self::Integration | Self::Gameplay | Self::Sparse => "steady-state",
            Self::Single => "single-component",
            Self::Structural => "component-insert-remove",
            Self::Random => "point-access",
            Self::Lifecycle => "entity-create-destroy",
            Self::Particles => "simulate-and-recycle",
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
        }
    }
}

impl Config {
    pub fn validate(self) -> Result<(), String> {
        if !(1..=1_000_000).contains(&self.entities) {
            return Err("entity count must be in 1..=1000000".into());
        }
        if !(1..=100).contains(&self.active_percent) || !(1..=100).contains(&self.churn_percent) {
            return Err("active and churn percentages must be in 1..=100".into());
        }
        if self.large_payload && self.family != Family::Structural {
            return Err("large payload belongs to the structural workload".into());
        }
        if self.access != Access::Hit && self.family != Family::Random {
            return Err("access modes belong to the random workload".into());
        }
        Ok(())
    }

    pub(crate) fn churn(self) -> usize {
        (self.entities * self.churn_percent).div_ceil(100)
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
            Family::Sparse => Work {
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
        }
    }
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
}

impl<W: World> Scenario<W> {
    pub fn new(config: Config) -> Result<Self, String> {
        config.validate()?;
        let mut world = W::default();
        let mut handles = Vec::with_capacity(config.entities);
        let deferred = match config.family {
            Family::Movement
            | Family::Integration
            | Family::Gameplay
            | Family::Sparse
            | Family::Particles => Kind::Velocity,
            _ => Kind::Position,
        };
        for logical in 0..config.entities {
            let mut row = initial_row(config, logical);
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
                if let Some(value) = initial_row(config, logical).get(deferred) {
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
            indices = (0..config.entities)
                .map(|_| access_rng.index(pool))
                .collect();
        }

        let scratch = if matches!(config.family, Family::Particles | Family::Lifecycle) {
            config.churn()
        } else {
            0
        };
        Ok(Self {
            config,
            world,
            handles,
            indices,
            stale,
            removed: Vec::with_capacity(scratch),
            replacements: Vec::with_capacity(scratch),
            replacement_row: if config.family == Family::Particles {
                initial_row(config, 0)
            } else {
                Components::default()
            },
        })
    }

    pub fn world(&self) -> &W {
        &self.world
    }

    /// Executes one sample, with the population and component presence restored
    /// for churn workloads. The world retains its evolved simulation values.
    pub fn step(&mut self) -> Result<Work, String> {
        self.removed.clear();
        let kernel = match self.config.family {
            Family::Movement | Family::Sparse => Kernel::Movement,
            Family::Integration => Kernel::Integration,
            Family::Gameplay => Kernel::Gameplay,
            Family::Particles => Kernel::Particle,
            Family::Single => Kernel::PositionChecksum,
            Family::Structural => return self.change_components(),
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
        let mut work = Work {
            lookups: self.indices.len(),
            ..Work::default()
        };
        for &index in &self.indices {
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
        Family::Gameplay => {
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
        Family::Structural if config.large_payload => {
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
