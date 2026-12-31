use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;

use crate::ecs::{EntityError, RegistrationError};
use crate::scene::{ComponentKey, SceneEntityId, SceneError};

use super::{MissingEntityReference, UnmappedEntityReference};

/// A codec declaration was rejected before registration.
#[derive(Debug)]
#[non_exhaustive]
pub enum CodecRegistrationError {
    InvalidVersion {
        key: ComponentKey,
    },
    ReservedNamespace {
        key: ComponentKey,
    },
    DuplicateKey {
        key: ComponentKey,
    },
    DuplicateType {
        key: ComponentKey,
        registered_as: ComponentKey,
    },
    ReservationFailed {
        key: ComponentKey,
        source: TryReserveError,
    },
}

impl fmt::Display for CodecRegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersion { key } => {
                write!(f, "codec {} has schema version zero", key.as_str())
            }
            Self::ReservedNamespace { key } => write!(
                f,
                "codec {} uses the reserved engine namespace",
                key.as_str()
            ),
            Self::DuplicateKey { key } => {
                write!(f, "codec key {} is already registered", key.as_str())
            }
            Self::DuplicateType { key, registered_as } => write!(
                f,
                "cannot register codec {} because its component type is already registered as {}",
                key.as_str(),
                registered_as.as_str(),
            ),
            Self::ReservationFailed { key, source } => write!(
                f,
                "could not reserve storage for codec {}: {source}",
                key.as_str()
            ),
        }
    }
}

impl Error for CodecRegistrationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReservationFailed { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// An application decoder could not reconstruct a component.
#[derive(Debug)]
#[non_exhaustive]
pub enum DecodeError {
    InvalidPayload {
        message: String,
        source: Option<Box<dyn Error>>,
    },
    MissingReference(MissingEntityReference),
}

impl DecodeError {
    /// Report malformed component data with an application-specific message.
    pub fn invalid_payload(message: impl Into<String>) -> Self {
        Self::InvalidPayload {
            message: message.into(),
            source: None,
        }
    }

    /// Report malformed data and retain a parser or other application error.
    pub fn invalid_payload_with_source(
        message: impl Into<String>,
        source: impl Error + 'static,
    ) -> Self {
        Self::InvalidPayload {
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }
}

impl From<MissingEntityReference> for DecodeError {
    fn from(error: MissingEntityReference) -> Self {
        Self::MissingReference(error)
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPayload { message, source } => {
                write!(f, "invalid component payload: {message}")?;
                if let Some(source) = source {
                    write!(f, ": {source}")?;
                }
                Ok(())
            }
            Self::MissingReference(error) => error.fmt(f),
        }
    }
}

impl Error for DecodeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidPayload { source, .. } => source.as_deref(),
            Self::MissingReference(error) => Some(error),
        }
    }
}

/// An application encoder could not serialize a runtime component into a payload.
#[derive(Debug)]
#[non_exhaustive]
pub enum EncodeError {
    InvalidValue {
        message: String,
        source: Option<Box<dyn Error>>,
    },
    UnmappedReference(UnmappedEntityReference),
}

impl EncodeError {
    /// Report an unencodable component value with an application-specific message.
    pub fn invalid_value(message: impl Into<String>) -> Self {
        Self::InvalidValue {
            message: message.into(),
            source: None,
        }
    }

    /// Report an unencodable component value and retain an underlying error.
    pub fn invalid_value_with_source(
        message: impl Into<String>,
        source: impl Error + 'static,
    ) -> Self {
        Self::InvalidValue {
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }
}

impl From<UnmappedEntityReference> for EncodeError {
    fn from(error: UnmappedEntityReference) -> Self {
        Self::UnmappedReference(error)
    }
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidValue { message, source } => {
                write!(f, "unencodable component value: {message}")?;
                if let Some(source) = source {
                    write!(f, ": {source}")?;
                }
                Ok(())
            }
            Self::UnmappedReference(error) => error.fmt(f),
        }
    }
}

impl Error for EncodeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidValue { source, .. } => source.as_deref(),
            Self::UnmappedReference(error) => Some(error),
        }
    }
}

/// Failure while capturing a runtime ECS/physics scene back into a [`SceneDocument`].
#[derive(Debug)]
#[non_exhaustive]
pub enum SceneEncodeError {
    Codec(SceneCodecError),
    Document(SceneError),
}

impl fmt::Display for SceneEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(error) => write!(f, "encoding scene component: {error}"),
            Self::Document(error) => write!(f, "assembling encoded scene document: {error}"),
        }
    }
}

impl Error for SceneEncodeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Codec(error) => Some(error),
            Self::Document(error) => Some(error),
        }
    }
}

/// The failed phase and reason for a scene codec operation.
#[derive(Debug)]
#[non_exhaustive]
pub enum SceneCodecErrorKind {
    UnknownCodec,
    UnsupportedVersion { expected: u32 },
    ComponentRegistration(RegistrationError),
    Decode(DecodeError),
    Encode(EncodeError),
    TargetAccess(EntityError),
    ReconstructionConflict,
    ComponentInsertion(EntityError),
}

impl fmt::Display for SceneCodecErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCodec => f.write_str("no component codec is registered"),
            Self::UnsupportedVersion { expected } => {
                write!(f, "unsupported schema version, expected {expected}")
            }
            Self::ComponentRegistration(error) => {
                write!(f, "ECS component registration failed: {error}")
            }
            Self::Decode(error) => write!(f, "decoding failed: {error}"),
            Self::Encode(error) => write!(f, "encoding failed: {error}"),
            Self::TargetAccess(error) => {
                write!(f, "could not inspect reconstruction target: {error}")
            }
            Self::ReconstructionConflict => {
                f.write_str("reconstruction target already has this component")
            }
            Self::ComponentInsertion(error) => write!(f, "ECS component insertion failed: {error}"),
        }
    }
}

/// A schema, decoding or reconstruction error with authored context.
#[derive(Debug)]
#[non_exhaustive]
pub struct SceneCodecError {
    /// The authored entity, when an operation belongs to a specific record.
    pub entity: Option<SceneEntityId>,
    pub key: ComponentKey,
    /// The version supplied by the authored record or the schema being registered.
    pub version: u32,
    pub kind: SceneCodecErrorKind,
}

impl fmt::Display for SceneCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(entity) = self.entity {
            write!(f, "scene entity {}, ", entity.get())?;
        }
        write!(
            f,
            "component {} version {}: {}",
            self.key.as_str(),
            self.version,
            self.kind
        )
    }
}

impl Error for SceneCodecError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.kind {
            SceneCodecErrorKind::ComponentRegistration(error) => Some(error),
            SceneCodecErrorKind::Decode(error) => Some(error),
            SceneCodecErrorKind::Encode(error) => Some(error),
            SceneCodecErrorKind::TargetAccess(error)
            | SceneCodecErrorKind::ComponentInsertion(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_message_and_source_survive_context() {
        let parse = "invalid".parse::<u32>().unwrap_err();
        let error = SceneCodecError {
            entity: Some(SceneEntityId::new(3).unwrap()),
            key: ComponentKey::new("demo.health").unwrap(),
            version: 1,
            kind: SceneCodecErrorKind::Decode(DecodeError::invalid_payload_with_source(
                "health must be an unsigned number",
                parse,
            )),
        };
        assert!(
            error
                .to_string()
                .contains("scene entity 3, component demo.health version 1")
        );
        assert!(
            error
                .to_string()
                .contains("health must be an unsigned number")
        );
        assert!(
            error
                .source()
                .unwrap()
                .source()
                .unwrap()
                .is::<std::num::ParseIntError>()
        );
    }
}
