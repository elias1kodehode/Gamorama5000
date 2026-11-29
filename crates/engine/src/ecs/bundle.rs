use std::any::{TypeId, type_name};
use std::slice::Iter;

use super::EntityError;
use super::archetype::Archetype;
use super::component::{Component, ComponentId, ComponentRegistry};

const MAX_BUNDLE_LEN: usize = 8;
type RequestedType = (TypeId, &'static str);

/// An empty tuple or a tuple of one through eight distinct components.
///
/// Use `()` for an empty entity and `(value,)` for one component. The engine
/// supplies all implementations to preserve registration and row invariants.
///
/// ```compile_fail
/// use gamorama5000_engine::ecs::Bundle;
/// struct CustomBundle;
/// impl Bundle for CustomBundle {}
/// ```
pub trait Bundle: sealed::Sealed {}

impl<T: sealed::Sealed> Bundle for T {}

pub(super) fn components<B: Bundle>(
    registry: &ComponentRegistry,
) -> Result<([ComponentId; MAX_BUNDLE_LEN], usize), EntityError> {
    let mut requested = [(TypeId::of::<()>(), ""); MAX_BUNDLE_LEN];
    let len = B::types(&mut requested);
    let mut ids = [ComponentId(0); MAX_BUNDLE_LEN];
    for (id, (type_id, name)) in ids[..len].iter_mut().zip(requested) {
        *id = registry.id(type_id, name)?;
    }
    Ok((ids, len))
}

pub(super) fn append<B: Bundle>(bundle: B, table: &mut Archetype, ids: &[ComponentId]) {
    bundle.append(&mut sealed::Row {
        table,
        ids: ids.iter(),
    });
}

mod sealed {
    use super::*;

    pub trait Sealed: 'static {
        fn types(output: &mut [RequestedType; MAX_BUNDLE_LEN]) -> usize;
        fn append(self, row: &mut Row<'_>);
    }

    pub struct Row<'a> {
        pub(super) table: &'a mut Archetype,
        pub(super) ids: Iter<'a, ComponentId>,
    }

    impl Row<'_> {
        pub(super) fn push<T: Component>(&mut self, value: T) {
            let id = *self
                .ids
                .next()
                .expect("each sealed bundle value has a component ID");
            let index = self
                .table
                .column_index(id)
                .expect("bundle matches the destination signature");
            let column = self.table.columns[index].values_mut::<T>();
            debug_assert!(column.len() < column.capacity());
            column.push(value);
        }
    }
}

impl sealed::Sealed for () {
    fn types(_: &mut [RequestedType; MAX_BUNDLE_LEN]) -> usize {
        0
    }
    fn append(self, _: &mut sealed::Row<'_>) {}
}

macro_rules! tuple_bundle {
    ($($ty:ident $value:ident),+) => {
        impl<$($ty: Component),+> sealed::Sealed for ($($ty,)+) {
            fn types(output: &mut [RequestedType; MAX_BUNDLE_LEN]) -> usize {
                let types = [$( (TypeId::of::<$ty>(), type_name::<$ty>()), )+];
                output[..types.len()].copy_from_slice(&types);
                types.len()
            }

            fn append(self, row: &mut sealed::Row<'_>) {
                let ($($value,)+) = self;
                $(row.push($value);)+
            }
        }
    };
}

tuple_bundle!(A a);
tuple_bundle!(A a, B b);
tuple_bundle!(A a, B b, C c);
tuple_bundle!(A a, B b, C c, D d);
tuple_bundle!(A a, B b, C c, D d, E e);
tuple_bundle!(A a, B b, C c, D d, E e, F f);
tuple_bundle!(A a, B b, C c, D d, E e, F f, G g);
tuple_bundle!(A a, B b, C c, D d, E e, F f, G g, H h);
