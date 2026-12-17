use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::event::{
    Ime, MouseButton as NativeMouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::drawing::Draw2d;
use crate::input::{
    CaptureChange, InputEvent, InputState, Key, Modifiers, MouseButton, PointerLocation,
    ScrollPhase, WheelDelta, WheelEvent, WheelPosition,
};
use crate::presentation::{PresentationConfig, PresentationDraw2d, PresentationFrame};
#[cfg(feature = "profiling")]
use crate::profiling::{ProfileControl, ProfileEvent, RenderSample, UpdateSample};
use crate::rendering::{RenderFrame, Renderer, drawable_size};
use crate::timing::{RedrawRate, RedrawTiming, UpdateTiming};
use crate::viewport::{LogicalPoint, PhysicalPoint, WindowMetrics};
use crate::{TextureError, TextureRegistry};

mod lifecycle;
mod native;
use lifecycle::CloseState;
pub use lifecycle::{CloseRequest, WindowChange, WindowState};
pub use native::ClipboardError;
use native::{NativeWindow, Signal};

/// An owned single-selection dialog. Extensions exclude the leading dot.
#[derive(Clone, Copy, Debug)]
pub enum FileDialog<'a> {
    Open(&'a str),
    SaveAs(&'a str),
    Directory,
}

/// Main-thread window and lifecycle operations for an interactive update.
/// The handle is borrowed for the callback and cannot be stored by the application.
pub struct WindowControl<'window> {
    window: &'window Window,
    close: &'window mut CloseState,
    text_requested: &'window mut bool,
    cancel_drag: &'window mut bool,
    native: Option<&'window NativeWindow>,
}

impl WindowControl<'_> {
    /// Latest pending close request, including a request deferred in an earlier update.
    pub fn close_request(&self) -> Option<CloseRequest> {
        self.close.pending
    }

    /// Keep the current request pending while the event loop continues to run.
    pub fn defer_close(&mut self) {
        self.close.defer();
    }

    /// Dismiss the current request. A later request gets a new identifier.
    pub fn cancel_close(&mut self) {
        self.close.cancel();
    }

    /// Return from the runner after this callback, with or without a pending request.
    pub fn request_exit(&mut self) {
        self.close.exit();
    }

    /// Enable committed text and IME events while the window is focused.
    /// The new setting applies after the current update.
    pub fn set_text_input_enabled(&mut self, enabled: bool) {
        *self.text_requested = enabled;
    }

    /// Cancel the current drag. The next update observes synthetic button
    /// releases and any capture transition caused by the cancellation.
    pub fn cancel_pointer_drag(&mut self) {
        *self.cancel_drag = true;
    }

    /// Run a modal picker on the window thread. Cancellation returns Ok(None).
    /// Unsupported platforms return Unsupported. No file contents are written.
    pub fn choose_path(
        &mut self,
        kind: FileDialog<'_>,
        initial: &std::path::Path,
    ) -> std::io::Result<Option<std::path::PathBuf>> {
        self.choose_path_with_confirmation(kind, initial, true)
    }

    /// Select an output path without confirming replacement in the picker.
    /// The caller must obtain consent before replacing an existing file.
    /// Cancellation and platform support follow `choose_path`.
    pub fn choose_save_path(
        &mut self,
        extension: &str,
        initial: &std::path::Path,
    ) -> std::io::Result<Option<std::path::PathBuf>> {
        self.choose_path_with_confirmation(FileDialog::SaveAs(extension), initial, false)
    }

    fn choose_path_with_confirmation(
        &mut self,
        kind: FileDialog<'_>,
        initial: &std::path::Path,
        confirm_overwrite: bool,
    ) -> std::io::Result<Option<std::path::PathBuf>> {
        self.cancel_pointer_drag();
        #[cfg(windows)]
        {
            self.native
                .ok_or_else(|| std::io::Error::other("Window unavailable"))?
                .choose_path(kind, initial, confirm_overwrite)
        }
        #[cfg(not(windows))]
        {
            let _ = (kind, initial, confirm_overwrite);
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }

    /// Read Unicode clipboard text on the window thread. An empty clipboard
    /// returns `None`; an explicitly copied empty string returns `Some("")`.
    pub fn read_clipboard_text(&self) -> Result<Option<String>, ClipboardError> {
        self.native
            .ok_or_else(native::unavailable)?
            .read_clipboard()
    }

    /// Replace the clipboard contents with Unicode text. Interior NUL and
    /// payloads over 1 MiB in UTF-16, including the terminator, are rejected.
    pub fn write_clipboard_text(&self, text: &str) -> Result<(), ClipboardError> {
        self.native
            .ok_or_else(native::unavailable)?
            .write_clipboard(text)
    }

    /// Place the platform IME candidate area using client-logical coordinates.
    /// Returns false for nonfinite inputs or negative dimensions.
    pub fn set_ime_cursor_area(&self, origin: LogicalPoint, extent: [f64; 2]) -> bool {
        if origin.0.iter().any(|v| !v.is_finite())
            || extent.iter().any(|v| !v.is_finite() || *v < 0.0)
        {
            return false;
        }
        let [x, y] = origin.0;
        let [w, h] = extent;
        self.window
            .set_ime_cursor_area(LogicalPosition::new(x, y), LogicalSize::new(w, h));
        true
    }
}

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

/// Initial presentation of an otherwise resizable native window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowStart {
    #[default]
    Windowed,
    Maximized,
}

