use std::alloc::Layout;
use std::any::{Any, TypeId};
use std::collections::TryReserveError;

use super::component::Component;

/// Type erasure owns the vector header. Values remain inline in `Vec<T>`.
pub(super) trait ErasedColumn: Send + Sync {
    fn component_type(&self) -> TypeId;
    fn component_layout(&self) -> Layout;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn len(&self) -> usize;
    fn capacity(&self) -> usize;
    fn try_reserve(&mut self, additional: usize) -> Result<(), TryReserveError>;

    /// Called only after validating types, row and destination capacity.
    fn move_row_to(&mut self, row: usize, target: &mut dyn ErasedColumn);

    /// Remove the value from detached storage before invoking user Drop.
    fn drop_last(&mut self);
}

pub(super) fn make_column<T: Component>() -> Box<dyn ErasedColumn> {
    Box::new(Vec::<T>::new())
}

impl dyn ErasedColumn + '_ {
    pub(super) fn values<T: Component>(&self) -> &[T] {
        self.as_any()
            .downcast_ref::<Vec<T>>()
            .expect("column type matches registration")
    }

    pub(super) fn values_mut<T: Component>(&mut self) -> &mut Vec<T> {
        self.as_any_mut()
            .downcast_mut::<Vec<T>>()
            .expect("column type matches registration")
    }
}

impl<T: Component> ErasedColumn for Vec<T> {
    fn component_type(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn component_layout(&self) -> Layout {
        Layout::new::<T>()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn len(&self) -> usize {
        self.len()
    }

    fn capacity(&self) -> usize {
        self.capacity()
    }

    fn try_reserve(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.try_reserve(additional)
    }

    fn move_row_to(&mut self, row: usize, target: &mut dyn ErasedColumn) {
        let target = target.values_mut::<T>();
        assert!(
            target.len() < target.capacity(),
            "destination capacity was not reserved"
        );
        target.push(self.swap_remove(row));
    }

    fn drop_last(&mut self) {
        drop(self.pop().expect("detached column owns a pending value"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn typed_columns_are_contiguous_and_keep_alignment() {
        #[repr(align(32))]
        struct Aligned(u8);
        let mut a = make_column::<Aligned>();
        let mut b = make_column::<u64>();
        assert_ne!(a.component_type(), b.component_type());
        assert!(a.as_any().is::<Vec<Aligned>>());
        a.try_reserve(2).unwrap();
        b.try_reserve(1).unwrap();
        a.values_mut::<Aligned>().extend([Aligned(1), Aligned(2)]);
        b.values_mut().push(42_u64);
        let rows = a.values::<Aligned>();
        assert_eq!(rows.as_ptr() as usize % 32, 0);
        assert_eq!(rows[1].0, 2);
        assert_eq!(b.values::<u64>(), [42]);
        assert!(a.try_reserve(usize::MAX).is_err());
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn mismatched_transfer_cannot_remove_the_source_value() {
        let mut source = make_column::<String>();
        source.values_mut().push(String::from("retained"));
        let mut target = make_column::<u32>();
        target.try_reserve(1).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            source.move_row_to(0, target.as_mut());
        }));
        assert!(result.is_err());
        assert_eq!(source.values::<String>(), ["retained"]);
        assert_eq!(target.len(), 0);
    }

    #[test]
    fn move_preserves_ownership_and_swap_removes() {
        struct Owned(String, Arc<AtomicUsize>);
        impl Drop for Owned {
            fn drop(&mut self) {
                self.1.fetch_add(1, Ordering::Relaxed);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let mut source = make_column::<Owned>();
        let mut target = make_column::<Owned>();
        source
            .values_mut::<Owned>()
            .extend(["first", "second"].map(|s| Owned(s.into(), drops.clone())));
        let pointer = source.values::<Owned>()[0].0.as_ptr();
        target.try_reserve(1).unwrap();
        source.move_row_to(0, target.as_mut());
        assert_eq!(source.values::<Owned>()[0].0, "second");
        assert_eq!(target.values::<Owned>()[0].0.as_ptr(), pointer);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        target.drop_last();
        assert_eq!(target.len(), 0);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        drop(source);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn zero_sized_values_have_rows_and_destructors() {
        static DROPS: AtomicUsize = AtomicUsize::new(0);
        struct Marker;
        impl Drop for Marker {
            fn drop(&mut self) {
                DROPS.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut source = make_column::<Marker>();
        let mut target = make_column::<Marker>();
        source.values_mut::<Marker>().extend([Marker, Marker]);
        target.try_reserve(1).unwrap();
        source.move_row_to(0, target.as_mut());
        assert_eq!((source.len(), target.len()), (1, 1));
        assert_eq!(target.capacity() * size_of::<Marker>(), 0);
        assert_eq!(DROPS.load(Ordering::Relaxed), 0);
        drop(source);
        target.drop_last();
        assert_eq!(DROPS.load(Ordering::Relaxed), 2);
    }
}
