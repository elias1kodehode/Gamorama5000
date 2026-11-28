//! The Gamorama5000 engine library.

mod application;
mod input;
mod rendering;
mod timing;

pub use application::{ApplicationError, WindowConfig, run};
pub use input::{InputState, Key, MouseButton};

/// The display name shared by applications that use the engine.
pub const ENGINE_NAME: &str = "Gamorama5000";
