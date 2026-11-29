use super::SparseSetWorld;
use crate::{
    Entity, Force, Health, InverseMass, Kernel, Kind, Lifetime, Position, Velocity, apply_force,
    move_position, position_bits,
};

impl SparseSetWorld {
    pub(super) fn execute_kernel(
        &mut self,
        kernel: Kernel,
        expired: &mut Vec<Entity>,
    ) -> (usize, u64) {
        let count = match kernel {
            Kernel::Movement => self.move_entities(),
            Kernel::Integration => self.integrate_entities(),
            Kernel::Gameplay => self.update_gameplay(),
            Kernel::Particle => self.update_particles(expired),
            Kernel::PositionChecksum => {
                let (_, positions) = self.stores.positions.dense();
                let checksum = positions.iter().fold(0_u64, |sum, &position| {
                    sum.wrapping_add(position_bits(position))
                });
                return (positions.len(), checksum);
            }
        };
        (count, 0)
    }

    fn move_entities(&mut self) -> usize {
        let positions = &mut self.stores.positions;
        let velocities = &self.stores.velocities;

        if positions.len() <= velocities.len() {
            run_dense(positions.dense_mut(), |entity, position| {
                move_position(position, *velocities.get(entity.index)?);
                Some(())
            })
        } else {
            run_dense(velocities.dense(), |entity, &velocity| {
                move_position(positions.get_mut(entity.index)?, velocity);
                Some(())
            })
        }
    }

    fn integrate_entities(&mut self) -> usize {
        let positions = &mut self.stores.positions;
        let velocities = &mut self.stores.velocities;
        let forces = &self.stores.forces;
        let inverse_masses = &self.stores.inverse_masses;

        match smallest_store(&[
            (Kind::Position, positions.len()),
            (Kind::Velocity, velocities.len()),
            (Kind::Force, forces.len()),
            (Kind::InverseMass, inverse_masses.len()),
        ]) {
            Kind::Position => run_dense(positions.dense_mut(), |entity, position| {
                let velocity = velocities.get_mut(entity.index)?;
                let force = *forces.get(entity.index)?;
                let inverse_mass = *inverse_masses.get(entity.index)?;
                integrate(position, velocity, force, inverse_mass);
                Some(())
            }),
            Kind::Velocity => run_dense(velocities.dense_mut(), |entity, velocity| {
                let position = positions.get_mut(entity.index)?;
                let force = *forces.get(entity.index)?;
                let inverse_mass = *inverse_masses.get(entity.index)?;
                integrate(position, velocity, force, inverse_mass);
                Some(())
            }),
            Kind::Force => run_dense(forces.dense(), |entity, &force| {
                let position = positions.get_mut(entity.index)?;
                let velocity = velocities.get_mut(entity.index)?;
                let inverse_mass = *inverse_masses.get(entity.index)?;
                integrate(position, velocity, force, inverse_mass);
                Some(())
            }),
            Kind::InverseMass => run_dense(inverse_masses.dense(), |entity, &inverse_mass| {
                let position = positions.get_mut(entity.index)?;
                let velocity = velocities.get_mut(entity.index)?;
                let force = *forces.get(entity.index)?;
                integrate(position, velocity, force, inverse_mass);
                Some(())
            }),
            _ => unreachable!("integration only selects a required component"),
        }
    }

    fn update_gameplay(&mut self) -> usize {
        let positions = &mut self.stores.positions;
        let velocities = &self.stores.velocities;
        let health = &mut self.stores.health;
        let gameplay = &self.stores.gameplay;

        match smallest_store(&[
            (Kind::Position, positions.len()),
            (Kind::Velocity, velocities.len()),
            (Kind::Health, health.len()),
            (Kind::Gameplay, gameplay.len()),
        ]) {
            Kind::Position => run_dense(positions.dense_mut(), |entity, position| {
                gameplay.contains(entity.index).then_some(())?;
                let velocity = *velocities.get(entity.index)?;
                let health = health.get_mut(entity.index)?;
                step_gameplay(position, velocity, health);
                Some(())
            }),
            Kind::Velocity => run_dense(velocities.dense(), |entity, &velocity| {
                gameplay.contains(entity.index).then_some(())?;
                let position = positions.get_mut(entity.index)?;
                let health = health.get_mut(entity.index)?;
                step_gameplay(position, velocity, health);
                Some(())
            }),
            Kind::Health => run_dense(health.dense_mut(), |entity, health| {
                gameplay.contains(entity.index).then_some(())?;
                let position = positions.get_mut(entity.index)?;
                let velocity = *velocities.get(entity.index)?;
                step_gameplay(position, velocity, health);
                Some(())
            }),
            Kind::Gameplay => gameplay
                .entities()
                .iter()
                .filter_map(|entity| {
                    let position = positions.get_mut(entity.index)?;
                    let velocity = *velocities.get(entity.index)?;
                    let health = health.get_mut(entity.index)?;
                    step_gameplay(position, velocity, health);
                    Some(())
                })
                .count(),
            _ => unreachable!("gameplay only selects a required component"),
        }
    }

