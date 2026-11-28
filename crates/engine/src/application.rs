use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{MouseButton as NativeMouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::drawing::Draw2d;
use crate::input::{InputState, Key, MouseButton};
use crate::rendering::{Renderer, drawable_size};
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
    /// The renderer could not initialize its graphics resources.
    GraphicsInitialization(String),
    /// Rendering encountered an unrecoverable failure.
    Rendering(String),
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
            Self::GraphicsInitialization(message) => {
                write!(formatter, "Could not initialize graphics: {message}")
            }
            Self::Rendering(message) => write!(formatter, "Rendering failed: {message}"),
            Self::EventLoopRun(message) => write!(formatter, "The event loop failed: {message}"),
        }
    }
}

impl Error for ApplicationError {}

/// Opens a native window and calls `update` until the window is closed.
///
/// Call this once per process from the application's main thread. Once the
/// window and renderer are ready, the engine targets 60 updates per second.
/// The callback receives elapsed time since the last update began, or since
/// readiness on the first update, capped at 100 milliseconds. The engine
/// skips missed deadlines. The callback can query held input, transitions
/// since the preceding update, and the last known client-area cursor position.
/// Use the drawing interface to submit the complete 2D scene for the update.
/// Keep the callback short so the event loop can process window events.
///
/// # Errors
///
/// Returns an error if native windowing or graphics cannot initialize, or if
/// the event loop or renderer fails while running.
///
/// # Panics
///
/// Creating the native event loop off the main thread can panic.
pub fn run(
    config: WindowConfig,
    update: impl FnMut(Duration, &InputState, &mut Draw2d),
) -> Result<(), ApplicationError> {
    let event_loop =
        EventLoop::new().map_err(|error| ApplicationError::EventLoopCreation(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut application = Application {
        config,
        update,
        input: InputState::default(),
        drawing: Draw2d::default(),
        timing: None,
        renderer: None,
        window: None,
        occluded: false,
        error: None,
    };
    let result = event_loop.run_app(&mut application);

    if let Some(error) = application.error {
        return Err(error);
    }
    result.map_err(|error| ApplicationError::EventLoopRun(error.to_string()))
}

struct Application<F> {
    config: WindowConfig,
    update: F,
    input: InputState,
    drawing: Draw2d,
    timing: Option<UpdateTiming>,
    renderer: Option<Renderer>,
    window: Option<Arc<Window>>,
    occluded: bool,
    error: Option<ApplicationError>,
}

impl<F: FnMut(Duration, &InputState, &mut Draw2d)> ApplicationHandler for Application<F> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() || self.error.is_some() {
            return;
        }

        let window = match event_loop.create_window(self.config.attributes()) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(ApplicationError::WindowCreation(error.to_string()));
                event_loop.exit();
                return;
            }
        };
        let renderer = match Renderer::new(Arc::clone(&window), event_loop.owned_display_handle()) {
            Ok(renderer) => renderer,
            Err(error) => {
                self.error = Some(ApplicationError::GraphicsInitialization(error));
                event_loop.exit();
                return;
            }
        };

        self.input.set_focused(window.has_focus());
        self.renderer = Some(renderer);
        self.timing = Some(UpdateTiming::new(Instant::now()));
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = &self.window else {
            return;
        };
        if window.id() != window_id {
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if event_loop.exiting()
                    || !window_drawable(window, self.occluded, window.inner_size())
                {
                    return;
                }
                let Some(renderer) = &mut self.renderer else {
                    return;
                };
                if let Err(error) = renderer.render(&self.drawing) {
                    self.error = Some(ApplicationError::Rendering(error));
                    event_loop.exit();
                }
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if window_drawable(window, occluded, window.inner_size()) {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => self.input.set_focused(focused),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if !event.repeat => {
                if let Some(key) = translate_key(event.physical_key) {
                    self.input.set_key(key, event.state.is_pressed());
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.input
                    .set_mouse_button(translate_mouse_button(button), state.is_pressed());
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = window.inner_size();
                let inside = (0.0..f64::from(size.width)).contains(&position.x)
                    && (0.0..f64::from(size.height)).contains(&position.y);
                let position = inside.then(|| {
                    let logical = position.to_logical::<f64>(window.scale_factor());
                    (logical.x, logical.y)
                });
                self.input.set_cursor_position(position);
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Moved(_) => {
                self.input.set_cursor_position(None);
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.input.set_cursor_position(None);
                if window_drawable(window, self.occluded, window.inner_size()) {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        let (Some(timing), Some(window), Some(renderer)) =
            (&mut self.timing, &self.window, &mut self.renderer)
        else {
            return;
        };

        if let Some(delta) = timing.update_if_due(Instant::now()) {
            if let Err(error) = renderer.check_error() {
                self.error = Some(ApplicationError::Rendering(error));
                event_loop.exit();
                return;
            }
            let size = window.inner_size();
            let logical = size.to_logical::<f32>(window.scale_factor());
            self.drawing.begin_frame((logical.width, logical.height));
            (self.update)(delta, &self.input, &mut self.drawing);
            self.input.finish_update();
            renderer.report_presentation_rate(Instant::now());
            if window_drawable(window, self.occluded, size) {
                window.request_redraw();
            }
            timing.skip_missed_deadline(Instant::now());
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(timing.next_deadline()));
    }
}

fn window_drawable(window: &Window, occluded: bool, size: PhysicalSize<u32>) -> bool {
    !occluded && drawable_size(size).is_some() && window.is_minimized() != Some(true)
}

fn translate_key(physical_key: PhysicalKey) -> Option<Key> {
    let PhysicalKey::Code(code) = physical_key else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => Key::A,
        KeyCode::KeyB => Key::B,
        KeyCode::KeyC => Key::C,
        KeyCode::KeyD => Key::D,
        KeyCode::KeyE => Key::E,
        KeyCode::KeyF => Key::F,
        KeyCode::KeyG => Key::G,
        KeyCode::KeyH => Key::H,
        KeyCode::KeyI => Key::I,
        KeyCode::KeyJ => Key::J,
        KeyCode::KeyK => Key::K,
        KeyCode::KeyL => Key::L,
        KeyCode::KeyM => Key::M,
        KeyCode::KeyN => Key::N,
        KeyCode::KeyO => Key::O,
        KeyCode::KeyP => Key::P,
        KeyCode::KeyQ => Key::Q,
        KeyCode::KeyR => Key::R,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyT => Key::T,
        KeyCode::KeyU => Key::U,
        KeyCode::KeyV => Key::V,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyX => Key::X,
        KeyCode::KeyY => Key::Y,
        KeyCode::KeyZ => Key::Z,
        KeyCode::Digit0 => Key::Digit0,
        KeyCode::Digit1 => Key::Digit1,
        KeyCode::Digit2 => Key::Digit2,
        KeyCode::Digit3 => Key::Digit3,
        KeyCode::Digit4 => Key::Digit4,
        KeyCode::Digit5 => Key::Digit5,
        KeyCode::Digit6 => Key::Digit6,
        KeyCode::Digit7 => Key::Digit7,
        KeyCode::Digit8 => Key::Digit8,
        KeyCode::Digit9 => Key::Digit9,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::ArrowRight => Key::ArrowRight,
        KeyCode::Space => Key::Space,
        KeyCode::Escape => Key::Escape,
        KeyCode::Enter => Key::Enter,
        KeyCode::Tab => Key::Tab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::ShiftLeft => Key::ShiftLeft,
        KeyCode::ShiftRight => Key::ShiftRight,
        KeyCode::ControlLeft => Key::ControlLeft,
        KeyCode::ControlRight => Key::ControlRight,
        KeyCode::AltLeft => Key::AltLeft,
        KeyCode::AltRight => Key::AltRight,
        KeyCode::SuperLeft => Key::SuperLeft,
        KeyCode::SuperRight => Key::SuperRight,
        KeyCode::F1 => Key::F1,
        KeyCode::F2 => Key::F2,
        KeyCode::F3 => Key::F3,
        KeyCode::F4 => Key::F4,
        KeyCode::F5 => Key::F5,
        KeyCode::F6 => Key::F6,
        KeyCode::F7 => Key::F7,
        KeyCode::F8 => Key::F8,
        KeyCode::F9 => Key::F9,
        KeyCode::F10 => Key::F10,
        KeyCode::F11 => Key::F11,
        KeyCode::F12 => Key::F12,
        _ => return None,
    })
}

fn translate_mouse_button(button: NativeMouseButton) -> MouseButton {
    match button {
        NativeMouseButton::Left => MouseButton::Left,
        NativeMouseButton::Right => MouseButton::Right,
        NativeMouseButton::Middle => MouseButton::Middle,
        NativeMouseButton::Back => MouseButton::Back,
        NativeMouseButton::Forward => MouseButton::Forward,
        NativeMouseButton::Other(number) => MouseButton::Other(number),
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

    #[test]
    fn key_translation_distinguishes_physical_positions_and_skips_unsupported_keys() {
        assert_eq!(
            translate_key(PhysicalKey::Code(KeyCode::KeyW)),
            Some(Key::W)
        );
        assert_eq!(
            translate_key(PhysicalKey::Code(KeyCode::Digit1)),
            Some(Key::Digit1)
        );
        assert_eq!(
            translate_key(PhysicalKey::Code(KeyCode::ShiftLeft)),
            Some(Key::ShiftLeft)
        );
        assert_eq!(
            translate_key(PhysicalKey::Code(KeyCode::ShiftRight)),
            Some(Key::ShiftRight)
        );
        assert_eq!(translate_key(PhysicalKey::Code(KeyCode::NumpadEnter)), None);
    }
}
