use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::str::Utf8Error;

use crate::scene::{
    ComponentKeyError, InvalidSceneEntityId, SceneEntityId, SceneError, SceneLimit,
};

/// Input record positions and an authored ID if its field was read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JsonRecordLocation {
    /// Zero-based index in the input entity array.
    pub entity_index: Option<usize>,
    /// Zero-based index in the input component array.
    pub component_index: Option<usize>,
    pub entity: Option<SceneEntityId>,
    /// The structural field being decoded, if known.
    pub field: Option<&'static str>,
}

/// Why parsing did not produce authored records.
#[derive(Debug)]
#[non_exhaustive]
pub enum JsonParseIssue {
    Malformed,
    InvalidStructure,
    DuplicateProperty(String),
    DepthLimit { maximum: usize, observed: usize },
    CollectionLimit { limit: SceneLimit, maximum: usize },
    InvalidEntityId(InvalidSceneEntityId),
    InvalidComponentKey(ComponentKeyError),
    RecordAllocation(SceneError),
}

impl fmt::Display for JsonParseIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed JSON"),
            Self::InvalidStructure => f.write_str("invalid scene JSON structure"),
            Self::DuplicateProperty(key) => write!(f, "duplicate JSON property {key:?}"),
            Self::DepthLimit { maximum, observed } => {
                write!(f, "JSON depth {observed} exceeds limit {maximum}")
            }
            Self::CollectionLimit { limit, maximum } => {
                write!(f, "scene collection {limit:?} exceeds limit {maximum}")
            }
            Self::InvalidEntityId(error) => error.fmt(f),
            Self::InvalidComponentKey(error) => error.fmt(f),
            Self::RecordAllocation(error) => error.fmt(f),
        }
    }
}

/// The filesystem operation that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JsonFileOperation {
    Open,
    Read,
    CreateTemporary,
    Write,
    Flush,
    Sync,
    Replace,
    PublishNew,
}

/// A failure while reading or writing an authored JSON scene.
#[derive(Debug)]
#[non_exhaustive]
pub enum JsonSceneError {
    UnsupportedNumberConfiguration,
    DepthConfiguration {
        requested: usize,
        maximum: usize,
    },
    InputLimit {
        maximum: usize,
        observed_at_least: usize,
    },
    InputReservation(TryReserveError),
    OutputLimit {
        maximum: usize,
        observed_at_least: usize,
    },
    OutputDepth {
        maximum: usize,
        observed: usize,
        entity: Option<SceneEntityId>,
    },
    InvalidUtf8(Utf8Error),
    Parse {
        issue: JsonParseIssue,
        location: JsonRecordLocation,
        source: serde_json::Error,
    },
    Document(SceneError),
    Serialization(serde_json::Error),
    File {
        operation: JsonFileOperation,
        path: PathBuf,
        /// The adjacent file, when relevant to the failed operation.
        temporary: Option<PathBuf>,
        source: io::Error,
    },
    AtPath {
        path: PathBuf,
        source: Box<JsonSceneError>,
    },
}

impl fmt::Display for JsonSceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedNumberConfiguration => {
                f.write_str("scene JSON requires serde_json without arbitrary_precision")
            }
            Self::DepthConfiguration { requested, maximum } => {
                write!(
                    f,
                    "configured JSON depth {requested} exceeds maximum {maximum}"
                )
            }
            Self::InputLimit {
                maximum,
                observed_at_least,
            } => write!(
                f,
                "scene JSON input is at least {observed_at_least} bytes, limit is {maximum}"
            ),
            Self::InputReservation(error) => {
                write!(f, "could not reserve scene JSON input: {error}")
            }
            Self::OutputLimit {
                maximum,
                observed_at_least,
            } => write!(
                f,
                "scene JSON output is at least {observed_at_least} bytes, limit is {maximum}"
            ),
            Self::OutputDepth {
                maximum,
                observed,
                entity,
            } => {
                write!(
                    f,
                    "scene JSON output depth {observed} exceeds limit {maximum}"
                )?;
                if let Some(id) = entity {
                    write!(f, " on entity {}", id.get())?;
                }
                Ok(())
            }
            Self::InvalidUtf8(error) => write!(f, "scene JSON must be UTF-8: {error}"),
            Self::Parse {
                issue,
                location,
                source,
            } => {
                write!(f, "{issue}")?;
                if let Some(index) = location.entity_index {
                    write!(f, " at entities[{index}]")?;
                }
                if let Some(index) = location.component_index {
                    write!(f, ".components[{index}]")?;
                }
                if let Some(field) = location.field {
                    write!(f, ".{field}")?;
                }
                if let Some(id) = location.entity {
                    write!(f, " (entity {})", id.get())?;
                }
                if matches!(
                    issue,
                    JsonParseIssue::Malformed | JsonParseIssue::InvalidStructure
                ) {
                    write!(f, ": {source}")
                } else if source.line() != 0 {
                    write!(f, " at line {} column {}", source.line(), source.column())
                } else {
                    Ok(())
                }
            }
            Self::Document(error) => write!(f, "invalid authored scene document: {error}"),
            Self::Serialization(error) => write!(f, "could not serialize scene JSON: {error}"),
            Self::File {
                operation,
                path,
                temporary,
                source,
            } => {
                write!(f, "{operation:?} failed for {}", path.display())?;
                if let Some(temporary) = temporary {
                    write!(f, " using {}", temporary.display())?;
                }
                write!(f, ": {source}")
            }
            Self::AtPath { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl Error for JsonSceneError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InputReservation(error) => Some(error),
            Self::InvalidUtf8(error) => Some(error),
            Self::Parse { source, .. } | Self::Serialization(source) => Some(source),
            Self::Document(error) => Some(error),
            Self::File { source, .. } => Some(source),
            Self::AtPath { source, .. } => Some(source),
            _ => None,
        }
    }
}
