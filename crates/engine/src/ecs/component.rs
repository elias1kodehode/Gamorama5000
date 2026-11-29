use std::any::{Any, TypeId, type_name};
use std::collections::{HashMap, TryReserveError};
use std::error::Error;
use std::fmt;
use std::mem::{align_of, size_of};

/// A game or subsystem type eligible for storage in a world.
///
/// Compatible types implement this trait automatically. A component may own
/// resources and need not be Copy, Clone, or Default. The Any bound requires
/// that the type contain no non-static borrowed data.
pub trait Component: Any + Send + Sync {}

impl<T: Any + Send + Sync> Component for T {}

/// Failure to record a new component type in a world.
#[derive(Debug)]
#[non_exhaustive]
pub enum RegistrationError {
    /// The next registration would exceed the runtime component ID range.
    CapacityExhausted,
    /// A standard collection could not reserve space. No registration was added.
    ReservationFailed(TryReserveError),
}

impl fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapacityExhausted => f.write_str("component registration capacity exhausted"),
            Self::ReservationFailed(error) => {
                write!(f, "could not reserve component registry space: {error}")
            }
        }
    }
}

impl Error for RegistrationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReservationFailed(error) => Some(error),
            Self::CapacityExhausted => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ComponentId(u32);

// 007B.2 will add a typed column factory to this descriptor and read its
// metadata when binding columns. Registration currently writes the metadata.
#[derive(Debug, PartialEq, Eq)]
struct ComponentDescriptor {
    type_id: TypeId,
    name: &'static str,
    size: usize,
    alignment: usize,
}

#[derive(Default)]
pub(super) struct ComponentRegistry {
    by_type: HashMap<TypeId, ComponentId>,
    descriptors: Vec<ComponentDescriptor>,
}

impl ComponentRegistry {
    pub(super) fn register<T: Component>(&mut self) -> Result<(), RegistrationError> {
        self.register_with::<T>(u32::MAX as usize, 1).map(|_| ())
    }

    #[cfg(test)]
    pub(super) fn registered_count(&self) -> usize {
        self.descriptors.len()
    }

    // The parameters let tests exercise ID exhaustion and a real reserve error
    // at a bounded size. The public path reserves exactly one new entry.
    fn register_with<T: Component>(
        &mut self,
        limit: usize,
        index_additional: usize,
    ) -> Result<ComponentId, RegistrationError> {
        let type_id = TypeId::of::<T>();
        if let Some(&id) = self.by_type.get(&type_id) {
            return Ok(id);
        }

        let len = self.descriptors.len();
        if len >= limit {
            return Err(RegistrationError::CapacityExhausted);
        }
        let id = ComponentId(u32::try_from(len).map_err(|_| RegistrationError::CapacityExhausted)?);
        self.descriptors
            .try_reserve(1)
            .map_err(RegistrationError::ReservationFailed)?;
        self.by_type
            .try_reserve(index_additional.max(1))
            .map_err(RegistrationError::ReservationFailed)?;
        self.descriptors.push(ComponentDescriptor {
            type_id,
            name: type_name::<T>(),
            size: size_of::<T>(),
            alignment: align_of::<T>(),
        });
        self.by_type.insert(type_id, id);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: usize = u32::MAX as usize;

    #[test]
    fn ids_are_idempotent_distinct_and_ordered_per_registry() {
        mod first {
            pub struct Marker;
        }
        mod second {
            pub struct Marker;
        }
        let mut first = ComponentRegistry::default();
        let mut second = ComponentRegistry::default();
        assert_eq!(
            first.register_with::<first::Marker>(LIMIT, 1).unwrap(),
            ComponentId(0)
        );
        assert_eq!(
            first.register_with::<second::Marker>(LIMIT, 1).unwrap(),
            ComponentId(1)
        );
        assert_eq!(
            first.register_with::<first::Marker>(LIMIT, 1).unwrap(),
            ComponentId(0)
        );
        assert_eq!(
            second.register_with::<second::Marker>(LIMIT, 1).unwrap(),
            ComponentId(0)
        );
        assert_eq!(
            second.register_with::<first::Marker>(LIMIT, 1).unwrap(),
            ComponentId(1)
        );
        assert_eq!((first.descriptors.len(), second.descriptors.len()), (2, 2));
    }

    #[test]
    fn supports_owned_types_and_records_layout() {
        struct Owned(String);
        impl Drop for Owned {
            fn drop(&mut self) {
                self.0.clear();
            }
        }
        #[repr(align(32))]
        struct AlignedZst;

        let mut registry = ComponentRegistry::default();
        registry.register::<Owned>().unwrap();
        registry.register::<AlignedZst>().unwrap();
        assert_eq!(
            registry.descriptors[0],
            ComponentDescriptor {
                type_id: TypeId::of::<Owned>(),
                name: type_name::<Owned>(),
                size: size_of::<Owned>(),
                alignment: align_of::<Owned>(),
            }
        );
        assert_eq!(
            registry.descriptors[1],
            ComponentDescriptor {
                type_id: TypeId::of::<AlignedZst>(),
                name: type_name::<AlignedZst>(),
                size: 0,
                alignment: 32,
            }
        );
    }

    #[test]
    fn registration_errors_preserve_ids_and_descriptors() {
        let mut registry = ComponentRegistry::default();
        registry.register::<u32>().unwrap();
        let existing = registry.by_type.clone();
        assert!(matches!(
            registry.register_with::<u64>(1, 1),
            Err(RegistrationError::CapacityExhausted)
        ));
        // Descriptor reservation succeeds before the hash-map capacity overflow.
        let error = registry
            .register_with::<u64>(LIMIT, usize::MAX)
            .unwrap_err();
        assert!(matches!(error, RegistrationError::ReservationFailed(_)));
        assert!(error.source().is_some());
        assert_eq!(registry.by_type, existing);
        assert_eq!(registry.descriptors.len(), 1);
        assert_eq!(registry.descriptors[0].type_id, TypeId::of::<u32>());
        // Previously registered types succeed without allocating at the limit.
        assert_eq!(
            registry.register_with::<u32>(1, usize::MAX).unwrap(),
            ComponentId(0)
        );
        assert_eq!(
            registry.register_with::<u64>(LIMIT, 1).unwrap(),
            ComponentId(1)
        );
    }

    #[test]
    fn registry_layout_observation() {
        for (name, bytes, alignment) in [
            (
                "ComponentId",
                size_of::<ComponentId>(),
                align_of::<ComponentId>(),
            ),
            (
                "ComponentDescriptor",
                size_of::<ComponentDescriptor>(),
                align_of::<ComponentDescriptor>(),
            ),
        ] {
            println!("{name} {bytes} bytes, alignment {alignment}");
        }
    }
}
