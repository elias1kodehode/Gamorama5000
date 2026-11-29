use std::any::{Any, TypeId, type_name};
use std::error::Error;
use std::fmt;
use std::marker::PhantomData;
use std::slice::{Iter, IterMut};

use super::archetype::Archetype;
use super::column::ErasedColumn;
use super::component::{Component, ComponentId, ComponentRegistry};
use super::entity::{Entity, LocalEntity, WorldToken};

/// Declare shared access to component `T` in a query tuple.
pub struct Read<T: Component>(PhantomData<fn() -> T>);

/// Declare exclusive access to component `T` in a query tuple.
pub struct Write<T: Component>(PhantomData<fn() -> T>);

/// A query declaration rejected before any row is visited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QueryError {
    /// This world has no registration for the component.
    UnregisteredComponent(&'static str),
    /// The tuple requests the same component twice for shared access.
    DuplicateRead(&'static str),
    /// The tuple requests the same component twice for exclusive access.
    DuplicateWrite(&'static str),
    /// The tuple requests shared and exclusive access to one component.
    ReadWriteConflict(&'static str),
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnregisteredComponent(name) => write!(f, "component is not registered: {name}"),
            Self::DuplicateRead(name) => write!(f, "query reads the same component twice: {name}"),
            Self::DuplicateWrite(name) => {
                write!(f, "query writes the same component twice: {name}")
            }
            Self::ReadWriteConflict(name) => {
                write!(f, "query reads and writes one component: {name}")
            }
        }
    }
}

impl Error for QueryError {}

/// A nonempty tuple of one through eight [`Read`] or [`Write`] declarations.
///
/// The engine supplies all implementations. Use `(Read<T>,)` for one component.
pub trait Query: sealed::Tuple {
    /// The component references passed to one callback, in declaration order.
    type Item<'row>;
}

/// A [`Query`] tuple containing only [`Read`] declarations.
pub trait ReadQuery: Query + sealed::SharedTuple {}

impl<Q: Query + sealed::SharedTuple> ReadQuery for Q {}

pub(super) fn run<Q, F>(
    registry: &ComponentRegistry,
    tables: &mut [Archetype],
    world: WorldToken,
    callback: F,
) -> Result<usize, QueryError>
where
    Q: Query,
    F: for<'row> FnMut(Entity, Q::Item<'row>),
{
    Q::run(
        sealed::Exclusive {
            registry,
            tables,
            world,
        },
        callback,
    )
}

pub(super) fn run_read<Q, F>(
    registry: &ComponentRegistry,
    tables: &[Archetype],
    world: WorldToken,
    callback: F,
) -> Result<usize, QueryError>
where
    Q: ReadQuery,
    F: for<'row> FnMut(Entity, Q::Item<'row>),
{
    Q::run_read(
        sealed::Shared {
            registry,
            tables,
            world,
        },
        callback,
    )
}

mod sealed {
    use super::*;

    pub struct Exclusive<'a> {
        pub(super) registry: &'a ComponentRegistry,
        pub(super) tables: &'a mut [Archetype],
        pub(super) world: WorldToken,
    }

    pub struct Shared<'a> {
        pub(super) registry: &'a ComponentRegistry,
        pub(super) tables: &'a [Archetype],
        pub(super) world: WorldToken,
    }

    pub trait Tuple {
        fn run<F>(access: Exclusive<'_>, callback: F) -> Result<usize, QueryError>
        where
            Self: Query,
            F: for<'row> FnMut(Entity, Self::Item<'row>);
    }

    pub trait SharedTuple: Tuple {
        fn run_read<F>(access: Shared<'_>, callback: F) -> Result<usize, QueryError>
        where
            Self: ReadQuery,
            F: for<'row> FnMut(Entity, Self::Item<'row>);
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Read,
    Write,
}

pub struct Declaration {
    type_id: TypeId,
    name: &'static str,
    mode: Mode,
}

pub trait Access {
    type Item<'row>;
    type Rows<'table>: ExactSizeIterator<Item = Self::Item<'table>>;

    fn declaration() -> Declaration;
    fn bind(column: &mut dyn Any) -> Self::Rows<'_>;
}

trait SharedAccess: Access {
    fn bind_shared(column: &dyn Any) -> Self::Rows<'_>;
}

impl<T: Component> Access for Read<T> {
    type Item<'row> = &'row T;
    type Rows<'table> = Iter<'table, T>;

    fn declaration() -> Declaration {
        Declaration {
            type_id: TypeId::of::<T>(),
            name: type_name::<T>(),
            mode: Mode::Read,
        }
    }