    fn update_particles(&mut self, expired: &mut Vec<Entity>) -> usize {
        let positions = &mut self.stores.positions;
        let velocities = &self.stores.velocities;
        let lifetimes = &mut self.stores.lifetimes;

        match smallest_store(&[
            (Kind::Position, positions.len()),
            (Kind::Velocity, velocities.len()),
            (Kind::Lifetime, lifetimes.len()),
        ]) {
            Kind::Position => run_dense(positions.dense_mut(), |entity, position| {
                let velocity = *velocities.get(entity.index)?;
                let lifetime = lifetimes.get_mut(entity.index)?;
                step_particle(entity, position, velocity, lifetime, expired);
                Some(())
            }),
            Kind::Velocity => run_dense(velocities.dense(), |entity, &velocity| {
                let position = positions.get_mut(entity.index)?;
                let lifetime = lifetimes.get_mut(entity.index)?;
                step_particle(entity, position, velocity, lifetime, expired);
                Some(())
            }),
            Kind::Lifetime => run_dense(lifetimes.dense_mut(), |entity, lifetime| {
                let position = positions.get_mut(entity.index)?;
                let velocity = *velocities.get(entity.index)?;
                step_particle(entity, position, velocity, lifetime, expired);
                Some(())
            }),
            _ => unreachable!("particles only select a required component"),
        }
    }
}

fn smallest_store(stores: &[(Kind, usize)]) -> Kind {
    stores
        .iter()
        .min_by_key(|(_, len)| *len)
        .map(|(kind, _)| *kind)
        .expect("kernel has at least one required store")
}

// Both shared and mutable slices can drive a join. Failed sparse lookups skip
// the candidate before the closure applies any changes.
fn run_dense<T: IntoIterator>(
    (entities, values): (&[Entity], T),
    mut step: impl FnMut(Entity, T::Item) -> Option<()>,
) -> usize {
    entities
        .iter()
        .copied()
        .zip(values)
        .filter_map(|(entity, value)| step(entity, value))
        .count()
}

fn integrate(
    position: &mut Position,
    velocity: &mut Velocity,
    force: Force,
    inverse_mass: InverseMass,
) {
    apply_force(velocity, force, inverse_mass);
    move_position(position, *velocity);
}

fn step_gameplay(position: &mut Position, velocity: Velocity, health: &mut Health) {
    move_position(position, velocity);
    health.0 = health.0.saturating_sub(1);
}

fn step_particle(
    entity: Entity,
    position: &mut Position,
    velocity: Velocity,
    lifetime: &mut Lifetime,
    expired: &mut Vec<Entity>,
) {
    move_position(position, velocity);
    lifetime.0 = lifetime.0.saturating_sub(1);
    if lifetime.0 == 0 {
        expired.push(entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Component, Components, Gameplay, ReferenceWorld, World};

    #[test]
    fn each_required_store_can_drive_its_kernel() {
        let position = Component::Position(Position([10.0, -20.0]));
        let velocity = Component::Velocity(Velocity([64.0, -64.0]));
        let kernels: [(Kernel, &[Component]); 5] = [
            (Kernel::Movement, &[position, velocity]),
            (
                Kernel::Integration,
                &[
                    position,
                    velocity,
                    Component::Force(Force([64.0, 128.0])),
                    Component::InverseMass(InverseMass(0.5)),
                ],
            ),
            (
                Kernel::Gameplay,
                &[
                    position,
                    velocity,
                    Component::Health(Health(5)),
                    Component::Gameplay(Gameplay::default()),
                ],
            ),
            (
                Kernel::Particle,
                &[position, velocity, Component::Lifetime(Lifetime(1))],
            ),
            (Kernel::PositionChecksum, &[position]),
        ];

        for (kernel, required) in kernels {
            let mut matching = Components::default();
            for &component in required {
                matching.insert(component);
            }
            for &driver in required {
                let mut world = SparseSetWorld::default();
                let mut reference = ReferenceWorld::default();
                let mut missing_driver = matching;
                missing_driver.remove(driver.kind());
                let mut rows = vec![matching, missing_driver, missing_driver];
                if let Some(other) = required.iter().find(|value| value.kind() != driver.kind()) {
                    let mut missing_other = matching;
                    missing_other.remove(other.kind());
                    rows.push(missing_other);
                }
                let handles: Vec<_> = rows
                    .into_iter()
                    .map(|row| (world.spawn(row).unwrap(), reference.spawn(row).unwrap()))
                    .collect();

                let mut expired = Vec::new();
                let mut expected_expired = Vec::new();
                assert_eq!(
                    world.execute(kernel, &mut expired),
                    reference.execute(kernel, &mut expected_expired),
                    "{kernel:?} driven by {:?}",
                    driver.kind(),
                );
                let expected: Vec<_> = handles
                    .iter()
                    .filter_map(|&(actual, reference)| {
                        expected_expired.contains(&reference).then_some(actual)
                    })
                    .collect();
                assert_eq!(expired, expected);
                for (actual, expected) in handles {
                    for kind in Kind::ALL {
                        assert_eq!(world.get(actual, kind), reference.get(expected, kind));
                    }
                }
            }
        }
    }
}
