//! The Gamorama5000 engine library.

mod application;
mod timing;

pub use application::{ApplicationError, WindowConfig, run};

/// The display name shared by applications that use the engine.
pub const ENGINE_NAME: &str = "Gamorama5000";
