use std::error::Error;
use std::fmt;
use std::marker::PhantomData;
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

use crate::drawing::{Color, Draw2d};
use crate::input::{
    CaptureChange, InputEvent, InputScript, InputState, Key, Modifiers, MouseButton,
    PointerLocation, ScrollPhase, WheelDelta, WheelEvent, WheelPosition,
};
use crate::presentation::{PresentationConfig, PresentationDraw2d, PresentationFrame};
#[cfg(feature = "profiling")]
use crate::profiling::{ProfileControl, ProfileEvent, RenderSample, UpdateSample};
use crate::rendering::{
    CaptureError, CapturedFrame, HeadlessRenderer, RenderFrame, Renderer, drawable_size,
};
use crate::timing::{
    RedrawRate, RedrawTiming, UPDATE_INTERVAL, UpdateTiming, update_interval_from_hz,
    validate_update_interval,
};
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// An invalid application configuration was supplied before startup.
    InvalidConfig(String),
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
            Self::InvalidConfig(message) => {
                write!(formatter, "Invalid application configuration: {message}")
            }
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

mod sealed {
    pub trait AcceptsState {}
    impl AcceptsState for super::LegacyMode {}
    impl AcceptsState for super::PresentedMode {}
}

/// Rendering mode marker for single-layer [`Draw2d`] applications (the default).
#[derive(Debug, Default)]
pub struct LegacyMode;

/// Rendering mode marker for configured world + overlay [`PresentationFrame`] applications.
#[derive(Debug)]
pub struct PresentedMode {
    config: PresentationConfig,
}

/// Rendering mode marker for configured [`PresentationFrame`] applications with an
/// independently paced redraw callback.
pub struct PresentedRedrawMode<'a, T> {
    config: PresentationConfig,
    redraw: Redraw<'a, T>,
}

type InitCallback<'a, T> = Box<dyn FnOnce(&mut Renderer) -> Result<T, String> + 'a>;
type TextureInit<'a, T> = Box<dyn FnOnce(&mut TextureRegistry<'_>) -> Result<T, String> + 'a>;

enum Initializer<'a, T> {
    Ready(T),
    WithTextures(TextureInit<'a, T>),
}

impl<'a, T: 'a> Initializer<'a, T> {
    fn into_callback(self) -> InitCallback<'a, T> {
        match self {
            Self::Ready(state) => Box::new(move |_| Ok(state)),
            Self::WithTextures(init) => Box::new(move |renderer| {
                let mut registry = renderer.texture_registry().map_err(|e| e.to_string())?;
                init(&mut registry)
            }),
        }
    }

    fn into_headless_state(self) -> Result<T, ApplicationError> {
        match self {
            Self::Ready(state) => Ok(state),
            Self::WithTextures(_) => Err(ApplicationError::InvalidConfig(
                "headless execution does not support startup GPU texture registration; use with_state or build_headless_with_renderer instead"
                    .to_owned(),
            )),
        }
    }

    fn into_headless_state_with_renderer(
        self,
        renderer: &mut HeadlessRenderer,
    ) -> Result<(T, bool), ApplicationError> {
        match self {
            Self::Ready(state) => Ok((state, false)),
            Self::WithTextures(init) => {
                let mut registry = renderer
                    .texture_registry()
                    .map_err(|e| ApplicationError::GraphicsInitialization(e.to_string()))?;
                let state =
                    init(&mut registry).map_err(ApplicationError::GraphicsInitialization)?;
                Ok((state, true))
            }
        }
    }
}

/// Summary of a completed headless run, owning the final application state.
#[derive(Debug)]
#[non_exhaustive]
pub struct HeadlessRunReport<T> {
    pub state: T,
    pub ticks: u64,
    pub elapsed: Duration,
    pub command_count: usize,
    pub world_command_count: usize,
    pub overlay_command_count: usize,
    pub clear_color: Color,
}

/// Deterministic, CPU-only application runner created by [`AppBuilder::build_headless`].
///
/// Steps the application's update callback without creating a native event loop,
/// window, or GPU device, using fixed delta time equal to the builder's
/// `configured_update_interval()` and optional scripted input ([`InputScript`]).
pub struct HeadlessApp<T, F, M = LegacyMode> {
    window: WindowConfig,
    update_interval: Duration,
    ticks: u64,
    state: T,
    update: F,
    input: InputState,
    drawing: Draw2d,
    presentation: Option<Box<PresentationFrame>>,
    texture_owner: Option<u64>,
    _mode: PhantomData<M>,
}

impl<T, F, M> HeadlessApp<T, F, M> {
    fn new_common(
        window: WindowConfig,
        update_interval: Duration,
        state: T,
        update: F,
        presentation: Option<PresentationConfig>,
    ) -> Self {
        let mut input = InputState::default();
        input.set_focused(true);
        input.finish_update();
        let drawable = window.width > 0 && window.height > 0;
        let presentation = presentation.map(|config| {
            let mut frame = Box::new(PresentationFrame::new(config));
            frame.observe([window.width, window.height], 1.0, drawable);
            frame
        });
        let mut app = Self {
            window,
            update_interval,
            ticks: 0,
            state,
            update,
            input,
            drawing: Draw2d::default(),
            presentation,
            texture_owner: None,
            _mode: PhantomData,
        };
        app.observe_headless_window();
        app
    }

    /// Binds the texture owner of `renderer` so sprites registered via
    /// [`HeadlessRenderer::texture_registry`] validate during subsequent ticks.
    pub fn bind_textures(&mut self, renderer: &HeadlessRenderer) {
        self.texture_owner = renderer.texture_owner();
    }

    /// Returns a shared reference to the current application state.
    pub fn state(&self) -> &T {
        &self.state
    }

    /// Returns a mutable reference to the current application state.
    pub fn state_mut(&mut self) -> &mut T {
        &mut self.state
    }

    /// Consumes the headless runner and returns the final application state.
    pub fn into_state(self) -> T {
        self.state
    }

    /// Returns the number of completed update ticks.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// Returns the total deterministic simulated time (`ticks * update_interval`).
    pub fn elapsed(&self) -> Duration {
        scaled_duration(self.update_interval, self.ticks)
    }

    /// Returns the fixed delta time delivered on each update tick.
    pub fn update_interval(&self) -> Duration {
        self.update_interval
    }

    /// Returns the configured logical window dimensions.
    pub fn window_config(&self) -> &WindowConfig {
        &self.window
    }

    /// Returns the current input state (after the most recent completed tick).
    pub fn input(&self) -> &InputState {
        &self.input
    }

    fn metrics(&self) -> Option<WindowMetrics> {
        WindowMetrics::new([self.window.width, self.window.height], 1.0).ok()
    }

    fn observe_headless_window(&mut self) {
        let drawable = self.window.width > 0 && self.window.height > 0;
        self.input.observe_window(WindowState {
            physical_size: [self.window.width, self.window.height],
            scale_factor: 1.0,
            focused: self.input.is_focused(),
            active: Some(self.input.is_focused()),
            minimized: Some(false),
            maximized: false,
            occluded: false,
            drawable,
        });
    }

