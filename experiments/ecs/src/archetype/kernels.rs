use super::ArchetypeWorld;
use crate::{Entity, Kernel, apply_force, move_position, position_bits};

impl ArchetypeWorld {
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
            Kernel::PositionChecksum => return self.checksum_positions(),
        };
        (count, 0)
    }

    fn move_entities(&mut self) -> usize {
        let mut count = 0;
        for table in &mut self.tables {
            let columns = &mut table.columns;
            let (Some(positions), Some(velocities)) = (&mut columns.positions, &columns.velocities)
            else {
                continue;
            };

            count += positions.len();
            for (position, &velocity) in positions.iter_mut().zip(velocities) {
                move_position(position, velocity);
            }
        }
        count
    }

    fn integrate_entities(&mut self) -> usize {
        let mut count = 0;
        for table in &mut self.tables {
            let columns = &mut table.columns;
            let (Some(positions), Some(velocities), Some(forces), Some(inverse_masses)) = (
                &mut columns.positions,
                &mut columns.velocities,
                &columns.forces,
                &columns.inverse_masses,
            ) else {
                continue;
            };

            count += positions.len();
            for ((position, velocity), (&force, &inverse_mass)) in positions
                .iter_mut()
                .zip(velocities)
                .zip(forces.iter().zip(inverse_masses))
            {
                apply_force(velocity, force, inverse_mass);
                move_position(position, *velocity);
            }
        }
        count
    }

    fn update_gameplay(&mut self) -> usize {
        let mut count = 0;
        for table in &mut self.tables {
            let columns = &mut table.columns;
            let (Some(positions), Some(velocities), Some(health), Some(_)) = (
                &mut columns.positions,
                &columns.velocities,
                &mut columns.health,
                &columns.gameplay,
            ) else {
                continue;
            };

            count += positions.len();
            for ((position, &velocity), health) in positions.iter_mut().zip(velocities).zip(health)
            {
                move_position(position, velocity);
                health.0 = health.0.saturating_sub(1);
            }
        }
        count
    }

    fn update_particles(&mut self, expired: &mut Vec<Entity>) -> usize {
        let mut count = 0;
        for table in &mut self.tables {
            let columns = &mut table.columns;
            let (Some(positions), Some(velocities), Some(lifetimes)) = (
                &mut columns.positions,
                &columns.velocities,
                &mut columns.lifetimes,
            ) else {
                continue;
            };

            count += positions.len();
            for (row, ((position, &velocity), lifetime)) in positions
                .iter_mut()
                .zip(velocities)
                .zip(lifetimes)
                .enumerate()
            {
                move_position(position, velocity);
                lifetime.0 = lifetime.0.saturating_sub(1);
                if lifetime.0 == 0 {
                    expired.push(table.entities[row]);
                }
            }
        }
        count
    }

    fn checksum_positions(&self) -> (usize, u64) {
        let mut count = 0;
        let mut checksum = 0_u64;
        for table in &self.tables {
            let Some(positions) = &table.columns.positions else {
                continue;
            };
            count += positions.len();
            for &position in positions {
                checksum = checksum.wrapping_add(position_bits(position));
            }
        }
        (count, checksum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Components, Force, Gameplay, Health, InverseMass, Kind, Lifetime, Marker, Position,
        ReferenceWorld, Velocity, World,
    };

    #[test]
    fn kernels_match_the_reference_across_complete_and_partial_signatures() {
        let moving = Components {
            position: Some(Position([10.0, -20.0])),
            velocity: Some(Velocity([64.0, -64.0])),
            ..Components::default()
        };
        let complete = Components {
            force: Some(Force([64.0, 128.0])),
            inverse_mass: Some(InverseMass(0.5)),
            health: Some(Health(5)),
            gameplay: Some(Gameplay::default()),
            lifetime: Some(Lifetime(1)),
            ..moving
        };
        let complete_with_marker = Components {
            health: Some(Health(0)),
            lifetime: Some(Lifetime(0)),
            marker: Some(Marker),
            ..complete
        };
        let rows = [
            complete,
            complete_with_marker,
            complete,
            Components {
                force: Some(Force([128.0, 0.0])),
                health: Some(Health(7)),
                lifetime: Some(Lifetime(2)),
                ..moving
            },
            Components {
                velocity: None,
                ..complete
            },
            Components::default(),
        ];

        let mut world = ArchetypeWorld::default();
        let mut reference = ReferenceWorld::default();
        let handles: Vec<_> = rows
            .into_iter()
            .map(|row| (world.spawn(row).unwrap(), reference.spawn(row).unwrap()))
            .collect();
        let sentinel = Entity {
            index: u32::MAX,
            generation: 0,
        };
        let mut expired = Vec::new();
        let mut expected_expired = Vec::new();

        for kernel in [
            Kernel::Movement,
            Kernel::Integration,
            Kernel::Gameplay,
            Kernel::Particle,
            Kernel::PositionChecksum,
        ] {
            expired.clear();
            expected_expired.clear();
            expired.push(sentinel);
            expected_expired.push(sentinel);

            assert_eq!(
                world.execute(kernel, &mut expired),
                reference.execute(kernel, &mut expected_expired),
                "{kernel:?}",
            );
            assert_eq!(expired[0], sentinel);
            assert_eq!(expired.len(), expected_expired.len());
            for &(actual, expected) in &handles {
                assert_eq!(
                    expired.contains(&actual),
                    expected_expired.contains(&expected),
                    "{kernel:?}",
                );
                for kind in Kind::ALL {
                    assert_eq!(
                        world.get(actual, kind),
                        reference.get(expected, kind),
                        "{kernel:?}, {kind:?}",
                    );
                }
            }
        }
    }
}
