//! Format-independent authored scene records.
//!
//! A document is structurally validated. Its payloads remain opaque and
//! may still fail later codec or reference checks during instantiation.
//!
//! ```
//! use gamorama5000_engine::scene::{ComponentKey, ComponentRecord, SceneDocument};
//!
//! let mut document = SceneDocument::new();
//! let player = document.create_entity()?;
//! let key = ComponentKey::new("demo.health")?;
//! document.add_component(player, ComponentRecord {
//!     key: key.clone(),
//!     version: 1,
//!     payload: 100_u32,
//! })?;
//!
//! let record = document.component(player, &key)?.unwrap();
//! assert_eq!(record.payload, 100);
//! assert_eq!(document.total_components(), 1);
//! let removed = document.remove_entity(player).unwrap();
//! assert_eq!(removed.id.get(), 1);
//! assert_eq!(document.create_entity()?.get(), 2);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]

mod codec;
mod document;
mod error;
mod identity;
mod instance;
#[cfg(feature = "scene-json")]
pub mod json;
pub mod physics;

pub use codec::{
    CodecRegistrationError, DecodeError, EncodeError, EntityEncoder, EntityResolver,
    MissingEntityReference, SceneCodecError, SceneCodecErrorKind, SceneCodecs, SceneEncodeError,
    UnmappedEntityReference,
};
pub use document::{ComponentRecord, SceneDocument, SceneEntity, SceneLimits};
pub use error::{SceneError, SceneLimit};
pub use identity::{ComponentKey, ComponentKeyError, InvalidSceneEntityId, SceneEntityId};
pub use instance::{SceneInstance, SceneInstantiationError, instantiate};