    fn apply_script_for_current_tick(&mut self, script: &InputScript) {
        let metrics = self.metrics();
        for action in script.actions_at(self.ticks) {
            self.input
                .apply_script_action(action, metrics, self.presentation.as_deref_mut());
        }
        self.observe_headless_window();
    }
}

impl<T, F> HeadlessApp<T, F, LegacyMode>
where
    F: FnMut(&mut T, Duration, &InputState, &mut Draw2d),
{
    /// Advances one fixed-delta update tick with no new scripted input.
    pub fn step(&mut self) {
        self.step_one(None);
    }

    /// Advances `ticks` fixed-delta update ticks with no new scripted input.
    pub fn step_ticks(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.step_one(None);
        }
    }

    /// Advances `ticks` fixed-delta update ticks, applying actions in `script`
    /// scheduled for each 0-based tick index.
    pub fn step_with_script(&mut self, ticks: u64, script: &InputScript) {
        for _ in 0..ticks {
            self.step_one(Some(script));
        }
    }

    fn step_one(&mut self, script: Option<&InputScript>) {
        if let Some(script) = script {
            self.apply_script_for_current_tick(script);
        } else {
            self.observe_headless_window();
        }
        self.drawing
            .begin_frame((self.window.width as f32, self.window.height as f32));
        self.drawing.texture_owner = self.texture_owner;
        (self.update)(
            &mut self.state,
            self.update_interval,
            &self.input,
            &mut self.drawing,
        );
        self.input.finish_update();
        self.ticks = self.ticks.saturating_add(1);
    }

    /// Returns the retained [`Draw2d`] frame from the latest tick.
    pub fn draw(&self) -> &Draw2d {
        &self.drawing
    }

    /// Returns a mutable reference to the retained [`Draw2d`] frame.
    pub fn draw_mut(&mut self) -> &mut Draw2d {
        &mut self.drawing
    }

    /// Renders the retained [`Draw2d`] frame from the latest tick into an
    /// offscreen RGBA8 [`CapturedFrame`] using `renderer`.
    pub fn capture_frame(
        &mut self,
        renderer: &mut HeadlessRenderer,
    ) -> Result<CapturedFrame, CaptureError> {
        renderer.render_draw2d(&mut self.drawing, self.window.width, self.window.height)
    }

    /// Returns the total retained command count recorded on the latest tick.
    pub fn command_count(&self) -> usize {
        self.drawing.command_count()
    }

    /// Returns the clear color recorded on the latest tick.
    pub fn clear_color(&self) -> Color {
        self.drawing.clear_color()
    }

    /// Consumes the runner and returns a summary report owning the final state.
    pub fn into_report(self) -> HeadlessRunReport<T> {
        let elapsed = self.elapsed();
        let command_count = self.drawing.command_count();
        let clear_color = self.drawing.clear_color();
        HeadlessRunReport {
            state: self.state,
            ticks: self.ticks,
            elapsed,
            command_count,
            world_command_count: 0,
            overlay_command_count: 0,
            clear_color,
        }
    }
}

impl<T, F> HeadlessApp<T, F, PresentedMode>
where
    F: FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
{
    /// Advances one fixed-delta update tick with no new scripted input.
    pub fn step(&mut self) {
        self.step_one(None);
    }

    /// Advances `ticks` fixed-delta update ticks with no new scripted input.
    pub fn step_ticks(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.step_one(None);
        }
    }

    /// Advances `ticks` fixed-delta update ticks, applying actions in `script`
    /// scheduled for each 0-based tick index.
    pub fn step_with_script(&mut self, ticks: u64, script: &InputScript) {
        for _ in 0..ticks {
            self.step_one(Some(script));
        }
    }

    fn step_one(&mut self, script: Option<&InputScript>) {
        if let Some(script) = script {
            self.apply_script_for_current_tick(script);
        } else {
            self.observe_headless_window();
        }
        let drawable = self.window.width > 0 && self.window.height > 0;
        let frame = self
            .presentation
            .as_deref_mut()
            .expect("presented headless app owns a PresentationFrame");
        frame.observe([self.window.width, self.window.height], 1.0, drawable);
        frame.begin_frame(self.texture_owner);
        (self.update)(&mut self.state, self.update_interval, &self.input, frame);
        self.input.finish_update();
        frame.finish_update();
        if let Ok(prepared) = frame.prepare_world() {
            frame.did_present(prepared);
        }
        self.ticks = self.ticks.saturating_add(1);
    }

    /// Returns the retained [`PresentationFrame`] from the latest tick.
    pub fn frame(&self) -> &PresentationFrame {
        self.presentation
            .as_deref()
            .expect("presented headless app owns a PresentationFrame")
    }

    /// Returns a mutable reference to the retained [`PresentationFrame`].
    pub fn frame_mut(&mut self) -> &mut PresentationFrame {
        self.presentation
            .as_deref_mut()
            .expect("presented headless app owns a PresentationFrame")
    }

    /// Renders the retained [`PresentationFrame`] from the latest tick into an
    /// offscreen RGBA8 [`CapturedFrame`] using `renderer`.
    pub fn capture_frame(
        &mut self,
        renderer: &mut HeadlessRenderer,
    ) -> Result<CapturedFrame, CaptureError> {
        let width = self.window.width;
        let height = self.window.height;
        let frame = self
            .presentation
            .as_deref_mut()
            .expect("presented headless app owns a PresentationFrame");
        renderer.render_presentation(frame, width, height)
    }

    /// Returns the retained world-layer command count from the latest tick.
    pub fn world_command_count(&self) -> usize {
        self.frame().world_command_count()
    }

    /// Returns the retained overlay-layer command count from the latest tick.
    pub fn overlay_command_count(&self) -> usize {
        self.frame().overlay_command_count()
    }

    /// Returns the combined world + overlay command count from the latest tick.
    pub fn command_count(&self) -> usize {
        self.world_command_count() + self.overlay_command_count()
    }

    /// Returns the configured background clear color from the latest tick.
    pub fn background_color(&self) -> Color {
        self.frame().background()
    }

    /// Consumes the runner and returns a summary report owning the final state.
    pub fn into_report(self) -> HeadlessRunReport<T> {
        let elapsed = self.elapsed();
        let world_command_count = self.world_command_count();
        let overlay_command_count = self.overlay_command_count();
        let clear_color = self.background_color();
        HeadlessRunReport {
            state: self.state,
            ticks: self.ticks,
            elapsed,
            command_count: world_command_count + overlay_command_count,
            world_command_count,
            overlay_command_count,
            clear_color,
        }
    }
}

fn scaled_duration(interval: Duration, ticks: u64) -> Duration {
    let nanos = interval.as_nanos().saturating_mul(u128::from(ticks));
    let secs = (nanos / 1_000_000_000).min(u128::from(u64::MAX)) as u64;
    let subsec = (nanos % 1_000_000_000) as u32;
    Duration::new(secs, subsec)
}

