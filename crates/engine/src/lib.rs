//! The Gamorama5000 engine library.

mod application;
pub mod assets;
#[cfg(feature = "audio")]
pub mod audio;
mod drawing;
pub mod ecs;
mod input;
pub mod overlay_ui;
pub mod particles;
pub mod physics;
pub mod presentation;
#[cfg(feature = "profiling")]
pub mod profiling;
mod rendering;
pub mod replay;
pub mod scene;
pub mod sfx;
pub mod sprite_kit;
#[cfg(feature = "text")]
pub mod text;
mod texture;
mod timing;
mod transform;
#[cfg(feature = "text")]
pub mod ui;
pub mod viewport;

pub use application::{
    AppBuilder, ApplicationError, ClipboardError, CloseRequest, DrawObservation, FileDialog,
    HeadlessApp, HeadlessRunReport, LegacyMode, PresentedMode, PresentedRedrawMode, WindowChange,
    WindowConfig, WindowControl, WindowStart, WindowState, run, run_presented,
    run_presented_interactive, run_presented_interactive_with_start,
    run_presented_interactive_with_textures, run_presented_with_redraw,
    run_presented_with_textures, run_with_textures,
};
pub use drawing::{Color, Draw2d, Flipbook, SpriteRegion, SpriteSheet, SpriteSource};
pub use input::{
    CaptureChange, InputDiagnostics, InputEvent, InputOrigin, InputScript, InputState, Key,
    KeyTransition, Modifiers, MouseButton, PointerLocation, ScriptAction, ScrollPhase, WheelDelta,
    WheelEvent, WheelPosition,
};
pub use overlay_ui::{ButtonResponse, OverlayButtonStyle, OverlayTheme, OverlayUi};
pub use particles::{ParticleBurstConfig, ParticleShape, ParticleSystem2d};
pub use rendering::{CaptureError, CapturedFrame, HeadlessRenderer};
#[cfg(feature = "scene-json")]
pub use replay::ReplayJsonError;
pub use replay::{
    REPLAY_FORMAT_VERSION, ReplayBody, ReplayBodyKind, ReplayCollider, ReplayColliderShape,
    ReplayEvent, ReplayFrame, ReplayMetric, ReplayRay, ReplayRecorder, ReplayTrace,
};
pub use sfx::{SfxSpec, Waveform};
pub use sprite_kit::{PixelSprite, SpriteCanvas, SpriteImage, SpriteParseError};
pub use texture::{TextureError, TextureFilter, TextureHandle, TextureRegistry};
pub use timing::RedrawRate;
pub use transform::{Camera2d, Transform2d};
#[cfg(feature = "text")]
pub use ui::{DARK_THEME_GCSS, UiBuilder, UiFrameReport, UiScreen, dark_theme_stylesheet};

/// The display name shared by applications that use the engine.
pub const ENGINE_NAME: &str = "Gamorama5000";
