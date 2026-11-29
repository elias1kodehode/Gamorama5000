use std::collections::{TryReserveError, VecDeque};

use super::{Bundle, Component, Entity, EntityError, World};

/// The effect of a successful deferred insertion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertEffect {
    /// The component was added.
    Inserted,
    /// The component was replaced and its previous value was dropped.
    Replaced,
}

/// The effect of a successful deferred removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveEffect {
    /// The component was removed and its value was dropped.
    Removed,
    /// The registered component was already absent.
    Absent,
}

/// The result of one executed command, including its kind and target.
#[derive(Debug)]
pub enum CommandOutcome {
    /// A spawn reports its newly issued entity on success.
    Spawn(Result<Entity, EntityError>),
    /// A despawn reports the target and whether destruction completed.
    Despawn {
        entity: Entity,
        result: Result<(), EntityError>,
    },
    /// An insertion reports its target and distinguishes add from replace.
    Insert {
        entity: Entity,
        result: Result<InsertEffect, EntityError>,
    },
    /// A removal reports its target and distinguishes removal from absence.
    Remove {
        entity: Entity,
        result: Result<RemoveEffect, EntityError>,
    },
}

/// Outcomes of a completed flush, indexed by position in the flushed queue.
#[derive(Debug)]
pub struct FlushReport {
    /// Entries in the order they were queued for this flush.
    pub outcomes: Vec<CommandOutcome>,
}

type OwnedOperation<T> = Box<dyn FnOnce(&mut World) -> Result<T, EntityError>>;
type RemoveOperation = fn(&mut World, Entity) -> Result<RemoveEffect, EntityError>;

enum Command {
    Spawn(OwnedOperation<Entity>),
    Despawn(Entity),
    Insert(Entity, OwnedOperation<InsertEffect>),
    Remove(Entity, RemoveOperation),
}

impl Command {
    fn execute(self, world: &mut World) -> CommandOutcome {
        match self {
            Self::Spawn(spawn) => CommandOutcome::Spawn(spawn(world)),
            Self::Despawn(entity) => CommandOutcome::Despawn {
                entity,
                result: world.despawn(entity),
            },
            Self::Insert(entity, insert) => CommandOutcome::Insert {
                entity,
                result: insert(world),
            },
            Self::Remove(entity, remove) => CommandOutcome::Remove {
                entity,
                result: remove(world, entity),
            },
        }
    }
}

/// An application-owned queue of deferred structural changes.
///
/// The queue owns bundles and component values and holds no world borrow.
/// Enqueue methods can return a collection reservation error. On error the
/// new input is dropped and earlier commands remain queued. Allocating a
/// boxed payload can terminate the process on allocation failure. Dropping
/// the buffer drops its unexecuted values, and their destructors may panic.
///
/// ```
/// use gamorama5000_engine::ecs::{CommandBuffer, CommandOutcome, Read, World};
///
/// struct Health(u32);
/// let mut world = World::try_new()?;
/// world.register::<Health>()?;
/// let expired = world.spawn((Health(0),))?;
/// world.spawn((Health(5),))?;
/// let mut commands = CommandBuffer::new();
/// world.for_each_read::<(Read<Health>,), _>(|entity, (health,)| {
///     if health.0 == 0 {
///         commands.despawn(entity).unwrap();
///         assert!(world.is_alive(entity));
///     }
/// })?;
/// let report = commands.flush(&mut world)?;
/// assert!(matches!(
///     report.outcomes.as_slice(),
///     [CommandOutcome::Despawn { entity, result: Ok(()) }] if *entity == expired
/// ));
/// assert_eq!(world.for_each_read::<(Read<Health>,), _>(|_, _| {})?, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Temporary borrowed values cannot be stored as component payloads.
///
/// ```compile_fail,E0597
/// use gamorama5000_engine::ecs::{CommandBuffer, World};
/// let mut commands = CommandBuffer::new();
/// let mut world = World::try_new().unwrap();
/// let entity = world.spawn(()).unwrap();
/// {
///     let temporary = String::from("temporary");
///     commands.insert(entity, temporary.as_str()).unwrap();
/// }
/// commands.flush(&mut world).unwrap();
/// ```
///
/// A callback cannot queue its borrowed component reference either.
///
/// ```compile_fail,E0521
/// use gamorama5000_engine::ecs::{CommandBuffer, Read, World};
/// let mut commands = CommandBuffer::new();
/// let mut world = World::try_new().unwrap();
/// world.register::<String>().unwrap();
/// world.spawn((String::from("owned"),)).unwrap();
/// world.for_each_read::<(Read<String>,), _>(|entity, (value,)| {
///     commands.insert(entity, value).unwrap();
/// }).unwrap();
/// ```
#[derive(Default)]
pub struct CommandBuffer {
    queue: VecDeque<Command>,
}