/// Composable builder for launching a native Gamorama5000 application.
///
/// Start with [`AppBuilder::new`], chain any orthogonal options (`start`,
/// `update_rate_hz` / `update_interval`, `presentation`, `with_state` /
/// `with_textures`, `redraw`), and finish with [`run`](Self::run) or
/// [`run_interactive`](Self::run_interactive) (or the `profiling`-gated
/// `run_profiled*` methods).
///
/// Invalid mode combinations are prevented at compile time:
/// - `redraw` requires `presentation` first.
/// - `with_state` and `with_textures` must be called before `redraw` binds `&T`.
///
/// ```compile_fail
/// use gamorama5000_engine::{AppBuilder, RedrawRate, WindowConfig};
///
/// // Calling `redraw` without `presentation` is rejected at compile time.
/// AppBuilder::new(WindowConfig {
///     title: "Invalid".into(),
///     width: 640,
///     height: 480,
/// })
/// .redraw(RedrawRate::new(60).unwrap(), |_, _, _| {});
/// ```
///
/// ```compile_fail
/// use gamorama5000_engine::{
///     AppBuilder, RedrawRate, WindowConfig, presentation::PresentationConfig,
/// };
///
/// // Replacing state after `redraw` has already bound `&T` is rejected at compile time.
/// AppBuilder::new(WindowConfig {
///     title: "Invalid".into(),
///     width: 640,
///     height: 480,
/// })
/// .presentation(PresentationConfig::default())
/// .redraw(RedrawRate::new(60).unwrap(), |_, _, _| {})
/// .with_state(42_u32);
/// ```
///
/// # Examples
///
/// Minimal 2D application with default 60 Hz updates:
/// ```no_run
/// use gamorama5000_engine::{AppBuilder, Color, WindowConfig};
///
/// AppBuilder::new(WindowConfig {
///     title: "Minimal".into(),
///     width: 800,
///     height: 600,
/// })
/// .run(|_, _delta, _input, draw| {
///     draw.set_clear_color(Color::rgba(0.1, 0.1, 0.15, 1.0));
/// })?;
/// # Ok::<(), gamorama5000_engine::ApplicationError>(())
/// ```
///
/// Configured stateful application without startup textures:
/// ```no_run
/// use gamorama5000_engine::{
///     AppBuilder, Color, WindowConfig, presentation::PresentationConfig,
/// };
///
/// AppBuilder::new(WindowConfig {
///     title: "Stateful".into(),
///     width: 800,
///     height: 600,
/// })
/// .presentation(PresentationConfig::default())
/// .with_state(0.0_f32)
/// .run(|angle, delta, _input, frame| {
///     *angle += delta.as_secs_f32();
///     frame
///         .world()
///         .fill_circle(*angle * 10.0, 0.0, 12.0, Color::rgba(0.2, 0.8, 0.6, 1.0));
/// })?;
/// # Ok::<(), gamorama5000_engine::ApplicationError>(())
/// ```
///
/// Configured interactive application with maximized startup, textures, custom
/// cadence, and independent redraw:
/// ```no_run
/// use gamorama5000_engine::{
///     AppBuilder, Color, RedrawRate, WindowConfig, WindowStart,
///     presentation::PresentationConfig,
/// };
///
/// AppBuilder::new(WindowConfig {
///     title: "Configured".into(),
///     width: 1280,
///     height: 720,
/// })
/// .start(WindowStart::Maximized)
/// .update_rate_hz(120)?
/// .presentation(PresentationConfig::default())
/// .with_textures(|_textures| Ok(0.0_f32))
/// .redraw(RedrawRate::new(120).unwrap(), |x, _obs, draw| {
///     draw.world()
///         .fill_circle(*x, 120.0, 10.0, Color::rgba(0.2, 0.7, 1.0, 1.0));
/// })
/// .run_interactive(|x, delta, _input, _frame, window| {
///     *x += 30.0 * delta.as_secs_f32();
///     if window.close_request().is_some() {
///         window.request_exit();
///     }
/// })?;
/// # Ok::<(), gamorama5000_engine::ApplicationError>(())
/// ```
pub struct AppBuilder<'a, T = (), M = LegacyMode> {
    window: WindowConfig,
    start: WindowStart,
    update_interval: Duration,
    initialize: Initializer<'a, T>,
    mode: M,
}

impl<'a> AppBuilder<'a, (), LegacyMode> {
    /// Creates a new builder with default windowed startup and 60 Hz updates.
    pub fn new(window: WindowConfig) -> Self {
        Self {
            window,
            start: WindowStart::Windowed,
            update_interval: UPDATE_INTERVAL,
            initialize: Initializer::Ready(()),
            mode: LegacyMode,
        }
    }
}

impl<'a, T, M> AppBuilder<'a, T, M> {
    /// Selects the initial native window state (windowed or maximized).
    pub fn start(mut self, start: WindowStart) -> Self {
        self.start = start;
        self
    }

    /// Sets the target fixed update cadence in Hz (1..=1000).
    ///
    /// Returns [`ApplicationError::InvalidConfig`] for `0` or rates above `1000`.
    pub fn update_rate_hz(mut self, hz: u16) -> Result<Self, ApplicationError> {
        self.update_interval = update_interval_from_hz(hz)
            .map_err(|message| ApplicationError::InvalidConfig(message.to_owned()))?;
        Ok(self)
    }

    /// Sets the target fixed update interval (1 ms..=1 s).
    ///
    /// Returns [`ApplicationError::InvalidConfig`] for zero or out-of-range durations.
    pub fn update_interval(mut self, interval: Duration) -> Result<Self, ApplicationError> {
        self.update_interval = validate_update_interval(interval)
            .map_err(|message| ApplicationError::InvalidConfig(message.to_owned()))?;
        Ok(self)
    }

    /// Returns the configured window settings.
    pub fn window_config(&self) -> &WindowConfig {
        &self.window
    }

    /// Returns the configured initial window startup state.
    pub fn window_start(&self) -> WindowStart {
        self.start
    }

    /// Returns the configured target update interval.
    pub fn configured_update_interval(&self) -> Duration {
        self.update_interval
    }

    fn window_attributes(&self) -> WindowAttributes {
        self.start.attributes(&self.window)
    }
}

impl<'a, M: sealed::AcceptsState> AppBuilder<'a, (), M> {
    /// Supplies initial application state without registering startup textures.
    pub fn with_state<T: 'a>(self, state: T) -> AppBuilder<'a, T, M> {
        AppBuilder {
            window: self.window,
            start: self.start,
            update_interval: self.update_interval,
            initialize: Initializer::Ready(state),
            mode: self.mode,
        }
    }

    /// Registers immutable GPU textures after renderer startup and produces
    /// application state `T` borrowed by the update (and optional redraw) callback.
    pub fn with_textures<T: 'a>(
        self,
        initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError> + 'a,
    ) -> AppBuilder<'a, T, M> {
        self.try_with_textures(initialize)
    }

    /// Registers immutable GPU textures and initializes application state `T`,
    /// accepting any `Display` error (such as `Box<dyn Error>`, `AssetError`,
    /// `FontError`, `PhysicsError`, or `TextureError`) and surfacing failures as
    /// [`ApplicationError::GraphicsInitialization`].
    pub fn try_with_textures<T: 'a, E: fmt::Display>(
        self,
        initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, E> + 'a,
    ) -> AppBuilder<'a, T, M> {
        AppBuilder {
            window: self.window,
            start: self.start,
            update_interval: self.update_interval,
            initialize: Initializer::WithTextures(Box::new(move |textures| {
                initialize(textures).map_err(|err| err.to_string())
            })),
            mode: self.mode,
        }
    }
}

