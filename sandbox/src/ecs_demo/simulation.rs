use std::error::Error;
use std::time::{Duration, Instant};

use gamorama5000_engine::ecs::{CommandBuffer, CommandOutcome, InsertEffect, Read, World, Write};

pub(super) const WORLD_HALF: [f32; 2] = [540.0, 290.0];
const SEED: u32 = 0xC0DE_2731;

type DemoResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Position(pub(super) [f32; 2]);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Velocity([f32; 2]);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Appearance(pub(super) f32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Age {
    remaining: f32,
    bright_at: f32,
}

impl Age {
    pub(super) fn is_bright(&self) -> bool {
        self.remaining <= self.bright_at
    }
}

// A real second signature, inserted once as a particle reaches half-life.
struct Bright;

#[derive(Default)]
pub(super) struct Step {
    pub(super) spawned: usize,
    pub(super) despawned: usize,
    pub(super) migrated: usize,
    pub(super) flush: Duration,
}

pub(super) struct Simulation {
    world: World,
    commands: CommandBuffer,
    rng: u32,
    lifetime: f32,
    target: usize,
    live: usize,
    paused: bool,
}

impl Simulation {
    pub(super) fn new(target: usize, lifetime: f32) -> DemoResult<Self> {
        let mut world = World::try_new()?;
        world.register::<Position>()?;
        world.register::<Velocity>()?;
        world.register::<Appearance>()?;
        world.register::<Age>()?;
        world.register::<Bright>()?;
        let mut scene = Self {
            world,
            commands: CommandBuffer::new(),
            rng: SEED,
            lifetime,
            target,
            live: 0,
            paused: false,
        };
        for index in 1..=target {
            scene.queue_spawn(lifetime * index as f32 / target as f32)?;
        }
        scene.flush()?;
        Ok(scene)
    }

    pub(super) fn world(&self) -> &World {
        &self.world
    }
    pub(super) fn live(&self) -> usize {
        self.live
    }
    pub(super) fn target(&self) -> usize {
        self.target
    }
    pub(super) fn paused(&self) -> bool {
        self.paused
    }
    pub(super) fn set_target(&mut self, target: usize) {
        self.target = target;
    }
    pub(super) fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub(super) fn reset(&mut self) -> DemoResult<()> {
        let mut rebuilt = Self::new(self.target, self.lifetime)?;
        rebuilt.paused = self.paused;
        *self = rebuilt;
        Ok(())
    }

    pub(super) fn step(&mut self, delta: f32) -> DemoResult<Step> {
        if self.paused && self.live == self.target {
            return Ok(Step::default());
        }
        if !self.paused {
            self.world
                .for_each::<(Write<Position>, Read<Velocity>), _>(|_, (pos, vel)| {
                    for ((coordinate, speed), edge) in pos.0.iter_mut().zip(vel.0).zip(WORLD_HALF) {
                        *coordinate =
                            (*coordinate + speed * delta + edge).rem_euclid(2.0 * edge) - edge;
                    }
                })?;
        }
        let mut remaining = self.live;
        let mut enqueue_error = None;
        self.world.for_each::<(Write<Age>,), _>(|id, (age,)| {
            if enqueue_error.is_some() {
                return;
            }
            let was_bright = age.is_bright();
            if !self.paused {
                age.remaining -= delta;
            }
            if age.remaining <= 0.0 || remaining > self.target {
                match self.commands.despawn(id) {
                    Ok(()) => remaining -= 1,
                    Err(error) => enqueue_error = Some(error),
                }
            } else if !was_bright
                && age.is_bright()
                && let Err(error) = self.commands.insert(id, Bright)
            {
                enqueue_error = Some(error);
            }
        })?;
        if let Some(error) = enqueue_error {
            return Err(error.into());
        }
        for _ in remaining..self.target {
            self.queue_spawn(self.lifetime)?;
        }
        self.flush()
    }

    fn queue_spawn(&mut self, remaining: f32) -> DemoResult<()> {
        let [half_x, half_y] = WORLD_HALF;
        let position = Position([
            (self.sample() * 2.0 - 1.0) * half_x,
            (self.sample() * 2.0 - 1.0) * half_y,
        ]);
        let velocity = Velocity([
            (self.sample() * 2.0 - 1.0) * 100.0,
            (self.sample() * 2.0 - 1.0) * 78.0,
        ]);
        let appearance = Appearance(1.5 + self.sample() * 2.5);
        let age = Age {
            remaining,
            bright_at: self.lifetime * 0.5,
        };
        if age.is_bright() {
            self.commands
                .spawn((position, velocity, appearance, age, Bright))?;
        } else {
            self.commands.spawn((position, velocity, appearance, age))?;
        }
        Ok(())
    }

    fn sample(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.rng >> 8) as f32 / 16_777_216.0
    }

    fn flush(&mut self) -> DemoResult<Step> {
        let start = Instant::now();
        let report = self.commands.flush(&mut self.world)?;
        let mut step = Step {
            flush: start.elapsed(),
            ..Step::default()
        };
        let mut first_failure = None;
        let mut failure_count = 0;
        for outcome in report.outcomes {
            let failure = match outcome {
                CommandOutcome::Spawn(Ok(_)) => {
                    step.spawned += 1;
                    None
                }
                CommandOutcome::Despawn { result: Ok(()), .. } => {
                    step.despawned += 1;
                    None
                }
                CommandOutcome::Insert {
                    result: Ok(InsertEffect::Inserted),
                    ..
                } => {
                    step.migrated += 1;
                    None
                }
                CommandOutcome::Spawn(Err(error))
                | CommandOutcome::Despawn {
                    result: Err(error), ..
                }
                | CommandOutcome::Insert {
                    result: Err(error), ..
                }
                | CommandOutcome::Remove {
                    result: Err(error), ..
                } => Some(error.to_string()),
                _ => Some("unexpected command effect".to_owned()),
            };
            if let Some(message) = failure {
                failure_count += 1;
                first_failure.get_or_insert(message);
            }
        }
        self.live += step.spawned;
        self.live -= step.despawned;
        if let Some(error) = first_failure {
            return Err(format!(
                "{failure_count} command outcome(s) failed. First failure: {error}"
            )
            .into());
        }
        Ok(step)
    }
}

