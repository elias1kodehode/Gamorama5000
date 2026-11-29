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
//!
//! Query tuples describe the components the callback needs. The shared path
//! only borrows the world and cannot write. The exclusive path supports
//! writes and mixed access. Each callback receives the live entity handle.
//!
//! ```
//! use gamorama5000_engine::ecs::{Read, World, Write};
//!
//! struct Position { x: f32, y: f32 }
//! struct Velocity { x: f32, y: f32 }
//!
//! let mut world = World::try_new()?;
//! world.register::<Position>()?;
//! world.register::<Velocity>()?;
//! let player = world.spawn((Position { x: 0.0, y: 0.0 }, Velocity { x: 4.0, y: 2.0 }))?;
//!
//! world.for_each::<(Write<Position>,), _>(|_, (position,)| position.x += 1.0)?;
//! let dt = 0.5;
//! world.for_each::<(Write<Position>, Read<Velocity>), _>(|_, (position, velocity)| {
//!     position.x += velocity.x * dt;
//!     position.y += velocity.y * dt;
//! })?;
//! let shared = &world;
//! let mut found = Vec::new();
//! let visited = shared.for_each_read::<(Read<Position>, Read<Velocity>), _>(
//!     |entity, (position, _)| found.push((entity, position.x, position.y)),
//! )?;
//! assert_eq!(visited, 1);
//! assert_eq!(found, vec![(player, 3.0, 1.0)]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A component borrow from one callback cannot be captured in outer state.
//!
//! ```compile_fail,E0521
//! use gamorama5000_engine::ecs::{Read, World};
//! let mut world = World::try_new().unwrap();
//! world.register::<u32>().unwrap();
//! world.spawn((1_u32,)).unwrap();
//! let mut escaped = None;
//! world.for_each_read::<(Read<u32>,), _>(|_, (value,)| escaped = Some(value)).unwrap();
//! assert_eq!(escaped, Some(&1));
//! ```
//!
//! ```compile_fail,E0521
//! use gamorama5000_engine::ecs::{World, Write};
//! let mut world = World::try_new().unwrap();
//! world.register::<u32>().unwrap();
//! world.spawn((1_u32,)).unwrap();
//! let mut escaped = None;
//! world.for_each::<(Write<u32>,), _>(|_, (value,)| escaped = Some(value)).unwrap();
//! *escaped.unwrap() = 2;
//! ```
//!
//! Query callbacks cannot structurally mutate the world they are borrowing.
//!
//! ```compile_fail,E0502
//! use gamorama5000_engine::ecs::{Read, World};
//! let mut world = World::try_new().unwrap();
//! world.register::<u32>().unwrap();
//! world.spawn((1_u32,)).unwrap();
//! world.for_each_read::<(Read<u32>,), _>(|entity, _| world.despawn(entity).unwrap()).unwrap();
//! ```
//!
//! An exclusive query prevents other conflicting world borrows.
//!
//! ```compile_fail,E0499
//! use gamorama5000_engine::ecs::{World, Write};
//! let mut world = World::try_new().unwrap();
//! world.register::<u32>().unwrap();
//! world.spawn((1_u32,)).unwrap();
//! world.for_each::<(Write<u32>,), _>(|entity, _| {
//!     *world.get_mut::<u32>(entity).unwrap().unwrap() += 1;
//! }).unwrap();
//! ```
//!
//! The shared path only accepts read declarations.
//!
//! ```compile_fail,E0277
//! use gamorama5000_engine::ecs::{World, Write};
//! let world = World::try_new().unwrap();
//! world.for_each_read::<(Write<u32>,), _>(|_, (value,)| *value += 1).unwrap();
//! ```
//!
//! Applications cannot implement the engine's query traits.
//!
//! ```compile_fail,E0277
//! use gamorama5000_engine::ecs::Query;
//! struct Custom;
//! impl Query for Custom {
//!     type Item<'row> = &'row mut u32;
//! }
//! ```

#![forbid(unsafe_code)]

mod archetype;
mod bundle;
mod column;
mod command;
mod component;
mod detached;
mod diagnostics;
mod entity;
mod query;
mod world;

pub use bundle::Bundle;
pub use command::{CommandBuffer, CommandOutcome, FlushReport, InsertEffect, RemoveEffect};
pub use component::{Component, RegistrationError};
pub use diagnostics::{StorageBytes, WorldDiagnostics};
pub use entity::Entity;
pub use entity::allocator::EntityError;
pub use query::{Query, QueryError, Read, ReadQuery, Write};
pub use world::{World, WorldCreationError};