impl<'a, T: 'a> AppBuilder<'a, T, LegacyMode> {
    /// Switches to configured world + overlay presentation.
    pub fn presentation(self, config: PresentationConfig) -> AppBuilder<'a, T, PresentedMode> {
        AppBuilder {
            window: self.window,
            start: self.start,
            update_interval: self.update_interval,
            initialize: self.initialize,
            mode: PresentedMode { config },
        }
    }

    /// Builds a deterministic CPU-only [`HeadlessApp`] without opening a window
    /// or initializing a GPU device.
    ///
    /// Returns [`ApplicationError::InvalidConfig`] if `with_textures` or
    /// `try_with_textures` was used; use [`Self::build_headless_with_renderer`]
    /// to initialize GPU textures on a [`HeadlessRenderer`].
    pub fn build_headless<F>(
        self,
        update: F,
    ) -> Result<HeadlessApp<T, F, LegacyMode>, ApplicationError>
    where
        F: FnMut(&mut T, Duration, &InputState, &mut Draw2d),
    {
        let state = self.initialize.into_headless_state()?;
        Ok(HeadlessApp::new_common(
            self.window,
            self.update_interval,
            state,
            update,
            None,
        ))
    }

    /// Builds a [`HeadlessApp`] using `renderer` to execute any startup
    /// `with_textures` / `try_with_textures` initializer and automatically
    /// binds the renderer's texture owner to the headless app.
    pub fn build_headless_with_renderer<F>(
        self,
        renderer: &mut HeadlessRenderer,
        update: F,
    ) -> Result<HeadlessApp<T, F, LegacyMode>, ApplicationError>
    where
        F: FnMut(&mut T, Duration, &InputState, &mut Draw2d),
    {
        let (state, bound) = self
            .initialize
            .into_headless_state_with_renderer(renderer)?;
        let mut app =
            HeadlessApp::new_common(self.window, self.update_interval, state, update, None);
        if bound {
            app.bind_textures(renderer);
        }
        Ok(app)
    }

    /// Runs `ticks` deterministic fixed-delta updates headlessly using `script`.
    ///
    /// ```
    /// use gamorama5000_engine::{AppBuilder, Color, InputScript, Key, WindowConfig};
    ///
    /// let script = InputScript::new().key_hold(1, 4, Key::D);
    /// let report = AppBuilder::new(WindowConfig {
    ///     title: "Headless".into(),
    ///     width: 640,
    ///     height: 360,
    /// })
    /// .update_rate_hz(50)?
    /// .with_state(0.0_f32)
    /// .run_headless(5, &script, |x, delta, input, draw| {
    ///     if input.is_key_down(Key::D) {
    ///         *x += 100.0 * delta.as_secs_f32();
    ///     }
    ///     draw.set_clear_color(Color::rgba(0.1, 0.2, 0.3, 1.0));
    ///     draw.fill_circle(*x, 180.0, 12.0, Color::WHITE);
    /// })?;
    /// assert_eq!(report.ticks, 5);
    /// assert!((report.state - 6.0).abs() < 1e-4);
    /// assert_eq!(report.command_count, 1);
    /// # Ok::<(), gamorama5000_engine::ApplicationError>(())
    /// ```
    pub fn run_headless(
        self,
        ticks: u64,
        script: &InputScript,
        update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d),
    ) -> Result<HeadlessRunReport<T>, ApplicationError> {
        let mut app = self.build_headless(update)?;
        app.step_with_script(ticks, script);
        Ok(app.into_report())
    }

    /// Opens the window and runs `update` with immediate native close handling.
    pub fn run(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d),
    ) -> Result<(), ApplicationError> {
        self.launch(false, None, None, move |state, delta, input, frame, _| {
            update(state, delta, input, frame.legacy())
        })
    }

    /// Opens the window and runs `update` with [`WindowControl`] and managed close handling.
    pub fn run_interactive(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d, &mut WindowControl<'_>),
    ) -> Result<(), ApplicationError> {
        self.launch(
            true,
            None,
            None,
            move |state, delta, input, frame, window| {
                update(state, delta, input, frame.legacy(), window)
            },
        )
    }

    /// Opens the window and runs `update` with profiling events and immediate close handling.
    #[cfg(feature = "profiling")]
    pub fn run_profiled(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        self.launch_profiled(
            false,
            None,
            None,
            move |state, delta, input, frame, _| update(state, delta, input, frame.legacy()),
            observe,
        )
    }

    /// Opens the window and runs `update` with profiling events, [`WindowControl`], and managed close handling.
    #[cfg(feature = "profiling")]
    pub fn run_profiled_interactive(
        self,
        mut update: impl FnMut(
            &mut T,
            Duration,
            &InputState,
            &mut Draw2d,
            &mut WindowControl<'_>,
        ) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        self.launch_profiled(
            true,
            None,
            None,
            move |state, delta, input, frame, window| {
                update(state, delta, input, frame.legacy(), window)
            },
            observe,
        )
    }
}