#[cfg(test)]
mod observations;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn assert_rows(scene: &Simulation) {
        let mut ids = HashSet::new();
        let count = scene
            .world
            .for_each_read::<(Read<Position>, Read<Velocity>, Read<Appearance>, Read<Age>), _>(
                |id, (pos, vel, appearance, age)| {
                    assert!(ids.insert(id));
                    assert!(
                        pos.0
                            .iter()
                            .zip(WORLD_HALF)
                            .all(|(&p, edge)| (-edge..=edge).contains(&p))
                    );
                    assert!(vel.0.iter().all(|v| v.is_finite()));
                    assert!((1.5..4.0).contains(&appearance.0));
                    assert!(age.remaining > 0.0);
                    assert_eq!(
                        age.is_bright(),
                        scene.world.get::<Bright>(id).unwrap().is_some()
                    );
                },
            )
            .unwrap();
        assert_eq!(count, scene.live());
    }

    fn values(scene: &Simulation) -> Vec<(Position, Velocity, Appearance, Age)> {
        let mut rows = Vec::new();
        scene
            .world
            .for_each_read::<(Read<Position>, Read<Velocity>, Read<Appearance>, Read<Age>), _>(
                |_, (p, v, a, age)| rows.push((*p, *v, *a, *age)),
            )
            .unwrap();
        rows
    }

    #[test]
    fn known_step_moves_each_row_once_and_flushes_expiry_and_half_life() {
        let mut scene = Simulation::new(4, 4.0).unwrap();
        let mut before = Vec::new();
        scene
            .world
            .for_each_read::<(Read<Position>, Read<Velocity>, Read<Age>), _>(|id, (p, v, a)| {
                before.push((id, *p, *v, *a));
            })
            .unwrap();
        let step = scene.step(1.0).unwrap();
        assert_eq!((step.spawned, step.despawned, step.migrated), (1, 1, 1));
        for (id, p, v, a) in before {
            if a.remaining == 1.0 {
                assert!(!scene.world.is_alive(id));
                continue;
            }
            let actual = scene.world.get::<Position>(id).unwrap().unwrap();
            for axis in 0..2 {
                let edge = WORLD_HALF[axis];
                let mut expected = p.0[axis] + v.0[axis];
                if expected >= edge {
                    expected -= 2.0 * edge;
                }
                if expected < -edge {
                    expected += 2.0 * edge;
                }
                assert!((actual.0[axis] - expected).abs() < 0.0002);
            }
        }
        assert_rows(&scene);
    }

    #[test]
    fn deterministic_multiframe_population_pause_trim_and_reset() {
        let mut a = Simulation::new(64, 2.0).unwrap();
        let mut b = Simulation::new(64, 2.0).unwrap();
        let initial = values(&a);
        assert_eq!(initial, values(&b));
        for frame in 0..96 {
            let dt = if frame % 2 == 0 { 0.0625 } else { 0.125 };
            let a_step = a.step(dt).unwrap();
            let b_step = b.step(dt).unwrap();
            assert_eq!(
                (a_step.spawned, a_step.despawned, a_step.migrated),
                (b_step.spawned, b_step.despawned, b_step.migrated)
            );
            assert_eq!(values(&a), values(&b));
            assert_rows(&a);
            assert_eq!(a.live(), 64);
        }
        a.set_paused(true);
        let saved = values(&a);
        assert_eq!(a.step(10.0).unwrap().spawned, 0);
        assert_eq!(saved, values(&a));
        a.set_target(22);
        assert_eq!(a.step(1.0).unwrap().despawned, 42);
        a.set_target(64);
        assert_eq!(a.step(1.0).unwrap().spawned, 42);
        a.reset().unwrap();
        assert!(a.paused());
        assert_eq!(values(&a), initial);
        assert_rows(&a);
    }
}
