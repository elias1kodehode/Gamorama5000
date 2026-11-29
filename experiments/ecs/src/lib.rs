//! Shared contract and reference harness for Gamorama5000's ECS experiments.
#![forbid(unsafe_code)]

mod archetype;
mod components;
mod measurement;
mod reference;
mod sparse_set;
mod verify;
mod workload;
mod world;

pub use archetype::ArchetypeWorld;
pub use components::*;
pub use measurement::*;
pub use reference::ReferenceWorld;
pub use sparse_set::SparseSetWorld;
pub use verify::{verify, verify_lifecycle};
pub use workload::*;
pub use world::*;