impl<'a, T: 'a> AppBuilder<'a, T, PresentedMode> {
    /// Returns the configured presentation settings.
    pub fn presentation_config(&self) -> &PresentationConfig {
        &self.mode.config
    }

    /// Builds a deterministic CPU-only [`HeadlessApp`] in configured presentation
    /// mode without opening a window or initializing a GPU device.
    ///
    /// Returns [`ApplicationError::InvalidConfig`] if `with_textures` or
    /// `try_with_textures` was used; use [`Self::build_headless_with_renderer`]
    /// to initialize GPU textures on a [`HeadlessRenderer`].
    pub fn build_headless<F>(
        self,
        update: F,
    ) -> Result<HeadlessApp<T, F, PresentedMode>, ApplicationError>
    where
        F: FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
    {
        let state = self.initialize.into_headless_state()?;
        Ok(HeadlessApp::new_common(
            self.window,
            self.update_interval,
            state,
            update,
            Some(self.mode.config),
        ))
    }

    /// Builds a [`HeadlessApp`] in configured presentation mode using
    /// `renderer` to execute any startup `with_textures` / `try_with_textures`
    /// initializer and automatically binds the renderer's texture owner.
    pub fn build_headless_with_renderer<F>(
        self,
        renderer: &mut HeadlessRenderer,
        update: F,
    ) -> Result<HeadlessApp<T, F, PresentedMode>, ApplicationError>
    where
        F: FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
    {
        let (state, bound) = self
            .initialize
            .into_headless_state_with_renderer(renderer)?;
        let mut app = HeadlessApp::new_common(
            self.window,
            self.update_interval,
            state,
            update,
            Some(self.mode.config),
        );
        if bound {
            app.bind_textures(renderer);
        }
        Ok(app)
    }

    /// Runs `ticks` deterministic fixed-delta updates headlessly in configured
    /// presentation mode using `script`.
    pub fn run_headless(
        self,
        ticks: u64,
        script: &InputScript,
        update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
    ) -> Result<HeadlessRunReport<T>, ApplicationError> {
        let mut app = self.build_headless(update)?;
        app.step_with_script(ticks, script);
        Ok(app.into_report())
    }

    /// Attaches an independently paced redraw callback capped by `rate`.
    pub fn redraw(
        self,
        rate: RedrawRate,
        draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'a,
    ) -> AppBuilder<'a, T, PresentedRedrawMode<'a, T>> {
        AppBuilder {
            window: self.window,
            start: self.start,
            update_interval: self.update_interval,
            initialize: self.initialize,
            mode: PresentedRedrawMode {
                config: self.mode.config,
                redraw: Redraw::new(rate, draw),
            },
        }
    }

    /// Opens the window and runs `update` with immediate native close handling.
    pub fn run(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
    ) -> Result<(), ApplicationError> {
        let presentation = self.mode.config;
        self.launch(
            false,
            Some(presentation),
            None,
            move |state, delta, input, frame, _| update(state, delta, input, frame.configured()),
        )
    }

    /// Opens the window and runs `update` with [`WindowControl`] and managed close handling.
    pub fn run_interactive(
        self,
        mut update: impl FnMut(
            &mut T,
            Duration,
            &InputState,
            &mut PresentationFrame,
            &mut WindowControl<'_>,
        ),
    ) -> Result<(), ApplicationError> {
        let presentation = self.mode.config;
        self.launch(
            true,
            Some(presentation),
            None,
            move |state, delta, input, frame, window| {
                update(state, delta, input, frame.configured(), window)
            },
        )
    }

    /// Opens the window and runs `update` with profiling events and immediate close handling.
    #[cfg(feature = "profiling")]
    pub fn run_profiled(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        let presentation = self.mode.config;
        self.launch_profiled(
            false,
            Some(presentation),
            None,
            move |state, delta, input, frame, _| update(state, delta, input, frame.configured()),
            observe,
        )
    }

    /// Opens the window and runs `update` with profiling events, [`WindowControl`], and managed close handling.
    #[cfg(feature = "profiling")]
    pub fn run_profiled_interactive(
        self,
        mut update: impl FnMut(
            &mut T,
            Duration,
            &InputState,
            &mut PresentationFrame,
            &mut WindowControl<'_>,
        ) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        let presentation = self.mode.config;
        self.launch_profiled(
            true,
            Some(presentation),
            None,
            move |state, delta, input, frame, window| {
                update(state, delta, input, frame.configured(), window)
            },
            observe,
        )
    }
}

impl<'a, T: 'a> AppBuilder<'a, T, PresentedRedrawMode<'a, T>> {
    /// Returns the configured presentation settings.
    pub fn presentation_config(&self) -> &PresentationConfig {
        &self.mode.config
    }

    /// Returns the configured independent redraw rate ceiling.
    pub fn redraw_rate(&self) -> RedrawRate {
        self.mode.redraw.rate
    }

    /// Opens the window and runs `update` with immediate native close handling.
    pub fn run(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &PresentationFrame),
    ) -> Result<(), ApplicationError> {
        let PresentedRedrawMode { config, redraw } = self.mode;
        let attributes = self.start.attributes(&self.window);
        launch_unprofiled(
            attributes,
            self.update_interval,
            Some(config),
            Some(redraw),
            false,
            self.initialize.into_callback(),
            move |state, delta, input, frame, _| update(state, delta, input, frame.configured()),
        )
    }

    /// Opens the window and runs `update` with [`WindowControl`] and managed close handling.
    pub fn run_interactive(
        self,
        mut update: impl FnMut(
            &mut T,
            Duration,
            &InputState,
            &PresentationFrame,
            &mut WindowControl<'_>,
        ),
    ) -> Result<(), ApplicationError> {
        let PresentedRedrawMode { config, redraw } = self.mode;
        let attributes = self.start.attributes(&self.window);
        launch_unprofiled(
            attributes,
            self.update_interval,
            Some(config),
            Some(redraw),
            true,
            self.initialize.into_callback(),
            move |state, delta, input, frame, window| {
                update(state, delta, input, frame.configured(), window)
            },
        )
    }

    /// Opens the window and runs `update` with profiling events and immediate close handling.
    #[cfg(feature = "profiling")]
    pub fn run_profiled(
        self,
        mut update: impl FnMut(&mut T, Duration, &InputState, &PresentationFrame) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        let PresentedRedrawMode { config, redraw } = self.mode;
        let attributes = self.start.attributes(&self.window);
        run_application(
            attributes,
            self.update_interval,
            Some(config),
            Some(redraw),
            false,
            self.initialize.into_callback(),
            move |state, delta, input, frame, _| update(state, delta, input, frame.configured()),
            Some(Box::new(observe)),
        )
    }

    /// Opens the window and runs `update` with profiling events, [`WindowControl`], and managed close handling.
    #[cfg(feature = "profiling")]
    pub fn run_profiled_interactive(
        self,
        mut update: impl FnMut(
            &mut T,
            Duration,
            &InputState,
            &PresentationFrame,
            &mut WindowControl<'_>,
        ) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        let PresentedRedrawMode { config, redraw } = self.mode;
        let attributes = self.start.attributes(&self.window);
        run_application(
            attributes,
            self.update_interval,
            Some(config),
            Some(redraw),
            true,
            self.initialize.into_callback(),
            move |state, delta, input, frame, window| {
                update(state, delta, input, frame.configured(), window)
            },
            Some(Box::new(observe)),
        )
    }
}

impl<'a, T: 'a, M> AppBuilder<'a, T, M> {
    fn launch(
        self,
        managed_close: bool,
        presentation: Option<PresentationConfig>,
        redraw: Option<Redraw<'a, T>>,
        update: impl FnMut(&mut T, Duration, &InputState, RenderFrame<'_>, &mut WindowControl<'_>),
    ) -> Result<(), ApplicationError> {
        let attributes = self.window_attributes();
        launch_unprofiled(
            attributes,
            self.update_interval,
            presentation,
            redraw,
            managed_close,
            self.initialize.into_callback(),
            update,
        )
    }

    #[cfg(feature = "profiling")]
    fn launch_profiled(
        self,
        managed_close: bool,
        presentation: Option<PresentationConfig>,
        redraw: Option<Redraw<'a, T>>,
        update: impl FnMut(
            &mut T,
            Duration,
            &InputState,
            RenderFrame<'_>,
            &mut WindowControl<'_>,
        ) -> ProfileControl,
        observe: impl FnMut(ProfileEvent) + 'a,
    ) -> Result<(), ApplicationError> {
        let attributes = self.window_attributes();
        run_application(
            attributes,
            self.update_interval,
            presentation,
            redraw,
            managed_close,
            self.initialize.into_callback(),
            update,
            Some(Box::new(observe)),
        )
    }
}