impl CommandBuffer {
    /// Create an empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of commands still queued.
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    /// Whether the queue contains any pending commands.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Queue an owned bundle. The entity handle is issued during execution.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Result<(), TryReserveError> {
        self.enqueue(1, || {
            Command::Spawn(Box::new(move |world| world.spawn(bundle)))
        })
    }

    /// Queue a despawn of an existing handle.
    pub fn despawn(&mut self, entity: Entity) -> Result<(), TryReserveError> {
        self.enqueue(1, || Command::Despawn(entity))
    }

    /// Queue a component insertion or replacement.
    pub fn insert<T: Component>(
        &mut self,
        entity: Entity,
        value: T,
    ) -> Result<(), TryReserveError> {
        self.enqueue(1, || {
            Command::Insert(
                entity,
                Box::new(move |world| {
                    let previous = world.insert(entity, value)?;
                    let effect = if previous.is_some() {
                        InsertEffect::Replaced
                    } else {
                        InsertEffect::Inserted
                    };
                    drop(previous);
                    Ok(effect)
                }),
            )
        })
    }

    /// Queue removal of a component type from an existing handle.
    pub fn remove<T: Component>(&mut self, entity: Entity) -> Result<(), TryReserveError> {
        self.enqueue(1, || {
            Command::Remove(entity, |world, entity| {
                let previous = world.remove::<T>(entity)?;
                let effect = if previous.is_some() {
                    RemoveEffect::Removed
                } else {
                    RemoveEffect::Absent
                };
                drop(previous);
                Ok(effect)
            })
        })
    }

    /// Apply queued commands in enqueue order and report every outcome.
    ///
    /// Ordinary command errors are reported and later commands still run.
    /// Report reservation failure leaves the world and queue untouched.
    /// Deferred insertion and removal drop displaced values after the World
    /// operation instead of returning them.
    ///
    /// A panic propagates without a report. The current command has already
    /// left the queue, and any later commands remain queued in order. World
    /// operations retain their usual panic guarantees and committed effects.
    pub fn flush(&mut self, world: &mut World) -> Result<FlushReport, TryReserveError> {
        self.flush_with_capacity(world, self.len())
    }

    fn flush_with_capacity(
        &mut self,
        world: &mut World,
        capacity: usize,
    ) -> Result<FlushReport, TryReserveError> {
        let mut outcomes = Vec::new();
        outcomes.try_reserve_exact(capacity.max(self.len()))?;
        while let Some(command) = self.queue.pop_front() {
            outcomes.push(command.execute(world));
        }
        Ok(FlushReport { outcomes })
    }

    fn enqueue(
        &mut self,
        additional: usize,
        make: impl FnOnce() -> Command,
    ) -> Result<(), TryReserveError> {
        self.queue.try_reserve(additional)?;
        self.queue.push_back(make());
        Ok(())
    }
}

#[cfg(test)]
mod observations;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Owned(String, Arc<AtomicUsize>);

    impl Drop for Owned {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn dropping_the_queue_destroys_owned_values_once() {
        let drops = Arc::new(AtomicUsize::new(0));
        let entity = World::try_new().unwrap().spawn(()).unwrap();
        let mut commands = CommandBuffer::new();
        commands
            .spawn((Owned("spawn".into(), drops.clone()),))
            .unwrap();
        commands
            .insert(entity, Owned("insert".into(), drops.clone()))
            .unwrap();
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        drop(commands);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn failed_enqueue_drops_only_the_rejected_input() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut commands = CommandBuffer::default();
        assert!(commands.is_empty());
        commands
            .spawn((Owned("queued".into(), drops.clone()),))
            .unwrap();
        let rejected = Owned("rejected".into(), drops.clone());
        let failed = commands.enqueue(usize::MAX, move || {
            Command::Spawn(Box::new(move |world| world.spawn((rejected,))))
        });
        assert!(failed.is_err());
        assert_eq!(commands.len(), 1);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        let mut world = World::try_new().unwrap();
        world.register::<Owned>().unwrap();
        let report = commands.flush(&mut world).unwrap();
        let CommandOutcome::Spawn(Ok(entity)) = report.outcomes[0] else {
            panic!("expected the originally queued spawn");
        };
        assert_eq!(world.get::<Owned>(entity).unwrap().unwrap().0, "queued");
        drop(commands);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        drop(world);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn report_reservation_is_preflighted_before_a_world_change() {
        let mut world = World::try_new().unwrap();
        let entity = world.spawn(()).unwrap();
        let mut commands = CommandBuffer::new();
        commands.despawn(entity).unwrap();
        assert!(
            commands
                .flush_with_capacity(&mut world, usize::MAX)
                .is_err()
        );
        assert_eq!(commands.len(), 1);
        assert!(world.is_alive(entity));
        assert!(matches!(
            commands.flush(&mut world).unwrap().outcomes.as_slice(),
            [CommandOutcome::Despawn { entity: target, result: Ok(()) }] if *target == entity
        ));
        assert!(!world.is_alive(entity));
        assert!(commands.is_empty());
    }
}
