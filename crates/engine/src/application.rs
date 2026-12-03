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
use crate::presentation::{PresentationConfig, PresentationDraw2d, PresentationFrame};
#[cfg(feature = "profiling")]
use crate::profiling::{ProfileControl, ProfileEvent, RenderSample, UpdateSample};
use crate::rendering::{RenderFrame, Renderer, drawable_size};
use crate::timing::{RedrawRate, RedrawTiming, UpdateTiming};
use crate::viewport::PhysicalPoint;
use crate::{TextureError, TextureRegistry};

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
    update: impl FnMut(&mut T, Duration, &InputState, RenderFrame<'_>),
) -> Result<(), ApplicationError> {
    #[cfg(not(feature = "profiling"))]
    {
        run_application(config, presentation, redraw, initialize, update)
    }

    #[cfg(feature = "profiling")]
    {
        let mut update = update;
        run_application(
            config,
            presentation,
            redraw,
            initialize,
            move |state, delta, input, drawing| {
                update(state, delta, input, drawing);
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
        config,
        None,
        None,
        |_| Ok(()),
        move |_, delta, input, draw| update(delta, input, draw.legacy()),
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
        config,
        None,
        None,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, draw| update(state, delta, input, draw.legacy()),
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
        config,
        Some(presentation),
        None,
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, draw| update(state, delta, input, draw.configured()),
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
        config,
        Some(presentation),
        Some(Redraw::new(redraw_rate, draw)),
        |renderer| initialize(&mut renderer.texture_registry()?),
        move |state, delta, input, frame| update(state, delta, input, frame.configured()),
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
    config: WindowConfig,
    presentation: Option<PresentationConfig>,
    redraw: Option<Redraw<T>>,
    initialize: impl FnOnce(&mut Renderer) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, RenderFrame<'_>) -> UpdateControl,
    #[cfg(feature = "profiling")] observe: Option<Box<dyn FnMut(ProfileEvent)>>,
) -> Result<(), ApplicationError> {
    let event_loop =
        EventLoop::new().map_err(|error| ApplicationError::EventLoopCreation(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut application = Application {
        config,
        initialize: Some(initialize),
        state: None,
        update,
        redraw,
        input: InputState::default(),
        drawing: Draw2d::default(),
        presentation: presentation.map(|config| Box::new(PresentationFrame::new(config))),
        timing: None,
        renderer: None,
        window: None,
        occluded: false,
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
    config: WindowConfig,
    initialize: Option<I>,
    state: Option<T>,
    update: F,
    redraw: Option<Redraw<T>>,
    input: InputState,
    drawing: Draw2d,
    presentation: Option<Box<PresentationFrame>>,
    timing: Option<UpdateTiming>,
    renderer: Option<Renderer>,
    window: Option<Arc<Window>>,
    occluded: bool,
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
    F: FnMut(&mut T, Duration, &InputState, RenderFrame<'_>) -> UpdateControl,
{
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

        match event {
            WindowEvent::CloseRequested => {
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
            }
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
                let button = translate_mouse_button(button);
                let pressed = state.is_pressed();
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
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = window.inner_size();
                let inside = (0.0..f64::from(size.width)).contains(&position.x)
                    && (0.0..f64::from(size.height)).contains(&position.y);
                let scale = if inside || self.presentation.is_some() {
                    window.scale_factor()
                } else {
                    1.0
                };
                let logical = inside.then(|| {
                    let logical = position.to_logical::<f64>(scale);
                    (logical.x, logical.y)
                });
                self.input.set_cursor_position(logical);
                if let Some(frame) = &mut self.presentation {
                    frame.observe(
                        [size.width, size.height],
                        scale,
                        window_drawable(window, self.occluded, size),
                    );
                    frame.observe_pointer(
                        PhysicalPoint([position.x, position.y]),
                        self.input.is_focused(),
                    );
                }
            }
            event @ (WindowEvent::CursorEntered { .. } | WindowEvent::CursorLeft { .. }) => {
                if matches!(event, WindowEvent::CursorLeft { .. }) {
                    self.input.set_cursor_position(None);
                }
                if let Some(frame) = &mut self.presentation {
                    frame.invalidate_pointer();
                }
            }
            WindowEvent::Moved(_) => {
                self.input.set_cursor_position(None);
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
                self.input.set_cursor_position(None);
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
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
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
            #[cfg(feature = "profiling")]
            let control = (self.update)(state, delta, &self.input, drawing);
            #[cfg(not(feature = "profiling"))]
            (self.update)(state, delta, &self.input, drawing);
            #[cfg(feature = "profiling")]
            let callback_times = callback_started.map(|started| (started, Instant::now()));
            self.input.finish_update();
            if let Some(frame) = &mut self.presentation {
                frame.finish_update();
                if let Some(redraw) = &mut self.redraw {
                    redraw.completed_update = Some((frame.update_id(), observed_at));
                }
            }
            #[cfg(feature = "profiling")]
            if matches!(control, ProfileControl::Exit) {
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
