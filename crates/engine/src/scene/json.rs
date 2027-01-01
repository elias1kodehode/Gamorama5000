//! Strict JSON version 1 support for authored scene documents.
//!
//! Enable the engine's `scene-json` feature to use this module.
//! Loading produces a checked document. Use [super::instantiate] with
//! application codecs to build a runtime world from that document.
//!
//! Applications can name the payload as [`JsonValue`] without declaring
//! `serde_json` themselves. The document also works with [`encode_json`]
//! for in-memory persistence and [`write_json`] for filesystem saves.
//!
//! ```toml
//! [dependencies]
//! gamorama5000-engine = { path = "path/to/crates/engine", features = ["scene-json"] }
//! ```
//!
//! ```
//! use gamorama5000_engine::scene::{ComponentKey, DecodeError, SceneCodecs, SceneEntityId, instantiate};
//! use gamorama5000_engine::scene::json::{JsonSceneLimits, JsonValue, encode_json, parse_json};
//!
//! struct Health(u64);
//!
//! let input = br#"{
//!     "format_version": 1,
//!     "last_entity_id": 1,
//!     "entities": [{"id": 1, "components": [
//!         {"key": "demo.health", "version": 1, "data": {"initial": 100}}
//!     ]}]
//! }"#;
//! let limits = JsonSceneLimits::default();
//! let document = parse_json(input, limits)?;
//! let key = ComponentKey::new("demo.health")?;
//! let mut codecs = SceneCodecs::<JsonValue>::new();
//! codecs.register::<Health>(key.clone(), 1, |value, _| {
//!     value.get("initial").and_then(JsonValue::as_u64).map(Health)
//!         .ok_or_else(|| DecodeError::invalid_payload("expected integer health"))
//! })?;
//!
//! let mut instance = instantiate(&document, &codecs)?;
//! let authored = SceneEntityId::new(1)?;
//! let player = instance.resolve(authored).unwrap();
//! assert_eq!(instance.world().get::<Health>(player)?.unwrap().0, 100);
//! instance.world_mut().get_mut::<Health>(player)?.unwrap().0 = 80;
//!
//! let saved = encode_json(&document, limits)?;
//! let reloaded = parse_json(&saved, limits)?;
//! assert_eq!(reloaded.component(authored, &key)?.unwrap().payload["initial"].as_u64(), Some(100));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod error;
mod file;
mod parse;
mod write;

#[cfg(test)]
mod observations;
#[cfg(test)]
mod tests;

pub use error::{JsonFileOperation, JsonParseIssue, JsonRecordLocation, JsonSceneError};
pub use file::{read_json, write_json, write_json_new};
pub use parse::parse_json;
pub use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};
pub use write::{encode_json, encode_json_compact};

use super::{SceneDocument, SceneLimits};

/// A checked authored scene whose component data uses the JSON value model.
pub type JsonSceneDocument = SceneDocument<JsonValue>;

const ROOT_DEPTH: usize = 1;
const ENTITIES_DEPTH: usize = ROOT_DEPTH + 1;
const ENTITY_DEPTH: usize = ENTITIES_DEPTH + 1;
const COMPONENTS_DEPTH: usize = ENTITY_DEPTH + 1;
const COMPONENT_DEPTH: usize = COMPONENTS_DEPTH + 1;

/// Limits for reading and writing the JSON representation of a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonSceneLimits {
    pub document: SceneLimits,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    /// Maximum number of enclosing objects and arrays, including the root.
    pub max_depth: usize,
}

impl JsonSceneLimits {
    /// Upper bound for a configured depth, below serde_json's own read limit.
    pub const MAX_DEPTH: usize = 64;

    fn validate(self) -> Result<(), JsonSceneError> {
        if self.max_depth > Self::MAX_DEPTH {
            return Err(JsonSceneError::DepthConfiguration {
                requested: self.max_depth,
                maximum: Self::MAX_DEPTH,
            });
        }
        // With arbitrary_precision, deserialize_any can report a number as
        // a map. The public Number API lets us detect that configuration.
        if JsonNumber::from_u128(u128::MAX).is_some() {
            return Err(JsonSceneError::UnsupportedNumberConfiguration);
        }
        Ok(())
    }
}

impl Default for JsonSceneLimits {
    fn default() -> Self {
        Self {
            document: SceneLimits::default(),
            max_input_bytes: 8 * 1024 * 1024,
            max_output_bytes: 8 * 1024 * 1024,
            max_depth: 32,
        }
    }
}
