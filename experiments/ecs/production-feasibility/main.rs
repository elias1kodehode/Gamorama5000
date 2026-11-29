#![forbid(unsafe_code)]

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type ComponentId = usize;
type ColumnFactory = fn() -> Box<dyn ErasedColumn>;

#[derive(Default)]
struct Registry {
    ids: HashMap<TypeId, ComponentId>,
    factories: Vec<ColumnFactory>,
}

impl Registry {
    fn register<T: Any + Send + Sync>(&mut self) -> ComponentId {
        *self.ids.entry(TypeId::of::<T>()).or_insert_with(|| {
            let id = self.factories.len();
            self.factories.push(|| Box::new(Vec::<T>::new()));
            id
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum MoveError {
    WrongType,
    InvalidRow,
    NoCapacity,
}

trait ErasedColumn: Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn move_row_to(
        &mut self,
        row: usize,
        destination: &mut dyn ErasedColumn,
    ) -> Result<(), MoveError>;
}

impl<T: Any + Send + Sync> ErasedColumn for Vec<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn move_row_to(
        &mut self,
        row: usize,
        destination: &mut dyn ErasedColumn,
    ) -> Result<(), MoveError> {
        let destination = destination
            .as_any_mut()
            .downcast_mut::<Vec<T>>()
            .ok_or(MoveError::WrongType)?;
        if row >= self.len() {
            return Err(MoveError::InvalidRow);
        }
        if destination.len() == destination.capacity() {
            return Err(MoveError::NoCapacity);
        }
        destination.push(self.swap_remove(row));
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BindError {
    MissingColumn,
    ConflictingColumns,
    WrongType,
}

// Column ownership only. Entity location repair is modeled separately below.
struct Columns {
    signature: Vec<ComponentId>,
    columns: Vec<Box<dyn ErasedColumn>>,
}

impl Columns {
    fn new(registry: &Registry, ids: &[ComponentId]) -> Self {
        let mut signature = ids.to_vec();
        signature.sort_unstable();
        assert!(signature.windows(2).all(|pair| pair[0] != pair[1]));
        let columns = signature
            .iter()
            .map(|&id| (registry.factories[id])())
            .collect();
        Self { signature, columns }
    }

    fn index(&self, id: ComponentId) -> Result<usize, BindError> {
        self.signature
            .binary_search(&id)
            .map_err(|_| BindError::MissingColumn)
    }

    fn read<T: Any>(&self, id: ComponentId) -> Result<&[T], BindError> {
        self.columns[self.index(id)?]
            .as_any()
            .downcast_ref::<Vec<T>>()
            .map(Vec::as_slice)
            .ok_or(BindError::WrongType)
    }

    fn select_mut<const N: usize>(
        &mut self,
        ids: [ComponentId; N],
    ) -> Result<[&mut Box<dyn ErasedColumn>; N], BindError> {
        let mut indices = [0; N];
        for (index, id) in indices.iter_mut().zip(ids) {
            *index = self.index(id)?;
        }
        self.columns
            .get_disjoint_mut(indices)
            .map_err(|_| BindError::ConflictingColumns)
    }
}

fn values_mut<T: Any>(column: &mut dyn ErasedColumn) -> Result<&mut Vec<T>, BindError> {
    column
        .as_any_mut()
        .downcast_mut()
        .ok_or(BindError::WrongType)
}

#[derive(Debug, PartialEq, Eq)]
struct Position(u64);
struct Velocity(u64);

fn bind_movement(
    columns: &mut Columns,
    position: ComponentId,
    velocity: ComponentId,
) -> Result<(&mut [Position], &[Velocity]), BindError> {
    let [positions, velocities] = columns.select_mut([position, velocity])?;
    Ok((
        values_mut(positions.as_mut())?,
        values_mut(velocities.as_mut())?,
    ))
}

struct Resource {
    text: String,
    drops: Arc<AtomicUsize>,
}

impl Drop for Resource {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

fn ownership_demo() {
    struct Active;

    let drops = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    let position = registry.register::<Position>();
    let resource = registry.register::<Resource>();
    let active = registry.register::<Active>();
    let mut source = Columns::new(&registry, &[resource, position]);
    let mut destination = Columns::new(&registry, &[active, position, resource]);

    let [positions, resources] = source.select_mut([position, resource]).unwrap();
    values_mut::<Position>(positions.as_mut())
        .unwrap()
        .extend([Position(11), Position(22)]);
    let resources = values_mut::<Resource>(resources.as_mut()).unwrap();
    for text in ["first", "second"] {
        resources.push(Resource {
            text: text.into(),
            drops: Arc::clone(&drops),
        });
    }
    let original_buffer = resources[0].text.as_ptr();

    let source_row = 0;
    let mut source_entities = vec![11_u32, 22];
    let mut destination_entities = Vec::new();
    destination_entities.try_reserve(1).unwrap();
    let [new_positions, new_resources, new_markers] = destination
        .select_mut([position, resource, active])
        .unwrap();
    values_mut::<Position>(new_positions.as_mut())
        .unwrap()
        .try_reserve(1)
        .unwrap();
    values_mut::<Resource>(new_resources.as_mut())
        .unwrap()
        .try_reserve(1)
        .unwrap();

    let [positions, resources] = source.select_mut([position, resource]).unwrap();
    positions
        .move_row_to(source_row, new_positions.as_mut())
        .unwrap();
    resources
        .move_row_to(source_row, new_resources.as_mut())
        .unwrap();
    values_mut::<Active>(new_markers.as_mut())
        .unwrap()
        .push(Active);
    destination_entities.push(source_entities.swap_remove(source_row));

    assert_eq!(source_entities, [22]);
    assert_eq!(source.read::<Position>(position).unwrap(), [Position(22)]);
    assert_eq!(source.read::<Resource>(resource).unwrap()[0].text, "second");
    assert_eq!(destination_entities, [11]);
    assert_eq!(
        destination.read::<Position>(position).unwrap(),
        [Position(11)]
    );
    let moved = &destination.read::<Resource>(resource).unwrap()[0];
    assert_eq!(moved.text, "first");
    assert_eq!(moved.text.as_ptr(), original_buffer);
    assert_eq!(destination.read::<Active>(active).unwrap().len(), 1);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    drop(source);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(destination);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
}

fn advance(positions: &mut [Position], velocities: &[Velocity]) {
    for (position, velocity) in positions.iter_mut().zip(velocities) {
        position.0 += velocity.0;
    }
}

fn time_iteration(positions: &mut [Position], velocities: &[Velocity], steps: usize) -> Duration {
    let start = Instant::now();
    for _ in 0..steps {
        advance(black_box(&mut *positions), black_box(velocities));
    }
    start.elapsed()
}

fn report(label: &str, samples: &mut [Duration], per_sample: usize, unit: &str) {
    samples.sort_unstable();
    let ns = |duration: Duration| duration.as_secs_f64() * 1e9 / per_sample as f64;
    println!(
        "{label:23} {unit}: median {:9.2}, min {:9.2}, max {:9.2}",
        ns(samples[samples.len() / 2]),
        ns(samples[0]),
        ns(samples[samples.len() - 1]),
    );
}

fn benchmark() {
    const ROWS: usize = 8_192;
    const TRIALS: usize = 9;
    const STEPS: usize = 1_000;
    const BINDS: usize = 50_000;
    let mut registry = Registry::default();
    let position = registry.register::<Position>();
    let velocity = registry.register::<Velocity>();
    let positions = || (0..ROWS as u64).map(Position).collect::<Vec<_>>();
    let velocities = || {
        (0..ROWS as u64)
            .map(|i| Velocity(1 + i % 17))
            .collect::<Vec<_>>()
    };
    let (mut direct, direct_velocities) = (positions(), velocities());
    let mut dynamic = Columns::new(&registry, &[position, velocity]);
    let [p, v] = dynamic.select_mut([position, velocity]).unwrap();
    *values_mut(p.as_mut()).unwrap() = positions();
    *values_mut(v.as_mut()).unwrap() = velocities();
    for _ in 0..100 {
        advance(&mut direct, &direct_velocities);
        let (p, v) = bind_movement(&mut dynamic, position, velocity).unwrap();
        advance(p, v);
    }

    let mut direct_iteration = Vec::with_capacity(TRIALS);
    let mut dynamic_iteration = Vec::with_capacity(TRIALS);
    let mut direct_binding = Vec::with_capacity(TRIALS);
    let mut dynamic_binding = Vec::with_capacity(TRIALS);
    for trial in 0..TRIALS {
        for erased in [trial % 2 == 1, trial % 2 == 0] {
            if erased {
                let (p, v) = bind_movement(&mut dynamic, position, velocity).unwrap();
                dynamic_iteration.push(time_iteration(p, v, STEPS));
                let start = Instant::now();
                for _ in 0..BINDS {
                    let pair = bind_movement(black_box(&mut dynamic), position, velocity).unwrap();
                    black_box(pair);
                }
                dynamic_binding.push(start.elapsed());
            } else {
                direct_iteration.push(time_iteration(&mut direct, &direct_velocities, STEPS));
                let start = Instant::now();
                for _ in 0..BINDS {
                    black_box((
                        black_box(direct.as_mut_slice()),
                        black_box(direct_velocities.as_slice()),
                    ));
                }
                direct_binding.push(start.elapsed());
            }
        }
    }
    assert_eq!(direct, dynamic.read::<Position>(position).unwrap());
    let checksum: u64 = direct.iter().map(|p| p.0).sum();
    println!("{ROWS} rows, {TRIALS} trials, {STEPS} steps and {BINDS} binds per trial");
    report("Direct traversal", &mut direct_iteration, STEPS, "ns/step");
    report(
        "Resolved traversal",
        &mut dynamic_iteration,
        STEPS,
        "ns/step",
    );
    report(
        "Direct slice binding",
        &mut direct_binding,
        BINDS,
        "ns/bind",
    );
    report(
        "Dynamic column binding",
        &mut dynamic_binding,
        BINDS,
        "ns/bind",
    );
    println!("All final positions agree, checksum {checksum}");
}

fn main() {
    ownership_demo();
    println!("Owned row migration and swap-removal passed");
    benchmark();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_three_distinct_columns_with_two_mutable_components() {
        struct Mass(u64);
        let mut registry = Registry::default();
        let mass = registry.register::<Mass>();
        let position = registry.register::<Position>();
        let velocity = registry.register::<Velocity>();
        assert_eq!(registry.register::<Position>(), position);
        let mut table = Columns::new(&registry, &[velocity, mass, position]);
        let [p, v, m] = table.select_mut([position, velocity, mass]).unwrap();
        let p = values_mut::<Position>(p.as_mut()).unwrap();
        let v = values_mut::<Velocity>(v.as_mut()).unwrap();
        let m = values_mut::<Mass>(m.as_mut()).unwrap();
        p.extend([Position(10), Position(20)]);
        v.extend([Velocity(2), Velocity(3)]);
        m.extend([Mass(1), Mass(2)]);
        let mass_values: &[Mass] = m;
        let update = |position: &mut Position, velocity: &mut Velocity, mass: &Mass| {
            velocity.0 *= 2;
            position.0 += velocity.0 * mass.0;
        };
        for ((position, velocity), mass) in p.iter_mut().zip(v).zip(mass_values) {
            update(position, velocity, mass);
        }
        assert_eq!(
            table.read::<Position>(position).unwrap(),
            [Position(14), Position(32)]
        );
        assert_eq!(table.read::<Velocity>(velocity).unwrap()[1].0, 6);
        assert_eq!(table.read::<Mass>(mass).unwrap()[1].0, 2);
    }

    #[test]
    fn duplicate_missing_and_mistyped_columns_are_rejected() {
        let mut registry = Registry::default();
        let position = registry.register::<Position>();
        let velocity = registry.register::<Velocity>();
        let mut table = Columns::new(&registry, &[position]);
        assert!(matches!(
            table.select_mut([position, position]),
            Err(BindError::ConflictingColumns)
        ));
        assert!(matches!(
            table.select_mut([position, velocity]),
            Err(BindError::MissingColumn)
        ));
        assert!(matches!(
            table.read::<Velocity>(position),
            Err(BindError::WrongType)
        ));
    }

    #[test]
    fn migration_preserves_owned_buffers_and_drops_once() {
        ownership_demo();
    }

    #[test]
    fn unsuccessful_transfer_preserves_source() {
        let mut source = vec![Position(3), Position(4)];
        let mut wrong = Vec::<Velocity>::with_capacity(1);
        let mut full = Vec::<Position>::new();
        assert_eq!(source.move_row_to(0, &mut wrong), Err(MoveError::WrongType));
        assert_eq!(source.move_row_to(2, &mut full), Err(MoveError::InvalidRow));
        assert_eq!(source.move_row_to(0, &mut full), Err(MoveError::NoCapacity));
        assert_eq!(source, [Position(3), Position(4)]);
        assert!(wrong.is_empty() && full.is_empty());
    }

    #[test]
    fn detached_destructor_panics_after_survivor_alignment_is_restored() {
        struct MayPanic(bool);

        impl Drop for MayPanic {
            fn drop(&mut self) {
                assert!(!self.0, "deliberate destructor panic");
            }
        }

        let mut entities = vec![11, 22];
        let mut positions = vec![Position(11), Position(22)];
        let mut resources = vec![MayPanic(true), MayPanic(false)];
        let mut detached = Vec::<MayPanic>::with_capacity(1);
        resources.move_row_to(0, &mut detached).unwrap();
        positions.swap_remove(0);
        entities.swap_remove(0);

        // Take the value out of the scratch column before calling its destructor.
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(detached.pop().unwrap());
        }));
        assert!(panic.is_err());
        assert!(detached.is_empty());
        assert_eq!(entities, [22]);
        assert_eq!(positions, [Position(22)]);
        assert_eq!(resources.len(), 1);
        assert!(!resources[0].0);
    }

    #[test]
    fn zero_sized_marker_with_drop_has_one_owner_per_row() {
        static DROPS: AtomicUsize = AtomicUsize::new(0);
        struct Marker;
        impl Drop for Marker {
            fn drop(&mut self) {
                DROPS.fetch_add(1, Ordering::Relaxed);
            }
        }
        assert_eq!(std::mem::size_of::<Marker>(), 0);
        let mut source = vec![Marker, Marker];
        let mut target = Vec::<Marker>::new();
        assert_eq!(source.move_row_to(0, &mut target), Ok(()));
        assert_eq!((source.len(), target.len()), (1, 1));
        assert_eq!(DROPS.load(Ordering::Relaxed), 0);
        drop(source);
        assert_eq!(DROPS.load(Ordering::Relaxed), 1);
        drop(target);
        assert_eq!(DROPS.load(Ordering::Relaxed), 2);
    }
}
