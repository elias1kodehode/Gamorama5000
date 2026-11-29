use crate::{
    Component, Components, Entity, Gameplay, Health, Kind, LargePayload, Lifetime, Marker, Radius,
    Sprite, World,
};

use super::{Config, Family, Layout, Rng, Work, WorkloadDescriptors, initial_row};

const SIGNATURE_COUNT: usize = 1 << Kind::ALL.len();
const MOVEMENT: u16 = bit(Kind::Position) | bit(Kind::Velocity);

const fn bit(kind: Kind) -> u16 {
    1 << kind as u16
}

/// Logical signatures and independent movement population for one recipe.
pub(super) struct FragmentationRecipe {
    entities: usize,
    matching_entities: usize,
    matching: Vec<u16>,
    other: Vec<u16>,
}

impl FragmentationRecipe {
    pub(super) fn new(config: Config) -> Self {
        let matching_entities = config.entities * config.active_percent / 100;
        let other_entities = config.entities - matching_entities;
        let requested = config.signatures.min(config.entities);
        let (matching_count, other_count) = match (matching_entities, other_entities) {
            (0, _) => (0, requested),
            (_, 0) => (requested, 0),
            _ => {
                // Both populations need at least one signature. Neither can
                // populate more signatures than it has entities.
                let total = requested.max(2);
                let minimum = total.saturating_sub(other_entities).max(1);
                let maximum = (total - 1).min(matching_entities);
                let matching = (total * matching_entities)
                    .div_ceil(config.entities)
                    .clamp(minimum, maximum);
                (matching, total - matching)
            }
        };
        let (mut matching, mut other): (Vec<_>, Vec<_>) =
            (0..SIGNATURE_COUNT as u16).partition(|mask| mask & MOVEMENT == MOVEMENT);
        let mut rng = Rng(config.seed ^ 0x3194_8bca_12c7_6a4f);
        shuffle(&mut matching, &mut rng);
        shuffle(&mut other, &mut rng);
        matching.truncate(matching_count);
        other.truncate(other_count);
        Self {
            entities: config.entities,
            matching_entities,
            matching,
            other,
        }
    }

    fn signature(&self, logical: usize) -> u16 {
        // Interleave matching rows instead of concentrating them in one prefix.
        let matching_before =
            (logical as u64 * self.matching_entities as u64 / self.entities as u64) as usize;
        let matching_after =
            ((logical as u64 + 1) * self.matching_entities as u64 / self.entities as u64) as usize;
        if matching_before != matching_after {
            self.matching[matching_before % self.matching.len()]
        } else {
            self.other[(logical - matching_before) % self.other.len()]
        }
    }

    pub(super) fn descriptors(&self, layout: Layout) -> WorkloadDescriptors {
        let mut encountered = [false; SIGNATURE_COUNT];
        for &mask in self.matching.iter().chain(&self.other) {
            encountered[usize::from(mask)] = true;
            if layout == Layout::Disordered {
                encountered[usize::from(mask & !bit(Kind::Velocity))] = true;
            }
        }
        WorkloadDescriptors {
            populated_signatures: Some(self.matching.len() + self.other.len()),
            matching_signatures: Some(self.matching.len()),
            matching_entities: Some(self.matching_entities),
            encountered_signatures: Some(encountered.into_iter().filter(|seen| *seen).count()),
            trace_indices: None,
        }
    }

    pub(super) fn row(&self, config: Config, logical: usize) -> Components {
        let mask = self.signature(logical);
        let present = |kind| mask & bit(kind) != 0;
        let mut row = initial_row(
            Config {
                family: Family::Integration,
                ..config
            },
            logical,
        );
        row.position = row.position.filter(|_| present(Kind::Position));
        row.velocity = row.velocity.filter(|_| present(Kind::Velocity));
        row.force = row.force.filter(|_| present(Kind::Force));
        row.inverse_mass = row.inverse_mass.filter(|_| present(Kind::InverseMass));
        row.health = present(Kind::Health).then_some(Health(100));
        row.lifetime = present(Kind::Lifetime).then_some(Lifetime(16));
        row.radius = present(Kind::Radius).then_some(Radius(1.25));
        row.sprite = present(Kind::Sprite).then_some(Sprite {
            image: (logical % 256) as u16,
            layer: 1,
        });
        row.gameplay = present(Kind::Gameplay).then_some(Gameplay {
            faction: (logical % 5) as u16,
            score: 0,
        });
        row.marker = present(Kind::Marker).then_some(Marker);
        row.large = present(Kind::LargePayload).then(|| {
            let mut rng = Rng(config.seed ^ (logical as u64).wrapping_mul(0x3a74_83ca_15ab_250f));
            LargePayload(std::array::from_fn(|_| rng.next()))
        });
        row
    }
}

pub(super) fn shuffled_ids(count: usize, seed: u64) -> Vec<usize> {
    let mut ids: Vec<_> = (0..count).collect();
    shuffle(&mut ids, &mut Rng(seed));
    ids
}

fn shuffle<T>(values: &mut [T], rng: &mut Rng) {
    for index in (1..values.len()).rev() {
        values.swap(index, rng.index(index + 1));
    }
}

/// The entire addition phase runs before any selected entity is reverted.
pub(super) fn change_batch<W: World>(
    world: &mut W,
    handles: &[Entity],
    selection: impl Iterator<Item = usize> + Clone,
    value: Component,
    work: &mut Work,
) -> Result<(), String> {
    for logical in selection.clone() {
        if world
            .insert(handles[logical], value)
            .map_err(|_| "batched insertion failed")?
            .is_some()
        {
            return Err("batched insertion replaced an existing component".into());
        }
        work.inserted += 1;
    }
    for logical in selection {
        if world
            .remove(handles[logical], value.kind())
            .map_err(|_| "batched removal failed")?
            != Some(value)
        {
            return Err("batched removal did not return the temporary component's value".into());
        }
        work.removed += 1;
    }
    Ok(())
}