fn launch_unprofiled<'a, T>(
    attributes: WindowAttributes,
    update_interval: Duration,
    presentation: Option<PresentationConfig>,
    redraw: Option<Redraw<'a, T>>,
    managed_close: bool,
    initialize: InitCallback<'a, T>,
    update: impl FnMut(&mut T, Duration, &InputState, RenderFrame<'_>, &mut WindowControl<'_>),
) -> Result<(), ApplicationError> {
    #[cfg(not(feature = "profiling"))]
    {
        run_application(
            attributes,
            update_interval,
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
            update_interval,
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
/// Prefer [`AppBuilder`] for new code.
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
    AppBuilder::new(config).run(move |_, delta, input, draw| update(delta, input, draw))
}

/// Registers immutable textures after GPU startup. The initializer's result
/// becomes application state, borrowed by the update callback.
pub fn run_with_textures<T>(
    config: WindowConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d),
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .with_textures(initialize)
        .run(update)
}

/// Runs a configured world view and a full-client logical overlay.
pub fn run_presented(
    config: WindowConfig,
    presentation: PresentationConfig,
    mut update: impl FnMut(Duration, &InputState, &mut PresentationFrame),
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .presentation(presentation)
        .run(move |_, delta, input, frame| update(delta, input, frame))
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
    AppBuilder::new(config)
        .start(start)
        .presentation(presentation)
        .run_interactive(move |_, delta, input, frame, window| update(delta, input, frame, window))
}

/// Initializes texture-backed state and runs the interactive native presentation.
pub fn run_presented_interactive_with_textures<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame, &mut WindowControl<'_>),
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .presentation(presentation)
        .with_textures(initialize)
        .run_interactive(update)
}

/// Initializes texture-backed application state, then runs configured presentation.
pub fn run_presented_with_textures<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .presentation(presentation)
        .with_textures(initialize)
        .run(update)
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
    update: impl FnMut(&mut T, Duration, &InputState, &PresentationFrame),
    draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'static,
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .presentation(presentation)
        .with_textures(initialize)
        .redraw(redraw_rate, draw)
        .run(update)
}

/// Runs the native application with profiling events and an update callback
/// that can end the run by returning [`ProfileControl::Exit`].
#[cfg(feature = "profiling")]
pub fn run_profiled(
    config: WindowConfig,
    mut update: impl FnMut(Duration, &InputState, &mut Draw2d) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    AppBuilder::new(config).run_profiled(
        move |_, delta, input, draw| update(delta, input, draw),
        observe,
    )
}

/// Runs a texture-initialized application with the same profiling events as run_profiled.
#[cfg(feature = "profiling")]
pub fn run_profiled_with_textures<T>(
    config: WindowConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut Draw2d) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .with_textures(initialize)
        .run_profiled(update, observe)
}

/// Profiles configured presentation, including any geometry in both layers.
#[cfg(feature = "profiling")]
pub fn run_profiled_presented_with_textures<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .presentation(presentation)
        .with_textures(initialize)
        .run_profiled(update, observe)
}

/// Profile independently paced configured draws. The update callback can
/// end the run by returning `ProfileControl::Exit`.
#[cfg(feature = "profiling")]
pub fn run_profiled_presented_with_redraw<T>(
    config: WindowConfig,
    presentation: PresentationConfig,
    redraw_rate: RedrawRate,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &PresentationFrame) -> ProfileControl,
    draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'static,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> {
    AppBuilder::new(config)
        .presentation(presentation)
        .with_textures(initialize)
        .redraw(redraw_rate, draw)
        .run_profiled(update, observe)
}

type DrawCallback<'a, T> = dyn FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'a;

struct Redraw<'a, T> {
    rate: RedrawRate,
    draw: Box<DrawCallback<'a, T>>,
    timing: RedrawTiming,
    completed_update: Option<(u64, Instant)>,
}

