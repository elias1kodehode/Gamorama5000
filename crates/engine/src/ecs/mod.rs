//! Archetype-based entity and component storage.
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
//! struct Active;
//!
//! let mut world = World::try_new()?;
//! world.register::<QuestLog>()?;
//! world.register::<Active>()?;
//! let player = world.spawn((QuestLog { _entries: vec![] },))?;
//! assert!(world.get::<QuestLog>(player)?.unwrap()._entries.is_empty());
//! world.get_mut::<QuestLog>(player)?.unwrap()._entries.push("Explore".into());
//! world.insert(player, Active)?;
//! assert!(world.remove::<Active>(player)?.is_some());
//! world.despawn(player)?;
//! assert!(!world.is_alive(player));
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
//!
//! Component borrows prevent structural changes to the world while in use.
//!
//! ```compile_fail
//! use gamorama5000_engine::ecs::World;
//! let mut world = World::try_new().unwrap();
//! world.register::<u32>().unwrap();
//! let id = world.spawn((1_u32,)).unwrap();
//! let value = world.get_mut::<u32>(id).unwrap().unwrap();
//! world.despawn(id).unwrap();
//! *value = 2;
//! ```

#![forbid(unsafe_code)]

mod archetype;
mod bundle;
mod column;
mod component;
mod detached;
mod entity;
mod world;

pub use bundle::Bundle;
pub use component::{Component, RegistrationError};
pub use entity::Entity;
pub use entity::allocator::EntityError;
pub use world::{World, WorldCreationError};