    fn bind(column: &mut dyn Any) -> Self::Rows<'_> {
        Self::bind_shared(column)
    }
}

impl<T: Component> SharedAccess for Read<T> {
    fn bind_shared(column: &dyn Any) -> Self::Rows<'_> {
        column
            .downcast_ref::<Vec<T>>()
            .expect("query column matches the declared component type")
            .iter()
    }
}

impl<T: Component> Access for Write<T> {
    type Item<'row> = &'row mut T;
    type Rows<'table> = IterMut<'table, T>;

    fn declaration() -> Declaration {
        Declaration {
            type_id: TypeId::of::<T>(),
            name: type_name::<T>(),
            mode: Mode::Write,
        }
    }

    fn bind(column: &mut dyn Any) -> Self::Rows<'_> {
        column
            .downcast_mut::<Vec<T>>()
            .expect("query column matches the declared component type")
            .iter_mut()
    }
}

fn resolve<const N: usize>(
    registry: &ComponentRegistry,
    declarations: [Declaration; N],
) -> Result<[ComponentId; N], QueryError> {
    let mut ids = [ComponentId(0); N];
    for (index, declaration) in declarations.iter().enumerate() {
        let id = registry
            .registered_id(declaration.type_id)
            .ok_or(QueryError::UnregisteredComponent(declaration.name))?;
        if let Some(previous) = ids[..index].iter().position(|&other| other == id) {
            let name = declaration.name;
            return Err(match (declarations[previous].mode, declaration.mode) {
                (Mode::Read, Mode::Read) => QueryError::DuplicateRead(name),
                (Mode::Write, Mode::Write) => QueryError::DuplicateWrite(name),
                _ => QueryError::ReadWriteConflict(name),
            });
        }
        ids[index] = id;
    }
    Ok(ids)
}

fn matching_columns<const N: usize>(
    table: &Archetype,
    ids: [ComponentId; N],
) -> Option<[usize; N]> {
    if table.rows.is_empty() {
        return None;
    }
    let mut indices = [0; N];
    for (index, id) in indices.iter_mut().zip(ids) {
        *index = table.column_index(id)?;
    }
    Some(indices)
}

fn borrow_columns_mut<const N: usize>(
    columns: &mut [Box<dyn ErasedColumn>],
    indices: [usize; N],
) -> [&mut Box<dyn ErasedColumn>; N] {
    columns
        .get_disjoint_mut(indices)
        .expect("validated query binds distinct existing columns")
}

fn checked_rows<I: ExactSizeIterator>(rows: I, expected: usize) -> I {
    assert_eq!(
        rows.len(),
        expected,
        "query column length matches row count"
    );
    rows
}

fn bind_column_mut<A: Access>(column: &mut dyn ErasedColumn, row_count: usize) -> A::Rows<'_> {
    checked_rows(A::bind(column.as_any_mut()), row_count)
}

fn visit_rows<I: Iterator>(
    rows: &[LocalEntity],
    columns: I,
    world: WorldToken,
    mut callback: impl FnMut(Entity, I::Item),
) {
    for (&local, components) in rows.iter().zip(columns) {
        callback(Entity::from_local(world, local), components);
    }
}

// Generate both the right-nested zip and the corresponding row pattern.
macro_rules! zip_columns {
    ($first:ident) => { $first };
    ($first:ident, $($rest:ident),+) => { $first.zip(zip_columns!($($rest),+)) };
}

macro_rules! zip_pattern {
    ($first:ident) => { $first };
    ($first:ident, $($rest:ident),+) => { ($first, zip_pattern!($($rest),+)) };
}