impl<'a, T> Redraw<'a, T> {
    fn new(
        rate: RedrawRate,
        draw: impl FnMut(&T, DrawObservation, &mut PresentationDraw2d<'_>) + 'a,
    ) -> Self {
        Self {
            rate,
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

#[allow(
    clippy::too_many_arguments,
    reason = "Internal single-runner entry unpacks AppBuilder fields"
)]
fn run_application<'a, T>(
    attributes: WindowAttributes,
    update_interval: Duration,
    presentation: Option<PresentationConfig>,
    redraw: Option<Redraw<'a, T>>,
    managed_close: bool,
    initialize: InitCallback<'a, T>,
    update: impl FnMut(
        &mut T,
        Duration,
        &InputState,
        RenderFrame<'_>,
        &mut WindowControl<'_>,
    ) -> UpdateControl,
    #[cfg(feature = "profiling")] observe: Option<Box<dyn FnMut(ProfileEvent) + 'a>>,
) -> Result<(), ApplicationError> {
    let event_loop =
        EventLoop::new().map_err(|error| ApplicationError::EventLoopCreation(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut application = Application {
        attributes,
        update_interval,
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

struct Application<'a, I, F, T> {
    attributes: WindowAttributes,
    update_interval: Duration,
    initialize: Option<I>,
    state: Option<T>,
    update: F,
    redraw: Option<Redraw<'a, T>>,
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
    profile: Option<ProfileObserver<'a>>,
}

#[cfg(feature = "profiling")]
struct ProfileObserver<'a> {
    observe: Box<dyn FnMut(ProfileEvent) + 'a>,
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
impl ProfileObserver<'_> {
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

impl<I, F, T> ApplicationHandler for Application<'_, I, F, T>
where
    I: FnOnce(&mut Renderer) -> Result<T, String>,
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
        self.timing = Some(UpdateTiming::with_interval(ready_at, self.update_interval));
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

    #[test]
    fn app_builder_defaults_match_legacy_windowed_60hz() {
        let config = WindowConfig {
            title: "Defaults".into(),
            width: 800,
            height: 600,
        };
        let builder = AppBuilder::new(config.clone());
        assert_eq!(builder.window_config(), &config);
        assert_eq!(builder.window_start(), WindowStart::Windowed);
        assert_eq!(builder.configured_update_interval(), UPDATE_INTERVAL);
        let attributes = builder.window_attributes();
        assert_eq!(attributes.title, "Defaults");
        assert!(!attributes.maximized);
        assert!(attributes.resizable);
    }

    #[test]
    fn app_builder_composes_orthogonal_options_in_either_order() {
        let config = WindowConfig {
            title: "Composed".into(),
            width: 1280,
            height: 720,
        };
        let presentation = PresentationConfig::default();
        let redraw_rate = RedrawRate::new(120).unwrap();

        // Order A: start -> update_rate_hz -> presentation -> with_textures -> redraw
        let a = AppBuilder::new(config.clone())
            .start(WindowStart::Maximized)
            .update_rate_hz(120)
            .unwrap()
            .presentation(presentation)
            .with_textures(|_| Ok(7_u32))
            .redraw(redraw_rate, |_state, _obs, _draw| {});
        assert_eq!(a.window_config(), &config);
        assert_eq!(a.window_start(), WindowStart::Maximized);
        assert_eq!(
            a.configured_update_interval(),
            Duration::from_nanos(1_000_000_000_u64.div_ceil(120))
        );
        assert_eq!(a.presentation_config().visibility, presentation.visibility);
        assert_eq!(a.presentation_config().background, presentation.background);
        assert_eq!(a.redraw_rate(), redraw_rate);
        assert!(a.window_attributes().maximized);

        // Order B: with_textures -> presentation -> start -> update_interval -> redraw
        let b = AppBuilder::new(config.clone())
            .with_textures(|_| Ok(9_u32))
            .presentation(presentation)
            .start(WindowStart::Maximized)
            .update_interval(Duration::from_millis(10))
            .unwrap()
            .redraw(redraw_rate, |_state, _obs, _draw| {});
        assert_eq!(b.window_start(), WindowStart::Maximized);
        assert_eq!(b.configured_update_interval(), Duration::from_millis(10));
        assert_eq!(b.presentation_config().visibility, presentation.visibility);
        assert_eq!(b.presentation_config().background, presentation.background);
        assert_eq!(b.redraw_rate(), redraw_rate);

        // Order C: with_state without textures, plus presentation and redraw.
        let c = AppBuilder::new(config)
            .with_state(String::from("hello"))
            .presentation(presentation)
            .redraw(RedrawRate::new(60).unwrap(), |state, _obs, _draw| {
                let _ = state.len();
            });
        assert_eq!(c.redraw_rate().hz(), 60);
        assert_eq!(c.configured_update_interval(), UPDATE_INTERVAL);
    }

    #[test]
    fn app_builder_rejects_invalid_update_rates_and_intervals() {
        let make = || {
            AppBuilder::new(WindowConfig {
                title: "Rates".into(),
                width: 640,
                height: 480,
            })
        };

        for bad_hz in [0, 1001, u16::MAX] {
            let err = make().update_rate_hz(bad_hz).err().expect("invalid rate");
            assert!(matches!(err, ApplicationError::InvalidConfig(_)));
            assert!(!err.to_string().is_empty());
        }
        for bad_interval in [
            Duration::ZERO,
            Duration::from_nanos(1),
            Duration::from_micros(999),
            Duration::from_millis(1001),
            Duration::from_secs(10),
        ] {
            let err = make()
                .update_interval(bad_interval)
                .err()
                .expect("invalid interval");
            assert!(matches!(err, ApplicationError::InvalidConfig(_)));
            assert!(!err.to_string().is_empty());
        }

        assert_eq!(
            make()
                .update_rate_hz(1)
                .unwrap()
                .configured_update_interval(),
            Duration::from_secs(1)
        );
        assert_eq!(
            make()
                .update_rate_hz(60)
                .unwrap()
                .configured_update_interval(),
            UPDATE_INTERVAL
        );
        assert_eq!(
            make()
                .update_rate_hz(1000)
                .unwrap()
                .configured_update_interval(),
            Duration::from_millis(1)
        );
        assert_eq!(
            make()
                .update_interval(Duration::from_millis(1))
                .unwrap()
                .configured_update_interval(),
            Duration::from_millis(1)
        );
        assert_eq!(
            make()
                .update_interval(Duration::from_secs(1))
                .unwrap()
                .configured_update_interval(),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn app_builder_supports_non_static_borrows_in_init_and_redraw() {
        let local_label = String::from("stack-borrowed");
        let mut draw_calls = 0_u32;
        let builder = AppBuilder::new(WindowConfig {
            title: "Borrowed".into(),
            width: 640,
            height: 480,
        })
        .presentation(PresentationConfig::default())
        .with_textures(|_| Ok(local_label.as_str()))
        .redraw(RedrawRate::new(60).unwrap(), |label, _obs, _draw| {
            draw_calls += label.len() as u32;
        });
        assert_eq!(builder.redraw_rate().hz(), 60);
        drop(builder);
        assert_eq!(draw_calls, 0);
    }

    #[test]
    fn headless_legacy_app_steps_fixed_delta_and_drives_scripted_input() {
        #[derive(Default)]
        struct Game {
            x: f64,
            presses: u32,
            releases: u32,
            clicks: u32,
            focus_losses: u32,
            last_cursor: Option<(f64, f64)>,
            seen_viewport: (f32, f32),
            seen_deltas: Vec<Duration>,
        }

        let script = InputScript::new()
            .cursor_move(0, 100.0, 50.0)
            .key_hold(1, 4, Key::D) // held on ticks 1, 2, 3; released on tick 4
            .mouse_down(2, MouseButton::Left)
            .mouse_up(3, MouseButton::Left)
            .cursor_leave(4)
            .key_down(5, Key::D)
            .focus_lost(6); // releases D on tick 6

        let clear = Color::rgba(0.15, 0.25, 0.35, 1.0);
        let report = AppBuilder::new(WindowConfig {
            title: "Headless Legacy".into(),
            width: 640,
            height: 360,
        })
        .update_rate_hz(50)
        .unwrap()
        .with_state(Game::default())
        .run_headless(8, &script, |game, delta, input, draw| {
            game.seen_deltas.push(delta);
            game.seen_viewport = draw.viewport_size();
            if input.is_key_pressed(Key::D) {
                game.presses += 1;
            }
            if input.is_key_released(Key::D) {
                game.releases += 1;
            }
            if input.is_key_down(Key::D) {
                game.x += 100.0 * delta.as_secs_f64();
            }
            if input.is_mouse_button_pressed(MouseButton::Left) {
                game.clicks += 1;
            }
            if input.focus_lost() {
                game.focus_losses += 1;
            }
            if let Some(pos) = input.cursor_position() {
                game.last_cursor = Some(pos);
            }
            draw.set_clear_color(clear);
            draw.fill_rectangle(game.x as f32, 10.0, 20.0, 20.0, Color::WHITE);
            draw.fill_circle(game.x as f32, 30.0, 8.0, Color::WHITE);
        })
        .unwrap();

        assert_eq!(report.ticks, 8);
        assert_eq!(report.elapsed, Duration::from_millis(160));
        assert_eq!(report.command_count, 2);
        assert_eq!(report.clear_color, clear);
        assert_eq!(report.state.seen_viewport, (640.0, 360.0));
        assert!(
            report
                .state
                .seen_deltas
                .iter()
                .all(|&d| d == Duration::from_millis(20))
        );
        // Held on ticks 1, 2, 3, and 5 => 4 ticks * 2.0 units = 8.0 units.
        assert!((report.state.x - 8.0).abs() < 1e-12);
        assert_eq!(report.state.presses, 2);
        assert_eq!(report.state.releases, 2);
        assert_eq!(report.state.clicks, 1);
        assert_eq!(report.state.focus_losses, 1);
        assert_eq!(report.state.last_cursor, Some((100.0, 50.0)));

        // Incremental stepping via build_headless matches exact fixed cadence.
        let mut app = AppBuilder::new(WindowConfig {
            title: "Incremental".into(),
            width: 320,
            height: 240,
        })
        .with_state(0_u64)
        .build_headless(|count, delta, _, draw| {
            assert_eq!(delta, UPDATE_INTERVAL);
            *count += 1;
            draw.fill_circle(10.0, 10.0, 5.0, Color::WHITE);
        })
        .unwrap();
        app.step();
        app.step_ticks(3);
        assert_eq!(app.ticks(), 4);
        assert_eq!(*app.state(), 4);
        assert_eq!(app.command_count(), 1);
        assert_eq!(app.draw().command_count(), 1);
        assert_eq!(app.into_state(), 4);
    }

    #[test]
    fn headless_presented_app_tracks_world_overlay_commands_and_pointer_events() {
        #[derive(Default)]
        struct PresentedState {
            ticks_with_metrics: u32,
            ticks_with_presented: u32,
            pointer_button_events: usize,
            last_pointer_logical: Option<[f64; 2]>,
        }

        let script = InputScript::new()
            .cursor_move(1, 200.0, 150.0)
            .mouse_down(1, MouseButton::Left)
            .mouse_up(2, MouseButton::Left);

        let bg = Color::rgba(0.05, 0.1, 0.15, 1.0);
        let mut app = AppBuilder::new(WindowConfig {
            title: "Headless Presented".into(),
            width: 800,
            height: 600,
        })
        .update_interval(Duration::from_millis(16))
        .unwrap()
        .presentation(PresentationConfig::default())
        .with_state(PresentedState::default())
        .build_headless(|state, delta, _input, frame| {
            assert_eq!(delta, Duration::from_millis(16));
            if frame.metrics().is_some() {
                state.ticks_with_metrics += 1;
            }
            if frame.last_presented().is_some() {
                state.ticks_with_presented += 1;
            }
            state.pointer_button_events += frame.pointer_button_events().len();
            if let Some(pointer) = frame.pointer() {
                state.last_pointer_logical = Some(pointer.logical().0);
            }
            frame.set_background(bg);
            frame.world().fill_circle(0.0, 0.0, 10.0, Color::WHITE);
            frame
                .world()
                .fill_rectangle(5.0, 5.0, 10.0, 10.0, Color::WHITE);
            frame
                .overlay()
                .fill_rectangle(0.0, 0.0, 100.0, 20.0, Color::WHITE);
        })
        .unwrap();

        app.step_with_script(4, &script);
        assert_eq!(app.ticks(), 4);
        assert_eq!(app.world_command_count(), 2);
        assert_eq!(app.overlay_command_count(), 1);
        assert_eq!(app.command_count(), 3);
        assert_eq!(app.background_color(), bg);
        assert!(app.frame().last_presented().is_some());

        let report = app.into_report();
        assert_eq!(report.ticks, 4);
        assert_eq!(report.elapsed, Duration::from_millis(64));
        assert_eq!(report.world_command_count, 2);
        assert_eq!(report.overlay_command_count, 1);
        assert_eq!(report.command_count, 3);
        assert_eq!(report.clear_color, bg);
        assert_eq!(report.state.ticks_with_metrics, 4);
        assert_eq!(report.state.ticks_with_presented, 3);
        assert_eq!(report.state.pointer_button_events, 2);
        assert_eq!(report.state.last_pointer_logical, Some([200.0, 150.0]));
    }

    #[test]
    fn headless_rejects_startup_gpu_textures_and_works_with_default_unit_state() {
        let cfg = WindowConfig {
            title: "Headless Checks".into(),
            width: 320,
            height: 240,
        };
        let err = AppBuilder::new(cfg.clone())
            .with_textures(|_| Ok(1_u32))
            .run_headless(1, &InputScript::new(), |_, _, _, _| {})
            .unwrap_err();
        assert!(matches!(err, ApplicationError::InvalidConfig(_)));

        let err = AppBuilder::new(cfg.clone())
            .presentation(PresentationConfig::default())
            .with_textures(|_| Ok(1_u32))
            .run_headless(1, &InputScript::new(), |_, _, _, _| {})
            .unwrap_err();
        assert!(matches!(err, ApplicationError::InvalidConfig(_)));

        let report = AppBuilder::new(cfg)
            .run_headless(3, &InputScript::new(), |(), _, _, draw| {
                draw.fill_circle(1.0, 2.0, 3.0, Color::WHITE);
            })
            .unwrap();
        assert_eq!(report.ticks, 3);
        assert_eq!(report.command_count, 1);
    }

    #[test]
    fn headless_input_script_mouse_click_moves_cursor_and_emits_press_and_release() {
        #[derive(Default)]
        struct ClickLog {
            tick_seen: Option<u64>,
            tick: u64,
            cursor: Option<(f64, f64)>,
            pressed: bool,
            released: bool,
            held_after: bool,
            frame_events: Vec<(MouseButton, bool, Option<[f64; 2]>)>,
        }

        let script = InputScript::new().mouse_click(1, 140.0, 85.0, MouseButton::Left);
        let report = AppBuilder::new(WindowConfig {
            title: "Click Test".into(),
            width: 320,
            height: 240,
        })
        .presentation(PresentationConfig::default())
        .with_state(ClickLog::default())
        .run_headless(3, &script, |log, _, input, frame| {
            let tick = log.tick;
            log.tick += 1;
            if tick == 1 {
                log.tick_seen = Some(tick);
                log.cursor = input.cursor_position();
                log.pressed = input.is_mouse_button_pressed(MouseButton::Left);
                log.released = input.is_mouse_button_released(MouseButton::Left);
                log.held_after = input.is_mouse_button_down(MouseButton::Left);
                for ev in frame.pointer_button_events() {
                    log.frame_events.push((
                        ev.button,
                        ev.pressed,
                        ev.position().map(|p| p.logical().0),
                    ));
                }
            }
        })
        .unwrap();

        assert_eq!(report.state.tick_seen, Some(1));
        assert_eq!(report.state.cursor, Some((140.0, 85.0)));
        assert!(report.state.pressed);
        assert!(report.state.released);
        assert!(!report.state.held_after);
        assert_eq!(
            report.state.frame_events,
            vec![
                (MouseButton::Left, true, Some([140.0, 85.0])),
                (MouseButton::Left, false, Some([140.0, 85.0])),
            ]
        );
    }

    #[test]
    fn headless_60hz_update_steps_60hz_physics_runtime_on_tick_0() {
        use crate::physics::StepConfig2d;
        use crate::physics::runtime::{PhysicsRuntime2d, PresentationScale2d};

        let runtime = PhysicsRuntime2d::new(
            StepConfig2d {
                frequency_hz: 60,
                ..StepConfig2d::default()
            },
            PresentationScale2d::default(),
            4,
        )
        .unwrap();

        let report = AppBuilder::new(WindowConfig {
            title: "60Hz Sync".into(),
            width: 320,
            height: 240,
        })
        .update_rate_hz(60)
        .unwrap()
        .with_state(runtime)
        .run_headless(1, &InputScript::new(), |runtime, dt, _, _| {
            let outcome = runtime.update(dt, false, |_| Ok(())).unwrap();
            assert_eq!(outcome.schedule.completed, 1);
        })
        .unwrap();
        assert_eq!(report.state.physics().completed_ticks(), 1);
    }
}
