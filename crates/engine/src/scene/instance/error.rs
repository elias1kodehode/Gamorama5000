use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;

use crate::ecs::{EntityError, WorldCreationError};
use crate::scene::{SceneCodecError, SceneEntityId};

/// The failed phase of staged scene construction.
#[derive(Debug)]
#[non_exhaustive]
pub enum SceneInstantiationError {
    /// An authored key or version was incompatible with the registry.
    SchemaPreflight(SceneCodecError),
    /// A distinct runtime world could not be created.
    WorldCreation(WorldCreationError),
    /// The authored bindings could not be reserved.
    BindingReservation(TryReserveError),
    /// A codec's runtime component type could not be registered.
    ComponentRegistration(SceneCodecError),
    /// The loader could not spawn an empty runtime entity for an authored row.
    EntitySpawn {
        entity: SceneEntityId,
        source: EntityError,
    },
    /// Decoding or inserting an authored component failed.
    ComponentReconstruction(SceneCodecError),
}

impl fmt::Display for SceneInstantiationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SchemaPreflight(error) => write!(f, "scene schema preflight failed: {error}"),
            Self::WorldCreation(error) => write!(f, "could not create staging world: {error}"),
            Self::BindingReservation(error) => {
                write!(f, "could not reserve scene bindings: {error}")
            }
            Self::ComponentRegistration(error) => {
                write!(f, "could not register scene component types: {error}")
            }
            Self::EntitySpawn { entity, source } => {
                write!(f, "could not spawn scene entity {}: {source}", entity.get())
            }
            Self::ComponentReconstruction(error) => {
                write!(f, "could not reconstruct scene component: {error}")
            }
        }
    }
}

impl Error for SceneInstantiationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(match self {
            Self::SchemaPreflight(error)
            | Self::ComponentRegistration(error)
            | Self::ComponentReconstruction(error) => error,
            Self::WorldCreation(error) => error,
            Self::BindingReservation(error) => error,
            Self::EntitySpawn { source, .. } => source,
        })
    }
}
