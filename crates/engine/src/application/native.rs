//! Safe operations at the native window boundary.

use std::fmt;

#[cfg(not(windows))]
use crate::input::PointerLocation;

/// A failure during an explicit Unicode clipboard operation.
#[derive(Debug)]
#[non_exhaustive]
pub enum ClipboardError {
    Unsupported,
    Unavailable,
    Busy,
    UnsupportedFormat,
    InvalidText,
    TextLimit,
    System(std::io::Error),
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("native clipboard is unsupported on this platform"),
            Self::Unavailable => f.write_str("native window clipboard is unavailable"),
            Self::Busy => f.write_str("native clipboard is temporarily unavailable"),
            Self::UnsupportedFormat => f.write_str("clipboard has no Unicode text format"),
            Self::InvalidText => f.write_str("clipboard text is malformed or contains a NUL"),
            Self::TextLimit => f.write_str("clipboard text exceeds the 1 MiB UTF-16 limit"),
            Self::System(error) => write!(f, "native clipboard operation failed: {error}"),
        }
    }
}

impl std::error::Error for ClipboardError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::System(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) enum Signal {
    Text(char),
    Activated(bool),
    CaptureLost,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Loss {
    pub events: usize,
    pub text: usize,
    pub lifecycle: usize,
    pub invalid_utf16: usize,
    pub wheel_positions: usize,
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::NativeWindow;

#[cfg(not(windows))]
pub(super) struct NativeWindow;

#[cfg(not(windows))]
impl NativeWindow {
    pub fn attach(_: &winit::window::Window) -> Option<Self> {
        None
    }

    pub fn poll(&self) -> Option<Signal> {
        None
    }

    pub fn take_loss(&self) -> Loss {
        Loss::default()
    }

    pub fn finish_dispatch(&self) {}

    pub fn wheel_position(&self, _: &winit::event::MouseScrollDelta) -> Option<PointerLocation> {
        None
    }

    pub fn set_text_enabled(&self, _: bool) {}

    pub fn has_capture(&self) -> bool {
        false
    }

    pub fn release_capture(&self) -> std::io::Result<bool> {
        Ok(false)
    }

    pub fn read_clipboard(&self) -> Result<Option<String>, ClipboardError> {
        Err(ClipboardError::Unsupported)
    }

    pub fn write_clipboard(&self, _: &str) -> Result<(), ClipboardError> {
        Err(ClipboardError::Unsupported)
    }
}

pub(super) fn unavailable() -> ClipboardError {
    if cfg!(windows) {
        ClipboardError::Unavailable
    } else {
        ClipboardError::Unsupported
    }
}
