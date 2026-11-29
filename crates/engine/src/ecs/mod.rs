//! Entity identity and component registration for the engine.
//!
//! Component types belong to the game or subsystem that defines them.
//! Register them in each world that will use them.
//!
//! ```
//! use gamorama5000_engine::ecs::World;
//!
//! struct QuestLog {
//!     _entries: Vec<String>,
//! }
//!
//! let mut world = World::try_new()?;
//! world.register::<QuestLog>()?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A component must be safe to move between threads and share by reference.
//!
//! ```compile_fail
//! use gamorama5000_engine::ecs::World;
//! use std::rc::Rc;
//!
//! let mut world = World::try_new().unwrap();
//! world.register::<Rc<String>>().unwrap();
//! ```

#![forbid(unsafe_code)]

mod component;
mod entity;
mod world;

pub use component::{Component, RegistrationError};
pub use entity::Entity;
pub use world::{World, WorldCreationError};