impl WindowStart {
    fn attributes(self, config: &WindowConfig) -> WindowAttributes {
        config.attributes().with_maximized(self == Self::Maximized)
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
    mut update: impl FnMut(Duration, &InputState, &mut Draw2d),
) -> Result<(), ApplicationError> {
    run_with_state(
        config,
        None,
        None,
        |_| Ok(()),
        move |_, delta, input, drawing| update(delta, input, drawing.legacy()),
    )
}

/// Registers immutable textures after GPU startup. The initializer's result
/// becomes application state, borrowed by the update callback.
pub fn run_with_textures<T>(
    config: WindowConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d),
) -> Result<(), ApplicationError> {
    run_with_state(
        config,
        None,
        None,
        |renderer| initialize(&mut renderer.texture_registry()?),
        {
            let mut update = update;
            move |state, delta, input, drawing| update(state, delta, input, drawing.legacy())
        },
    )
}

/// Runs a configured world view and a full-client logical overlay.
pub fn run_presented(
    config: WindowConfig,
    presentation: PresentationConfig,
    mut update: impl FnMut(Duration, &InputState, &mut PresentationFrame),
) -> Result<(), ApplicationError> {
    run_with_state(
        config,
        Some(presentation),
        None,
        |_| Ok(()),
        move |_, delta, input, drawing| update(delta, input, drawing.configured()),
    )
}

/// Runs one native window with an interactive update and application-managed close requests.
///
/// A newly observed close request is accepted at the end of the update unless
/// the application defers or cancels it. An earlier deferred request remains
/// pending. Ordinary input is delivered once per update, independently of
/// application-owned simulation ticks and native presentation.
pub fn run_presented_interactive(
    config: WindowConfig,
    presentation: PresentationConfig,
    update: impl FnMut(Duration, &InputState, &mut PresentationFrame, &mut WindowControl<'_>),
) -> Result<(), ApplicationError> {
    run_presented_interactive_with_start(config, presentation, WindowStart::Windowed, update)
}

/// Run configured interactive presentation with an explicit native startup state.
pub fn run_presented_interactive_with_start(
    config: WindowConfig,
    presentation: PresentationConfig,
    start: WindowStart,
    mut update: impl FnMut(Duration, &InputState, &mut PresentationFrame, &mut WindowControl<'_>),
) -> Result<(), ApplicationError> {
    run_with_control(
        start.attributes(&config),
        Some(presentation),
        None,
        true,
        |_| Ok(()),
        move |_, delta, input, frame, window| update(delta, input, frame.configured(), window),
    )
}

/// Initializes texture-backed state and runs the interactive native presentation.
pub fn run_presented_interactive_with_textures<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    mut update: impl FnMut(
        &mut T,
        Duration,
        &InputState,
        &mut PresentationFrame,
        &mut WindowControl<'_>,
    ),
) -> Result<(), ApplicationError> {
    run_with_control(
        config.attributes(),
        Some(presentation),
        None,
        true,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, frame, window| {
            update(state, delta, input, frame.configured(), window)
        },
    )
}

/// Initializes texture-backed application state, then runs configured presentation.
pub fn run_presented_with_textures<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    mut update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
) -> Result<(), ApplicationError> {
    run_with_state(
        config,
        Some(presentation),
        None,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, drawing| update(state, delta, input, drawing.configured()),
    )
}

/// The latest completed application update visible at a draw opportunity.
/// Timestamps are monotonic observations for measurement. Simulation time
/// is admitted by the update callback.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct DrawObservation {
    pub started_at: Instant,
    pub update_id: u64,
    pub update_observed_at: Instant,
}

/// Run a configured view with independently paced command recording.
///
/// The update callback owns gameplay state, input and UI resolution. The
/// draw callback records fresh commands from the latest completed update
/// and can run several times between updates. The first draw waits for an
/// update. Treat redraw rate as a timer request ceiling.
///
/// ```no_run
/// use gamorama5000_engine::{Color, RedrawRate, WindowConfig, run_presented_with_redraw};
///
/// run_presented_with_redraw(
///     WindowConfig { title: "Redraw".into(), width: 800, height: 600 },
///     Default::default(),
///     RedrawRate::new(120).unwrap(),
///     |_| Ok(0.0_f32),
///     |x, elapsed, _, _| *x += 30.0 * elapsed.as_secs_f32(),
///     |x, _, draw| draw.world().fill_circle(*x, 120.0, 10.0, Color::rgba(0.2, 0.7, 1.0, 1.0)),
/// )?;
/// # Ok::<(), gamorama5000_engine::ApplicationError>(())
/// ```
pub fn run_presented_with_redraw<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    redraw_rate: RedrawRate,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    mut update: impl FnMut(&mut T, Duration, &InputState, &PresentationFrame),
    draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'static,
) -> Result<(), ApplicationError> {
    run_with_state(
        config,
        Some(presentation),
        Some(Redraw::new(redraw_rate, draw)),
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, frame| update(state, delta, input, frame.configured()),
    )
}