macro_rules! query_tuple {
    ($($access:ident $column:ident),+) => {
        impl<$($access: Access),+> Query for ($($access,)+) {
            type Item<'row> = ($($access::Item<'row>,)+);
        }

        impl<$($access: Access),+> sealed::Tuple for ($($access,)+) {
            fn run<Callback>(access: sealed::Exclusive<'_>, mut callback: Callback) -> Result<usize, QueryError>
            where
                Callback: for<'row> FnMut(Entity, <Self as Query>::Item<'row>),
            {
                let ids = resolve(access.registry, [$($access::declaration()),+])?;
                let mut visited = 0;
                for table in access.tables {
                    let Some(indices) = matching_columns(table, ids) else {
                        continue;
                    };
                    let [$($column),+] = borrow_columns_mut(&mut table.columns, indices);
                    let rows = &table.rows;
                    $(
                        let $column = bind_column_mut::<$access>($column.as_mut(), rows.len());
                    )+
                    visit_rows(rows, zip_columns!($($column),+), access.world,
                        |entity, zip_pattern!($($column),+)| callback(entity, ($($column,)+)));
                    visited += rows.len();
                }
                Ok(visited)
            }
        }

        impl<$($access: SharedAccess),+> sealed::SharedTuple for ($($access,)+) {
            fn run_read<Callback>(access: sealed::Shared<'_>, mut callback: Callback) -> Result<usize, QueryError>
            where
                Callback: for<'row> FnMut(Entity, <Self as Query>::Item<'row>),
            {
                let ids = resolve(access.registry, [$($access::declaration()),+])?;
                let mut visited = 0;
                for table in access.tables {
                    let Some(indices) = matching_columns(table, ids) else {
                        continue;
                    };
                    let columns = &table.columns;
                    let [$($column),+] = indices.map(|index| &columns[index]);
                    let rows = &table.rows;
                    $(
                        let $column = checked_rows($access::bind_shared($column.as_any()), rows.len());
                    )+
                    visit_rows(rows, zip_columns!($($column),+), access.world,
                        |entity, zip_pattern!($($column),+)| callback(entity, ($($column,)+)));
                    visited += rows.len();
                }
                Ok(visited)
            }
        }
    };
}

query_tuple!(A a);
query_tuple!(A a, B b);
query_tuple!(A a, B b, C c);
query_tuple!(A a, B b, C c, D d);
query_tuple!(A a, B b, C c, D d, E e);
query_tuple!(A a, B b, C c, D d, E e, F f);
query_tuple!(A a, B b, C c, D d, E e, F f, G g);
query_tuple!(A a, B b, C c, D d, E e, F f, G g, H h);

#[cfg(test)]
mod observations;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::World;
    use crate::ecs::archetype::Archetypes;

    #[test]
    fn safely_binds_two_writes_and_two_reads_in_query_order() {
        let mut registry = ComponentRegistry::default();
        registry.register::<u32>().unwrap();
        registry.register::<i8>().unwrap();
        registry.register::<String>().unwrap();
        registry.register::<u16>().unwrap();
        let ids = resolve(
            &registry,
            [
                Read::<u16>::declaration(),
                Write::<String>::declaration(),
                Read::<i8>::declaration(),
                Write::<u32>::declaration(),
            ],
        )
        .unwrap();
        let mut signature = ids;
        let mut tables = Archetypes::default();
        let table = tables.resolve(&mut signature, &registry).unwrap();
        let table = tables.get_mut(table);
        table.columns[0].values_mut::<u32>().push(10);
        table.columns[1].values_mut::<i8>().push(2);
        table.columns[2].values_mut::<String>().push("hello".into());
        table.columns[3].values_mut::<u16>().push(3);

        let indices = ids.map(|id| table.column_index(id).unwrap());
        let [words, strings, bytes, numbers] = borrow_columns_mut(&mut table.columns, indices);
        let words = Read::<u16>::bind(words.as_any_mut());
        let strings = Write::<String>::bind(strings.as_any_mut());
        let bytes = Read::<i8>::bind(bytes.as_any_mut());
        let numbers = Write::<u32>::bind(numbers.as_any_mut());
        for (word, (string, (byte, number))) in words.zip(strings.zip(bytes.zip(numbers))) {
            *number += u32::from(*word) + *byte as u32;
            string.push('!');
        }
        assert_eq!(table.columns[0].values::<u32>(), &[15]);
        assert_eq!(table.columns[2].values::<String>(), &["hello!"]);
    }

    #[test]
    fn public_queries_bind_and_visit_matching_rows() {
        let mut world = World::try_new().unwrap();
        world.register::<i32>().unwrap();
        world.register::<String>().unwrap();
        let entity = world.spawn((String::from("original"), 3_i32)).unwrap();
        world.spawn((0_i32,)).unwrap();
        let visits = world
            .for_each::<(Write<String>, Read<i32>), _>(|id, (name, value)| {
                assert_eq!(id, entity);
                name.push_str(&value.to_string());
            })
            .unwrap();
        assert_eq!(visits, 1);
        let shared = &world;
        let visits = shared
            .for_each_read::<(Read<i32>, Read<String>), _>(|id, (value, name)| {
                assert_eq!(id, entity);
                assert_eq!((*value, name.as_str()), (3, "original3"));
            })
            .unwrap();
        assert_eq!(visits, 1);
    }
}
