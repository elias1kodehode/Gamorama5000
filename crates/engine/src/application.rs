use std::error::Error;
use std::fmt;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::error::OsError;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::timing::UpdateTiming;

/// The initial configuration of the application's resizable window.
pub struct WindowConfig {
    /// Text displayed in the window's title bar.
    pub title: String,
    /// Requested width of the content area in logical pixels.
    pub width: u32,
    /// Requested height of the content area in logical pixels.
    pub height: u32,
}

impl WindowConfig {
    fn attributes(&self) -> WindowAttributes {
        Window::default_attributes()
            .with_title(self.title.as_str())
            .with_inner_size(LogicalSize::new(self.width, self.height))
            .with_resizable(true)
    }
}

/// A failure while starting or running the application.
#[derive(Debug)]
pub enum ApplicationError {
    /// The native event loop could not be created.
    EventLoopCreation(String),
    /// The native window could not be created.
    WindowCreation(String),
    /// The native event loop failed while running.
    EventLoopRun(String),
}

impl fmt::Display for ApplicationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoopCreation(message) => {
                write!(formatter, "Could not create the event loop: {message}")
            }
            Self::WindowCreation(message) => {
                write!(formatter, "Could not create the window: {message}")
            }
            Self::EventLoopRun(message) => write!(formatter, "The event loop failed: {message}"),
        }
    }
}

impl Error for ApplicationError {}

/// Opens a native window and calls `update` until the window is closed.
///
/// Call this once per process from the application's main thread. After the
/// window is ready, the engine targets 60 updates per second. The callback
/// receives the elapsed time since the last update started (or since the window
/// became ready for the first update), capped at 100 milliseconds. The engine
/// skips missed deadlines. Keep the callback short so the event loop can
/// continue processing window events.
///
/// # Errors
///
/// Returns an error if the event loop or window cannot be created, or if the
/// event loop fails while running.
///
/// # Panics
///
/// Creating the native event loop off the main thread can panic.
pub fn run(config: WindowConfig, update: impl FnMut(Duration)) -> Result<(), ApplicationError> {
    let event_loop =
        EventLoop::new().map_err(|error| ApplicationError::EventLoopCreation(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut application = Application {
        config,
        update,
        timing: None,
        window: None,
        window_error: None,
    };
    let result = event_loop.run_app(&mut application);

    if let Some(error) = application.window_error {
        return Err(ApplicationError::WindowCreation(error.to_string()));
    }
    result.map_err(|error| ApplicationError::EventLoopRun(error.to_string()))
}

struct Application<F> {
    config: WindowConfig,
    update: F,
    timing: Option<UpdateTiming>,
    window: Option<Window>,
    window_error: Option<OsError>,
}

impl<F: FnMut(Duration)> ApplicationHandler for Application<F> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() || self.window_error.is_some() {
            return;
        }

        match event_loop.create_window(self.config.attributes()) {
            Ok(window) => {
                self.window = Some(window);
                self.timing = Some(UpdateTiming::new(Instant::now()));
            }
            Err(error) => {
                self.window_error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if matches!(event, WindowEvent::CloseRequested)
            && self.window.as_ref().map(Window::id) == Some(window_id)
        {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        let Some(timing) = &mut self.timing else {
            return;
        };

        if let Some(delta) = timing.update_if_due(Instant::now()) {
            (self.update)(delta);
            timing.skip_missed_deadline(Instant::now());
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(timing.next_deadline()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::Size;

    #[test]
    fn window_config_requests_a_resizable_window_with_the_configured_title_and_size() {
        let attributes = WindowConfig {
            title: "Engine Test".into(),
            width: 640,
            height: 360,
        }
        .attributes();

        assert_eq!(attributes.title, "Engine Test");
        assert_eq!(
            attributes.inner_size,
            Some(Size::Logical(LogicalSize::new(640.0, 360.0)))
        );
        assert!(attributes.resizable);
    }
}