fn run_with_state<T>(
    config: WindowConfig,
    presentation: Option<PresentationConfig>,
    redraw: Option<Redraw<T>>,
    initialize: impl FnOnce(&mut Renderer) -> Result<T, TextureError>,
    mut update: impl FnMut(&mut T, Duration, &InputState, RenderFrame<'_>),
) -> Result<(), ApplicationError> {
    run_with_control(
        config.attributes(),
        presentation,
        redraw,
        false,
        initialize,
        move |state, delta, input, frame, _| {
            update(state, delta, input, frame);
        },
    )
}

fn run_with_control<T>(
    attributes: WindowAttributes,
    presentation: Option<PresentationConfig>,
    redraw: Option<Redraw<T>>,
    managed_close: bool,
    initialize: impl FnOnce(&mut Renderer) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, RenderFrame<'_>, &mut WindowControl<'_>),
) -> Result<(), ApplicationError> {
    #[cfg(not(feature = "profiling"))]
    {
        run_application(
            attributes,
            presentation,
            redraw,
            managed_close,
            initialize,
            update,
        )
    }

    #[cfg(feature = "profiling")]
    {
        let mut update = update;
        run_application(
            attributes,
            presentation,
            redraw,
            managed_close,
            initialize,
            move |state, delta, input, drawing, window| {
                update(state, delta, input, drawing, window);
                ProfileControl::Continue
            },
            None,
        )
    }
}

/// Runs the native application with profiling events and an update callback
/// that can end the run by returning [`ProfileControl::Exit`].
#[cfg(feature = "profiling")]
pub fn run_profiled(
    config: WindowConfig,
    mut update: impl FnMut(Duration, &InputState, &mut Draw2d) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    run_application(
        config.attributes(),
        None,
        None,
        false,
        |_| Ok(()),
        move |_, delta, input, draw, _| update(delta, input, draw.legacy()),
        Some(Box::new(observe)),
    )
}

/// Runs a texture-initialized application with the same profiling events as run_profiled.
#[cfg(feature = "profiling")]
pub fn run_profiled_with_textures<T>(
    config: WindowConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    mut update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    run_application(
        config.attributes(),
        None,
        None,
        false,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, draw, _| update(state, delta, input, draw.legacy()),
        Some(Box::new(observe)),
    )
}

/// Profiles configured presentation, including any geometry in both layers.
#[cfg(feature = "profiling")]
pub fn run_profiled_presented_with_textures<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    mut update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    run_application(
        config.attributes(),
        Some(presentation),
        None,
        false,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, draw, _| update(state, delta, input, draw.configured()),
        Some(Box::new(observe)),
    )
}

/// Profile independently paced configured draws. The update callback can
/// end the run by returning `ProfileControl::Exit`.
#[cfg(feature = "profiling")]
pub fn run_profiled_presented_with_redraw<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    redraw_rate: RedrawRate,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    mut update: impl FnMut(&mut T, Duration, &InputState, &PresentationFrame) -> ProfileControl,
    draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'static,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    run_application(
        config.attributes(),
        Some(presentation),
        Some(Redraw::new(redraw_rate, draw)),
        false,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, frame, _| update(state, delta, input, frame.configured()),
        Some(Box::new(observe)),
    )
}

type DrawCallback<T> = dyn FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>);

struct Redraw<T> {
    draw: Box<DrawCallback<T>>,
    timing: RedrawTiming,
    completed_update: Option<(u64, Instant)>,
}

impl<T> Redraw<T> {
    fn new(
        rate: RedrawRate,
        draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'static,
    ) -> Self {
        Self {
            draw: Box::new(draw),
            timing: RedrawTiming::new(rate),
            completed_update: None,
        }
    }
}

#[cfg(not(feature = "profiling"))]
type UpdateControl = ();
#[cfg(feature = "profiling")]
type UpdateControl = ProfileControl;

