use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;

use super::{ComponentKey, SceneEntityId};

/// The collection constrained by a scene limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneLimit {
    Entities,
    ComponentsPerEntity,
    TotalComponents,
}

/// A document could not be constructed or edited.
#[derive(Debug)]
#[non_exhaustive]
pub enum SceneError {
    UnsupportedFormatVersion(u32),
    DuplicateEntity(SceneEntityId),
    InvalidHighWaterMark {
        last_entity_id: u32,
        greatest: SceneEntityId,
    },
    MissingEntity(SceneEntityId),
    DuplicateComponent {
        entity: SceneEntityId,
        key: ComponentKey,
    },
    InvalidComponentVersion {
        entity: SceneEntityId,
        key: ComponentKey,
    },
    EntityIdExhausted,
    ComponentCountOverflow,
    LimitExceeded {
        limit: SceneLimit,
        maximum: usize,
        entity: Option<SceneEntityId>,
    },
    ReservationFailed(TryReserveError),
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormatVersion(version) => {
                write!(f, "unsupported scene format version {version}")
            }
            Self::DuplicateEntity(entity) => {
                write!(f, "duplicate scene entity ID {}", entity.get())
            }
            Self::InvalidHighWaterMark {
                last_entity_id,
                greatest,
            } => write!(
                f,
                "last issued ID {last_entity_id} is below present entity ID {}",
                greatest.get()
            ),
            Self::MissingEntity(entity) => write!(f, "scene entity {} is absent", entity.get()),
            Self::DuplicateComponent { entity, key } => write!(
                f,
                "duplicate component {} on scene entity {}",
                key.as_str(),
                entity.get()
            ),
            Self::InvalidComponentVersion { entity, key } => write!(
                f,
                "component {} on scene entity {} has schema version zero",
                key.as_str(),
                entity.get()
            ),
            Self::EntityIdExhausted => f.write_str("scene entity IDs exhausted"),
            Self::ComponentCountOverflow => f.write_str("scene component count overflow"),
            Self::LimitExceeded {
                limit,
                maximum,
                entity,
            } => {
                let category = match limit {
                    SceneLimit::Entities => "entity",
                    SceneLimit::ComponentsPerEntity => "per-entity component",
                    SceneLimit::TotalComponents => "total component",
                };
                write!(f, "scene {category} limit {maximum} exceeded")?;
                if let Some(id) = entity {
                    write!(f, " on entity {}", id.get())?;
                }
                Ok(())
            }
            Self::ReservationFailed(error) => {
                write!(f, "could not reserve scene document storage: {error}")
            }
        }
    }
}

impl Error for SceneError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReservationFailed(error) => Some(error),
            _ => None,
        }
    }
}
