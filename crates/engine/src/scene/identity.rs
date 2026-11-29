use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;
use std::num::NonZeroU32;

/// A persistent identifier scoped to one authored scene document.
///
/// Independent documents can contain the same number. This type carries
/// no runtime entity index, generation or world identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SceneEntityId(NonZeroU32);

impl SceneEntityId {
    /// Construct an ID from a nonzero numeric value.
    pub const fn new(value: u32) -> Result<Self, InvalidSceneEntityId> {
        match NonZeroU32::new(value) {
            Some(value) => Ok(Self(value)),
            None => Err(InvalidSceneEntityId),
        }
    }

    /// Return the persistent numeric value.
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// Zero cannot identify a scene entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidSceneEntityId;

impl fmt::Display for InvalidSceneEntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("scene entity ID must be nonzero")
    }
}

impl Error for InvalidSceneEntityId {}

/// An owned, validated key with at least two dot-separated segments.
///
/// Segments contain lowercase ASCII letters, digits and underscores.
/// The first segment `gamorama5000` is reserved for engine schemas.
/// Syntax validation accepts that namespace. Future codec registration
/// is responsible for enforcing ownership.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentKey(String);

impl ComponentKey {
    pub const MAX_LEN: usize = 128;
    pub const ENGINE_NAMESPACE: &str = "gamorama5000";

    /// Validate and copy a key into owned storage.
    pub fn new(value: &str) -> Result<Self, ComponentKeyError> {
        Self::validate(value)?;
        let mut owned = String::new();
        owned
            .try_reserve_exact(value.len())
            .map_err(ComponentKeyError::ReservationFailed)?;
        owned.push_str(value);
        Ok(Self(owned))
    }

    /// Borrow the validated key text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn validate(value: &str) -> Result<(), ComponentKeyError> {
        if value.len() > Self::MAX_LEN {
            return Err(ComponentKeyError::TooLong(value.len()));
        }
        if !value.contains('.')
            || value.split('.').any(|segment| {
                segment.is_empty()
                    || !segment
                        .bytes()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_')
            })
        {
            return Err(ComponentKeyError::InvalidSyntax);
        }
        Ok(())
    }
}

impl TryFrom<String> for ComponentKey {
    type Error = ComponentKeyError;

    /// Validate an owned string, reusing its allocation on success.
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::validate(&value)?;
        Ok(Self(value))
    }
}

/// A component key could not be created.
#[derive(Debug)]
#[non_exhaustive]
pub enum ComponentKeyError {
    TooLong(usize),
    InvalidSyntax,
    ReservationFailed(TryReserveError),
}

impl fmt::Display for ComponentKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong(length) => write!(
                f,
                "component key is {length} bytes, maximum is {}",
                ComponentKey::MAX_LEN
            ),
            Self::InvalidSyntax => f.write_str("invalid namespaced component key"),
            Self::ReservationFailed(error) => write!(f, "could not store component key: {error}"),
        }
    }
}

impl Error for ComponentKeyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReservationFailed(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_ids_cover_nonzero_u32_in_numeric_order() {
        assert_eq!(SceneEntityId::new(0), Err(InvalidSceneEntityId));
        let min = SceneEntityId::new(1).unwrap();
        let max = SceneEntityId::new(u32::MAX).unwrap();
        assert_eq!((min.get(), max.get()), (1, u32::MAX));
        assert!(min < max);
    }

    #[test]
    fn keys_validate_segments_and_byte_limit() {
        for key in [
            "demo.health",
            "demo.enemy_target",
            "game.inventory.item",
            "a.0_",
            "gamorama5000.transform2d",
        ] {
            assert_eq!(ComponentKey::new(key).unwrap().as_str(), key);
        }
        for key in [
            "", "health", ".", ".health", "demo.", "a..b", "a.B", "a. b", "a.b\t", "a.å", "a.b-c",
        ] {
            assert!(
                matches!(
                    ComponentKey::new(key),
                    Err(ComponentKeyError::InvalidSyntax)
                ),
                "{key:?}"
            );
        }
        let mut boundary = format!("a.{}", "b".repeat(ComponentKey::MAX_LEN - 2));
        assert_eq!(ComponentKey::new(&boundary).unwrap().as_str(), boundary);
        boundary.push('b');
        assert!(
            matches!(ComponentKey::try_from(boundary), Err(ComponentKeyError::TooLong(n)) if n == ComponentKey::MAX_LEN + 1)
        );
    }
}