fn run_application<T>(
    attributes: WindowAttributes,
    presentation: Option<PresentationConfig>,
    redraw: Option<Redraw<T>>,
    managed_close: bool,
    initialize: impl FnOnce(&mut Renderer) -> Result<T, TextureError>,
    update: impl FnMut(
        &mut T,
        Duration,
        &InputState,
        RenderFrame<'_>,
        &mut WindowControl<'_>,
    ) -> UpdateControl,
    #[cfg(feature = "profiling")] observe: Option<Box<dyn FnMut(ProfileEvent)>>,
) -> Result<(), ApplicationError> {
    let event_loop =
        EventLoop::new().map_err(|error| ApplicationError::EventLoopCreation(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut application = Application {
        attributes,
        initialize: Some(initialize),
        state: None,
        update,
        redraw,
        input: InputState::default(),
        drawing: Draw2d::default(),
        presentation: presentation.map(|config| Box::new(PresentationFrame::new(config))),
        timing: None,
        renderer: None,
        native: None,
        window: None,
        occluded: false,
        managed_close,
        close: CloseState::default(),
        text_requested: false,
        error: None,
        #[cfg(feature = "profiling")]
        profile: observe.map(|observe| ProfileObserver {
            observe,
            window: None,
        }),
    };
    let result = event_loop.run_app(&mut application);

    if let Some(error) = application.error {
        return Err(error);
    }
    result.map_err(|error| ApplicationError::EventLoopRun(error.to_string()))
}

struct Application<I, F, T> {
    attributes: WindowAttributes,
    initialize: Option<I>,
    state: Option<T>,
    update: F,
    redraw: Option<Redraw<T>>,
    input: InputState,
    drawing: Draw2d,
    presentation: Option<Box<PresentationFrame>>,
    timing: Option<UpdateTiming>,
    renderer: Option<Renderer>,
    native: Option<NativeWindow>,
    window: Option<Arc<Window>>,
    occluded: bool,
    managed_close: bool,
    close: CloseState,
    text_requested: bool,
    error: Option<ApplicationError>,
    #[cfg(feature = "profiling")]
    profile: Option<ProfileObserver>,
}

#[cfg(feature = "profiling")]
struct ProfileObserver {
    observe: Box<dyn FnMut(ProfileEvent)>,
    window: Option<ProfileWindow>,
}

#[cfg(feature = "profiling")]
#[derive(PartialEq)]
struct ProfileWindow {
    size: PhysicalSize<u32>,
    scale_factor: f64,
    drawable: bool,
}

#[cfg(feature = "profiling")]
impl ProfileObserver {
    fn check_window(&mut self, size: PhysicalSize<u32>, scale_factor: f64, drawable: bool) {
        let current = ProfileWindow {
            size,
            scale_factor,
            drawable,
        };
        let changed = self
            .window
            .as_ref()
            .is_some_and(|previous| previous != &current);
        self.window = Some(current);
        if changed {
            (self.observe)(ProfileEvent::Interrupted);
        }
    }
}

impl<I, F, T> ApplicationHandler for Application<I, F, T>
where
    I: FnOnce(&mut Renderer) -> Result<T, TextureError>,
    F: FnMut(
        &mut T,
        Duration,
        &InputState,
        RenderFrame<'_>,
        &mut WindowControl<'_>,
    ) -> UpdateControl,
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() || self.error.is_some() {
            return;
        }

        let window = match event_loop.create_window(self.attributes.clone()) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(ApplicationError::WindowCreation(error.to_string()));
                event_loop.exit();
                return;
            }
        };
        let mut renderer =
            match Renderer::new(Arc::clone(&window), event_loop.owned_display_handle()) {
                Ok(renderer) => renderer,
                Err(error) => {
                    self.error = Some(ApplicationError::GraphicsInitialization(error));
                    event_loop.exit();
                    return;
                }
            };
        let initialize = self
            .initialize
            .take()
            .expect("first resume initializes application state");
        match initialize(&mut renderer) {
            Ok(state) => self.state = Some(state),
            Err(error) => {
                self.error = Some(ApplicationError::GraphicsInitialization(error.to_string()));
                event_loop.exit();
                return;
            }
        }
        self.drawing.texture_owner = renderer.texture_owner();
        if let Some(frame) = &mut self.presentation {
            let size = window.inner_size();
            frame.observe(
                [size.width, size.height],
                window.scale_factor(),
                window_drawable(&window, self.occluded, size),
            );
        }

        self.input.set_focused(window.has_focus());
        observe_window(&mut self.input, &window, self.occluded, None);
        self.native = NativeWindow::attach(&window);
        let ready_at = Instant::now();
        #[cfg(feature = "profiling")]
        if let Some(profile) = &mut self.profile {
            let size = window.inner_size();
            let scale_factor = window.scale_factor();
            profile.check_window(
                size,
                scale_factor,
                window_drawable(&window, self.occluded, size),
            );
            (profile.observe)(ProfileEvent::Started(renderer.profile_window_sample(
                ready_at,
                size,
                scale_factor,
            )));
        }
        self.renderer = Some(renderer);
        self.timing = Some(UpdateTiming::new(ready_at));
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
        drain_native(
            &self.native,
            &mut self.input,
            self.presentation.as_deref_mut(),
        );

        match event {
            WindowEvent::CloseRequested => {
                if self.managed_close {
                    self.input
                        .record(InputEvent::CloseRequested(self.close.request()));
                    return;
                }
                #[cfg(feature = "profiling")]
                if let Some(profile) = &mut self.profile {
                    (profile.observe)(ProfileEvent::Interrupted);
                }
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => {
                if event_loop.exiting() {
                    return;
                }
                let size = window.inner_size();
                let drawable = window_drawable(window, self.occluded, size);
                if let Some(frame) = &mut self.presentation {
                    frame.observe([size.width, size.height], window.scale_factor(), drawable);
                }
                #[cfg(feature = "profiling")]
                if let Some(profile) = &mut self.profile {
                    profile.check_window(size, window.scale_factor(), drawable);
                }
                if !drawable {
                    if let Some(redraw) = &mut self.redraw {
                        redraw.timing.request_if_due(Instant::now(), false);
                    }
                    return;
                }
                let Some(renderer) = &mut self.renderer else {
                    return;
                };
                #[cfg(feature = "profiling")]
                let mut sample = self
                    .profile
                    .as_ref()
                    .map(|_| RenderSample::new(Instant::now()));
                if let Some(redraw) = &mut self.redraw {
                    let (Some((update_id, update_observed_at)), Some(state), Some(frame)) =
                        (redraw.completed_update, &self.state, &mut self.presentation)
                    else {
                        return;
                    };
                    let started_at = Instant::now();
                    redraw.timing.observed_redraw(started_at);
                    let mut draw = frame.start_redraw(renderer.texture_owner());
                    (redraw.draw)(
                        state,
                        DrawObservation {
                            started_at,
                            update_id,
                            update_observed_at,
                        },
                        &mut draw,
                    );
                    #[cfg(feature = "profiling")]
                    if let Some(sample) = &mut sample {
                        sample.draw_callback = started_at.elapsed();
                    }
                }
                let drawing = match self.presentation.as_deref_mut() {
                    Some(frame) => RenderFrame::Configured(frame),
                    None => RenderFrame::Legacy(&mut self.drawing),
                };
                let result = renderer.render(
                    drawing,
                    #[cfg(feature = "profiling")]
                    sample.as_mut(),
                );
                #[cfg(feature = "profiling")]
                if let (Some(profile), Some(mut sample)) = (&mut self.profile, sample) {
                    let finished = Instant::now();
                    sample.total = finished.duration_since(sample.at);
                    sample.at = finished;
                    sample.skipped = !sample.presented;
                    (profile.observe)(ProfileEvent::Render(sample));
                }
                if let Err(error) = result {
                    self.error = Some(ApplicationError::Rendering(error));
                    event_loop.exit();
                }
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                observe_window(
                    &mut self.input,
                    window,
                    occluded,
                    Some(WindowChange::VisibilityChanged),
                );
                let size = window.inner_size();
                let drawable = window_drawable(window, occluded, size);
                if let Some(frame) = &mut self.presentation {
                    frame.observe([size.width, size.height], window.scale_factor(), drawable);
                }
                #[cfg(feature = "profiling")]
                if let Some(profile) = &mut self.profile {
                    profile.check_window(size, window.scale_factor(), drawable);
                }
                if drawable {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if self.input.is_focused() != focused
                    && let Some(frame) = &mut self.presentation
                {
                    frame.invalidate_pointer();
                }
                self.input.set_focused(focused);
                if let Some(native) = &self.native {
                    native.set_text_enabled(focused && self.text_requested);
                }
                window.set_ime_allowed(focused && self.text_requested);
                observe_window(&mut self.input, window, self.occluded, None);
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                if let Some(key) = translate_key(event.physical_key) {
                    self.input
                        .key_event(key, event.state.is_pressed(), event.repeat);
                }
                if self.native.is_none()
                    && event.state.is_pressed()
                    && let Some(text) = event.text.as_deref()
                {
                    self.input.key_text(text);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                if self.input.is_focused() {
                    let state = modifiers.state();
                    self.input.set_modifiers(Modifiers {
                        shift: state.shift_key(),
                        control: state.control_key(),
                        alt: state.alt_key(),
                        super_key: state.super_key(),
                    });
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => self.input.committed_text(&text),
            WindowEvent::Ime(Ime::Preedit(text, selection)) => self.input.preedit(&text, selection),
            WindowEvent::Ime(Ime::Enabled) => self.input.record(InputEvent::ImeAvailable(true)),
            WindowEvent::Ime(Ime::Disabled) => {
                self.input.cancel_composition();
                self.input.record(InputEvent::ImeAvailable(false));
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let position = self
                    .native
                    .as_ref()
                    .and_then(|native| native.wheel_position(&delta))
                    .map(WheelPosition::AtMessage)
                    .or_else(|| self.input.pointer().map(WheelPosition::LastMotion));
                if let Some(event) = wheel_event(delta, phase, position, self.input.modifiers()) {
                    self.input.record(InputEvent::Wheel(event));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = translate_mouse_button(button);
                let pressed = state.is_pressed();
                #[cfg(windows)]
                if pressed
                    && button == MouseButton::Left
                    && let Some(point) = self.native.as_ref().and_then(NativeWindow::dialog_click)
                    && self.input.pointer().is_none()
                    && self.input.is_focused()
                {
                    let size = window.inner_size();
                    self.input.motion(
                        WindowMetrics::new([size.width, size.height], window.scale_factor())
                            .ok()
                            .and_then(|metrics| PointerLocation::from_physical(point, metrics)),
                    );
                    if let Some(frame) = &mut self.presentation {
                        frame.observe_pointer(point, true);
                    }
                }
                if self.input.set_mouse_button(button, pressed)
                    && let Some(frame) = &mut self.presentation
                {
                    let size = window.inner_size();
                    frame.observe(
                        [size.width, size.height],
                        window.scale_factor(),
                        window_drawable(window, self.occluded, size),
                    );
                    frame.record_pointer_button(button, pressed);
                }
                let native_capture = self
                    .native
                    .as_ref()
                    .map_or(cfg!(windows), NativeWindow::has_capture);
                if native_capture && self.input.is_focused() && self.input.any_button_down() {
                    self.input.set_capture(CaptureChange::Acquired);
                } else if !self.input.any_button_down() {
                    self.input.set_capture(CaptureChange::Released);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = window.inner_size();
                let scale = window.scale_factor();
                let point = PhysicalPoint([position.x, position.y]);
                self.input.motion(
                    WindowMetrics::new([size.width, size.height], scale)
                        .ok()
                        .and_then(|metrics| PointerLocation::from_physical(point, metrics)),
                );
                if let Some(frame) = &mut self.presentation {
                    frame.observe(
                        [size.width, size.height],
                        scale,
                        window_drawable(window, self.occluded, size),
                    );
                    frame.observe_pointer(point, self.input.is_focused());
                }
            }
            event @ (WindowEvent::CursorEntered { .. } | WindowEvent::CursorLeft { .. }) => {
                if matches!(event, WindowEvent::CursorLeft { .. }) {
                    self.input.invalidate_pointer();
                    self.input.record(InputEvent::PointerLeft);
                } else {
                    self.input.record(InputEvent::PointerEntered);
                }
                if let Some(frame) = &mut self.presentation {
                    frame.invalidate_pointer();
                }
            }
            WindowEvent::Moved(position) => {
                self.input.invalidate_pointer();
                observe_window(
                    &mut self.input,
                    window,
                    self.occluded,
                    Some(WindowChange::Moved([position.x, position.y])),
                );
                if let Some(frame) = &mut self.presentation {
                    frame.invalidate_pointer();
                    let size = window.inner_size();
                    frame.observe(
                        [size.width, size.height],
                        window.scale_factor(),
                        window_drawable(window, self.occluded, size),
                    );
                }
            }
            event @ (WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) => {
                self.input.invalidate_pointer();
                let change = match event {
                    WindowEvent::Resized(size) => WindowChange::Resized([size.width, size.height]),
                    WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                        WindowChange::ScaleFactorChanged(scale_factor)
                    }
                    _ => unreachable!(),
                };
                observe_window(&mut self.input, window, self.occluded, Some(change));
                let size = window.inner_size();
                let scale = window.scale_factor();
                let drawable = window_drawable(window, self.occluded, size);
                if let Some(frame) = &mut self.presentation {
                    frame.invalidate_pointer();
                    // A queued notification can describe an intermediate
                    // change even when live metrics have already returned.
                    let (notified_size, notified_scale) = match event {
                        WindowEvent::Resized(size) => (size, scale),
                        WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                            (size, scale_factor)
                        }
                        _ => unreachable!(),
                    };
                    if (notified_size, notified_scale.to_bits()) != (size, scale.to_bits()) {
                        frame.observe(
                            [notified_size.width, notified_size.height],
                            notified_scale,
                            false,
                        );
                    }
                    frame.observe([size.width, size.height], scale, drawable);
                }
                #[cfg(feature = "profiling")]
                if let Some(profile) = &mut self.profile {
                    profile.check_window(size, scale, drawable);
                }
                if drawable {
                    window.request_redraw();
                }
            }
            WindowEvent::Destroyed => {
                self.input.set_focused(false);
                observe_window(&mut self.input, window, true, Some(WindowChange::Destroyed));
                event_loop.exit();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        drain_native(
            &self.native,
            &mut self.input,
            self.presentation.as_deref_mut(),
        );
        if let Some(native) = &self.native {
            native.finish_dispatch();
            if self.input.has_pointer_capture() && !native.has_capture() {
                self.input.set_capture(CaptureChange::Lost);
                if let Some(frame) = &mut self.presentation {
                    frame.invalidate_pointer();
                }
            }
        }
        let (Some(timing), Some(window), Some(renderer), Some(state)) = (
            &mut self.timing,
            &self.window,
            &mut self.renderer,
            &mut self.state,
        ) else {
            return;
        };

        let observed_at = Instant::now();
        if let Some(delta) = timing.update_if_due(observed_at) {
            if let Err(error) = renderer.check_error() {
                self.error = Some(ApplicationError::Rendering(error));
                event_loop.exit();
                return;
            }
            let size = window.inner_size();
            let scale_factor = window.scale_factor();
            let drawable = window_drawable(window, self.occluded, size);
            observe_window(&mut self.input, window, self.occluded, None);
            let drawing = if let Some(frame) = self.presentation.as_deref_mut() {
                frame.observe([size.width, size.height], scale_factor, drawable);
                if self.redraw.is_some() {
                    frame.begin_update();
                } else {
                    frame.begin_frame(renderer.texture_owner());
                }
                RenderFrame::Configured(frame)
            } else {
                let logical = size.to_logical::<f32>(scale_factor);
                self.drawing.begin_frame((logical.width, logical.height));
                RenderFrame::Legacy(&mut self.drawing)
            };
            #[cfg(feature = "profiling")]
            let callback_started = self.profile.as_ref().map(|_| Instant::now());
            let mut cancel_drag = false;
            let mut control = WindowControl {
                window,
                close: &mut self.close,
                text_requested: &mut self.text_requested,
                cancel_drag: &mut cancel_drag,
                native: self.native.as_ref(),
            };
            #[cfg(feature = "profiling")]
            let profile_control = (self.update)(state, delta, &self.input, drawing, &mut control);
            #[cfg(not(feature = "profiling"))]
            (self.update)(state, delta, &self.input, drawing, &mut control);
            #[cfg(feature = "profiling")]
            let callback_times = callback_started.map(|started| (started, Instant::now()));
            self.input.finish_update();
            if cancel_drag {
                if let Some(native) = &self.native
                    && native.release_capture().is_err()
                {
                    self.input.diagnostics_mut().failed_capture_releases += 1;
                }
                self.input.cancel_pointer();
                if let Some(frame) = &mut self.presentation {
                    frame.invalidate_pointer();
                }
            }
            if self.input.text_input_enabled() != self.text_requested {
                self.input.set_text_enabled(self.text_requested);
                if let Some(native) = &self.native {
                    native.set_text_enabled(self.text_requested && self.input.is_focused());
                }
                window.set_ime_allowed(self.text_requested && self.input.is_focused());
            }
            if let Some(frame) = &mut self.presentation {
                frame.finish_update();
                if let Some(redraw) = &mut self.redraw {
                    redraw.completed_update = Some((frame.update_id(), observed_at));
                }
            }
            #[cfg(feature = "profiling")]
            if matches!(profile_control, ProfileControl::Exit) {
                event_loop.exit();
                return;
            }
            if self.close.finish_update() {
                event_loop.exit();
                return;
            }
            #[cfg(not(feature = "profiling"))]
            renderer.report_presentation_rate(Instant::now());
            #[cfg(feature = "profiling")]
            if self.profile.is_none() {
                renderer.report_presentation_rate(Instant::now());
            }
            #[cfg(feature = "profiling")]
            if let (Some(profile), Some((started, finished))) = (&mut self.profile, callback_times)
            {
                profile.check_window(size, scale_factor, drawable);
                (profile.observe)(ProfileEvent::Update(UpdateSample {
                    at: finished,
                    callback: finished.duration_since(started),
                    commands: if self.redraw.is_some() {
                        0
                    } else {
                        self.presentation.as_ref().map_or_else(
                            || self.drawing.command_count(),
                            |frame| frame.world.command_count() + frame.overlay.command_count(),
                        )
                    },
                    drawable,
                }));
            }
            if drawable && self.redraw.is_none() {
                window.request_redraw();
            }
            timing.skip_missed_deadline(Instant::now());
        }
        let mut deadline = timing.next_deadline();
        if let Some(redraw) = &mut self.redraw {
            let drawable = redraw.completed_update.is_some()
                && window_drawable(window, self.occluded, window.inner_size());
            if redraw.timing.request_if_due(Instant::now(), drawable) {
                window.request_redraw();
            }
            if let Some(draw_deadline) = redraw.timing.next_deadline() {
                deadline = deadline.min(draw_deadline);
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(native) = self.native.take() {
            let _ = native.release_capture();
        }
    }
}

fn drain_native(
    native: &Option<NativeWindow>,
    input: &mut InputState,
    mut frame: Option<&mut PresentationFrame>,
) {
    let Some(native) = native else {
        return;
    };
    while let Some(signal) = native.poll() {
        match signal {
            Signal::Text(ch) => input.key_text(ch.encode_utf8(&mut [0; 4])),
            Signal::Activated(active) => {
                if let Some(mut state) = input.window_state() {
                    state.active = Some(active);
                    input.observe_window(state);
                    input.record(InputEvent::Window {
                        change: WindowChange::Activated(active),
                        state,
                    });
                }
            }
            Signal::CaptureLost => {
                input.set_capture(CaptureChange::Lost);
                if let Some(frame) = frame.as_deref_mut() {
                    frame.invalidate_pointer();
                }
            }
        }
    }
    let loss = native.take_loss();
    let stats = input.diagnostics_mut();
    stats.dropped_events = stats.dropped_events.saturating_add(loss.events);
    stats.dropped_lifecycle = stats.dropped_lifecycle.saturating_add(loss.lifecycle);
    stats.dropped_text = stats.dropped_text.saturating_add(loss.text);
    stats.malformed_utf16_units = stats
        .malformed_utf16_units
        .saturating_add(loss.invalid_utf16);
    stats.unavailable_wheel_positions = stats
        .unavailable_wheel_positions
        .saturating_add(loss.wheel_positions);
}

fn observe_window(
    input: &mut InputState,
    window: &Window,
    occluded: bool,
    change: Option<WindowChange>,
) {
    let size = window.inner_size();
    let minimized = window.is_minimized();
    let state = WindowState {
        physical_size: [size.width, size.height],
        scale_factor: window.scale_factor(),
        focused: input.is_focused(),
        active: input.window_state().and_then(|state| state.active),
        minimized,
        maximized: window.is_maximized(),
        occluded,
        drawable: !occluded && minimized != Some(true) && drawable_size(size).is_some(),
    };
    let visibility_changed = input.window_state().is_some_and(|previous| {
        (previous.minimized, previous.maximized, previous.occluded)
            != (state.minimized, state.maximized, state.occluded)
    });
    input.observe_window(state);
    if let Some(change) = change {
        input.record(InputEvent::Window { change, state });
    }
    if visibility_changed && change != Some(WindowChange::VisibilityChanged) {
        input.record(InputEvent::Window {
            change: WindowChange::VisibilityChanged,
            state,
        });
    }
}

fn wheel_event(
    delta: MouseScrollDelta,
    phase: TouchPhase,
    position: Option<WheelPosition>,
    modifiers: Modifiers,
) -> Option<WheelEvent> {
    let delta = match delta {
        MouseScrollDelta::LineDelta(x, y) => WheelDelta::Lines([f64::from(x), f64::from(y)]),
        MouseScrollDelta::PixelDelta(v) => WheelDelta::Pixels([v.x, v.y]),
    };
    let (WheelDelta::Lines(values) | WheelDelta::Pixels(values)) = delta;
    if values.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let phase = match phase {
        TouchPhase::Started => ScrollPhase::Started,
        TouchPhase::Moved => ScrollPhase::Moved,
        TouchPhase::Ended => ScrollPhase::Ended,
        TouchPhase::Cancelled => ScrollPhase::Cancelled,
    };
    Some(WheelEvent {
        delta,
        phase,
        position,
        modifiers,
    })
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
        KeyCode::Delete => Key::Delete,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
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
    fn close_request_survives_lifecycle_event_eviction() {
        for (moves, delivered) in [(0, true), (255, true), (256, false)] {
            let mut close = CloseState::default();
            let mut input = InputState::default();
            let request = close.request();
            input.record(InputEvent::CloseRequested(request));
            for x in 0..moves {
                input.record(InputEvent::Window {
                    change: WindowChange::Moved([x, 0]),
                    state: WindowState {
                        physical_size: [800, 600],
                        scale_factor: 1.,
                        focused: true,
                        active: Some(true),
                        minimized: Some(false),
                        maximized: false,
                        occluded: false,
                        drawable: true,
                    },
                });
            }
            assert_eq!(
                input.events().iter().any(
                    |event| matches!(event, InputEvent::CloseRequested(seen) if seen.id == request.id)
                ),
                delivered
            );
            assert_eq!(close.pending, Some(request));
            assert!(close.finish_update());
        }
    }

    #[cfg(feature = "profiling")]
    #[test]
    fn profiling_reports_window_changes_without_interrupting_identical_snapshots() {
        use std::cell::Cell;
        use std::rc::Rc;

        let interruptions = Rc::new(Cell::new(0));
        let observed = Rc::clone(&interruptions);
        let mut profile = ProfileObserver {
            observe: Box::new(move |event| {
                assert!(matches!(event, ProfileEvent::Interrupted));
                observed.set(observed.get() + 1);
            }),
            window: None,
        };
        let size = PhysicalSize::new(640, 480);
        profile.check_window(size, 1.0, true);
        profile.check_window(size, 1.0, true);
        assert_eq!(interruptions.get(), 0);

        let resized = PhysicalSize::new(800, 480);
        profile.check_window(resized, 1.0, true);
        profile.check_window(resized, 1.25, true);
        profile.check_window(resized, 1.25, false);
        profile.check_window(resized, 1.25, false);
        assert_eq!(interruptions.get(), 3);
    }

    #[test]
    fn initial_maximization_preserves_the_resizable_restore_size() {
        let config = WindowConfig {
            title: "Studio".into(),
            width: 1280,
            height: 720,
        };
        let normal = WindowStart::Windowed.attributes(&config);
        let maximized = WindowStart::Maximized.attributes(&config);
        assert!(maximized.maximized && !normal.maximized);
        assert!(maximized.resizable && normal.resizable);
        assert_eq!(maximized.inner_size, normal.inner_size);
        assert!(maximized.position.is_none());
    }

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
