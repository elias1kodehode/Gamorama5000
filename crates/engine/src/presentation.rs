//! Opt-in, direct-to-surface 2D presentation.

use crate::viewport::{
    PhysicalPoint, PhysicalRect, PresentationFrameId, PresentationIdentity, ViewportMapping,
    Visibility2d, WindowMetrics, WindowMetricsGeneration,
};
use crate::{Camera2d, Color, Draw2d, MouseButton, SpriteSource, TextureHandle, Transform2d};

mod offscreen;
mod pointer;
pub use offscreen::{
    CompositePlacement, CompositeSampling, FixedWorldTarget, WorldAttachmentStats,
    WorldRenderIssue, WorldRenderMode, WorldRenderOutcome, WorldRenderReport,
    WorldRenderSettingsError,
};
use pointer::PresentationInput;
pub use pointer::{PointerButtonEvent, PointerObservation};

/// Persistent settings for one world view. The default maps world coordinates
/// to full-client logical coordinates, with an opaque black background.
#[derive(Clone, Copy, Debug)]
pub struct PresentationConfig {
    pub visibility: Visibility2d,
    pub camera: Camera2d,
    pub background: Color,
}

impl Default for PresentationConfig {
    fn default() -> Self {
        Self {
            visibility: Visibility2d::LegacyLogical,
            camera: Camera2d::new([0.0; 2], 0.0, 1.0).expect("valid default camera"),
            background: Color::rgba(0.0, 0.0, 0.0, 1.0),
        }
    }
}

/// A successful application-side presentation for the current metrics. The
/// identity does not measure compositor or display scanout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresentedFrame {
    pub identity: PresentationIdentity,
    pub mapping: ViewportMapping,
}

/// Commands for a configured application update. World and overlay commands
/// are cleared at each update. Settings persist until the application edits them.
pub struct PresentationFrame {
    pub(crate) world: Draw2d,
    pub(crate) overlay: Draw2d,
    settings: PresentationConfig,
    world_panel: Option<PhysicalRect>,
    state: PresentationState,
    input: PresentationInput,
    submitted: bool,
    world_rendering: WorldRenderMode,
    world_report: Option<WorldRenderReport>,
    update_id: u64,
    #[cfg(feature = "text")]
    text_budget: text_budget::TextBudget,
}

impl PresentationFrame {
    pub(crate) fn new(settings: PresentationConfig) -> Self {
        Self {
            world: Draw2d::default(),
            overlay: Draw2d::default(),
            settings,
            world_panel: None,
            state: PresentationState::default(),
            input: PresentationInput::new(),
            submitted: false,
            world_rendering: WorldRenderMode::Direct,
            world_report: None,
            update_id: 0,
            #[cfg(feature = "text")]
            text_budget: Default::default(),
        }
    }

    /// Replace the view settings for the retained frame's entire world layer.
    pub fn set_view(&mut self, visibility: Visibility2d, camera: Camera2d) {
        self.settings.visibility = visibility;
        self.settings.camera = camera;
    }

    /// Select the world panel for the next redraw. `None` restores the full client.
    /// A rectangle uses physical pixels relative to the top-left client edge.
    /// The selection persists until replaced and does not move the native overlay.
    /// An invalid rectangle skips presentation with `InvalidDestination` at
    /// preparation. Recompute the rectangle when client size or scale changes.
    pub fn set_world_panel(&mut self, panel: Option<PhysicalRect>) {
        self.world_panel = panel;
    }

    pub(crate) fn has_custom_world_panel(&self) -> bool {
        self.world_panel.is_some()
    }

    /// Select world rasterization for the retained commands at the next redraw.
    /// An incompatible fixed configuration leaves the current mode intact.
    pub fn set_world_rendering(
        &mut self,
        mode: WorldRenderMode,
    ) -> Result<(), WorldRenderSettingsError> {
        mode.check_visibility(self.settings.visibility)?;
        self.world_rendering = mode;
        Ok(())
    }

    /// Outcome and resource observations from the most recent redraw attempt.
    pub fn world_render_report(&self) -> Option<WorldRenderReport> {
        self.world_report
    }

    pub(crate) fn world_rendering(&self) -> WorldRenderMode {
        self.world_rendering
    }

    pub(crate) fn report_world_render(&mut self, report: WorldRenderReport) {
        self.world_report = Some(report);
    }

    /// Set the clear color for the full surface, including presentation bars.
    pub fn set_background(&mut self, background: Color) {
        self.settings.background = background;
    }

    /// Returns the current clear color for the full surface.
    pub fn background(&self) -> Color {
        self.settings.background
    }

    /// Returns the number of retained commands recorded in the world layer.
    pub fn world_command_count(&self) -> usize {
        self.world.command_count()
    }

    /// Returns the number of retained commands recorded in the overlay layer.
    pub fn overlay_command_count(&self) -> usize {
        self.overlay.command_count()
    }

    /// Returns the last observed drawable client metrics, when valid.
    pub fn metrics(&self) -> Option<WindowMetrics> {
        self.state.metrics
    }

    /// The last successful presentation for these metrics. It can have an
    /// earlier camera than the one selected for the current update.
    pub fn last_presented(&self) -> Option<PresentedFrame> {
        self.state.presented
    }

    /// Latest usable cursor motion. Use its logical position for overlays
    /// or explicitly select a presented frame for world picking.
    pub fn pointer(&self) -> Option<PointerObservation> {
        self.input.latest
    }

    /// Observed mouse transitions in order, up to the first 64 between
    /// updates. Synthetic focus cleanup creates no event. This slice is
    /// cleared after each update callback.
    pub fn pointer_button_events(&self) -> &[PointerButtonEvent] {
        &self.input.events
    }

    /// Transition count omitted from this update's event list, saturating at
    /// `u64::MAX`. Ordinary held state and transition flags remain available.
    pub fn dropped_pointer_button_events(&self) -> u64 {
        self.input.dropped
    }

    pub(crate) fn invalidate_pointer(&mut self) {
        self.input.latest = None;
    }

    pub(crate) fn observe_pointer(&mut self, position: PhysicalPoint, focused: bool) {
        self.input.latest = self.state.metrics.filter(|_| focused).and_then(|metrics| {
            PointerObservation::new(
                position,
                metrics,
                WindowMetricsGeneration(self.state.generation),
                self.state.presented.as_ref().map(|frame| frame.identity),
            )
        });
    }

    pub(crate) fn record_pointer_button(&mut self, button: MouseButton, pressed: bool) {
        self.input.record(
            button,
            pressed,
            WindowMetricsGeneration(self.state.generation),
            self.state.presented,
        );
    }

    pub(crate) fn finish_update(&mut self) {
        self.input.events.clear();
        self.input.dropped = 0;
    }

    /// Records in game world coordinates through the frame's single camera.
    pub fn world(&mut self) -> DrawLayer2d<'_> {
        DrawLayer2d(
            &mut self.world,
            #[cfg(feature = "text")]
            &mut self.text_budget,
        )
    }

    /// Records in full-client logical coordinates, above the world and bars.
    pub fn overlay(&mut self) -> DrawLayer2d<'_> {
        DrawLayer2d(
            &mut self.overlay,
            #[cfg(feature = "text")]
            &mut self.text_budget,
        )
    }

    pub(crate) fn observe(&mut self, size: [u32; 2], scale: f64, drawable: bool) {
        if self.state.observe(size, scale, drawable) {
            self.invalidate_pointer();
        }
    }

    pub(crate) fn begin_frame(&mut self, owner: Option<u64>) {
        self.begin_update();
        self.reset_commands(owner);
    }

    pub(crate) fn begin_update(&mut self) {
        self.update_id = self
            .update_id
            .checked_add(1)
            .expect("update identity exhausted");
    }

    pub(crate) fn start_redraw(&mut self, owner: Option<u64>) -> PresentationDraw2d<'_> {
        self.reset_commands(owner);
        PresentationDraw2d(self)
    }

    fn reset_commands(&mut self, owner: Option<u64>) {
        self.world.begin_frame((0.0, 0.0));
        self.overlay.begin_frame((0.0, 0.0));
        self.world.texture_owner = owner;
        self.overlay.texture_owner = owner;
        self.submitted = true;
        #[cfg(feature = "text")]
        {
            self.text_budget = Default::default();
        }
    }

    pub(crate) fn update_id(&self) -> u64 {
        self.update_id
    }

    #[cfg(test)]
    pub(crate) fn prepare(&self) -> Option<PreparedPresentation> {
        self.prepare_world().ok()
    }

    pub(crate) fn prepare_world(
        &self,
    ) -> Result<PreparedPresentation, offscreen::PreparationIssue> {
        use WorldRenderIssue as Issue;
        if !self.submitted {
            return Err((Issue::DrawableUnavailable, None));
        }
        let metrics = self
            .state
            .metrics
            .ok_or((Issue::DrawableUnavailable, None))?;
        self.world_rendering
            .check_visibility(self.settings.visibility)
            .map_err(|_| (Issue::IncompatibleSettings, None))?;
        let panel = self.world_panel.unwrap_or_else(|| metrics.full_panel());
        let continuous = ViewportMapping::new(
            metrics,
            panel,
            self.settings.visibility,
            self.settings.camera,
        );
        // Integer placement assumes the panel's edges passed checked validation.
        // Preserve the established TooSmall priority for the other mapping errors.
        if matches!(
            continuous,
            Err(crate::viewport::ViewportError::InvalidPanel)
        ) {
            return Err((Issue::InvalidDestination, None));
        }
        let requested = continuous.as_ref().ok().map(ViewportMapping::content);
        let integer = match self.world_rendering {
            WorldRenderMode::Fixed(fixed)
                if fixed.placement() == CompositePlacement::IntegerFit =>
            {
                Some(
                    offscreen::integer_destination(panel, fixed.size())
                        .map_err(|issue| (issue, requested))?,
                )
            }
            _ => None,
        };
        let mut mapping = continuous.map_err(|_| (Issue::InvalidDestination, requested))?;
        if let Some(rect) = integer {
            mapping = mapping
                .with_integer_content(rect)
                .map_err(|_| (Issue::InvalidDestination, requested))?;
        }
        let viewport =
            NativeViewport::new(mapping).ok_or((Issue::InvalidDestination, requested))?;
        let world_viewport = match self.world_rendering {
            WorldRenderMode::Direct => viewport,
            WorldRenderMode::Fixed(fixed) => NativeViewport::attachment(fixed.size()),
        };
        Ok(PreparedPresentation {
            mapping,
            viewport,
            world_viewport,
            requested: requested.expect("valid continuous fit"),
            mode: self.world_rendering,
            generation: self.state.generation,
            background: self.settings.background,
        })
    }

    #[cfg(all(feature = "text", feature = "profiling"))]
    pub(crate) fn requested_text_glyphs(&self) -> usize {
        self.text_budget.admitted()
    }

    pub(crate) fn did_present(&mut self, prepared: PreparedPresentation) {
        self.state.did_present(prepared);
    }
}

/// Records a fresh configured presentation using read-only application state.
/// Input transitions and UI resolution belong to the application update.
pub struct PresentationDraw2d<'a>(&'a mut PresentationFrame);

impl PresentationDraw2d<'_> {
    pub fn world(&mut self) -> DrawLayer2d<'_> {
        self.0.world()
    }

    pub fn overlay(&mut self) -> DrawLayer2d<'_> {
        self.0.overlay()
    }

    pub fn set_view(&mut self, visibility: Visibility2d, camera: Camera2d) {
        self.0.set_view(visibility, camera);
    }

    /// Select a physical world panel for this redraw and later redraws.
    /// See [`PresentationFrame::set_world_panel`] for validation and persistence.
    pub fn set_world_panel(&mut self, panel: Option<PhysicalRect>) {
        self.0.set_world_panel(panel);
    }

    pub fn set_world_rendering(
        &mut self,
        mode: WorldRenderMode,
    ) -> Result<(), WorldRenderSettingsError> {
        self.0.set_world_rendering(mode)
    }

    pub fn set_background(&mut self, background: Color) {
        self.0.set_background(background);
    }

    pub fn metrics(&self) -> Option<WindowMetrics> {
        self.0.metrics()
    }

    pub fn last_presented(&self) -> Option<PresentedFrame> {
        self.0.last_presented()
    }

    pub fn world_render_report(&self) -> Option<WorldRenderReport> {
        self.0.world_render_report()
    }
}

/// A drawing scope with object transforms, shapes and sprites. Camera selection
/// belongs to the frame. A layer has no per-command camera or clear operation.
pub struct DrawLayer2d<'a>(
    &'a mut Draw2d,
    #[cfg(feature = "text")] &'a mut text_budget::TextBudget,
);

impl DrawLayer2d<'_> {
    /// Retain a layout with its top-left anchor in the active local coordinates.
    /// Both layers share a limit of 8,192 drawable glyphs per submitted frame.
    /// A rejected layout uses no budget. Blank layouts retain no command.
    #[cfg(feature = "text")]
    pub fn draw_layout(
        &mut self,
        layout: &crate::text::TextLayout,
        anchor: [f32; 2],
        tint: Color,
    ) -> Result<(), TextDrawError> {
        self.draw_layout_region(layout, anchor, tint, None)
    }

    /// Draw a layout within a rectangle expressed in the layer's local
    /// coordinates before transformation. Glyph quads and atlas UVs are clipped together.
    #[cfg(feature = "text")]
    pub fn draw_layout_region(
        &mut self,
        layout: &crate::text::TextLayout,
        anchor: [f32; 2],
        tint: Color,
        clip: Option<crate::ui::UiRect>,
    ) -> Result<(), TextDrawError> {
        if !anchor.into_iter().all(f32::is_finite) {
            return Err(TextDrawError::InvalidAnchor);
        }
        match self.1.admit(layout) {
            text_budget::Admission::Empty => Ok(()),
            text_budget::Admission::Retain => {
                self.0.record_layout(layout, anchor, tint, clip);
                Ok(())
            }
            text_budget::Admission::GlyphLimit => Err(TextDrawError::GlyphLimit),
        }
    }

    pub fn set_transform(&mut self, transform: Transform2d) {
        self.0.set_transform(transform);
    }

    pub fn reset_transform(&mut self) {
        self.0.reset_transform();
    }

    pub fn fill_rectangle(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        self.0.fill_rectangle(x, y, width, height, color);
    }

    pub fn stroke_rectangle(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        thickness: f32,
        color: Color,
    ) {
        self.0
            .stroke_rectangle(x, y, width, height, thickness, color);
    }

    pub fn fill_triangle(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: Color) {
        self.0.fill_triangle(a, b, c, color);
    }

    pub fn fill_circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.0.fill_circle(x, y, radius, color);
    }

    pub fn stroke_circle(&mut self, x: f32, y: f32, radius: f32, thickness: f32, color: Color) {
        self.0.stroke_circle(x, y, radius, thickness, color);
    }

    pub fn draw_line(&mut self, start: [f32; 2], end: [f32; 2], thickness: f32, color: Color) {
        self.0.draw_line(start, end, thickness, color);
    }

    pub fn draw_sprite(
        &mut self,
        texture: TextureHandle,
        destination: [f32; 4],
        tint: Color,
    ) -> bool {
        self.0.draw_sprite(texture, destination, tint)
    }

    pub fn draw_sprite_rotated(
        &mut self,
        texture: TextureHandle,
        destination: [f32; 4],
        rotation: f32,
        tint: Color,
    ) -> bool {
        self.0
            .draw_sprite_rotated(texture, destination, rotation, tint)
    }

    pub fn draw_sprite_region(
        &mut self,
        texture: TextureHandle,
        source: impl Into<SpriteSource>,
        destination: [f32; 4],
        tint: Color,
    ) -> bool {
        self.0
            .draw_sprite_region(texture, source, destination, tint)
    }

    pub fn draw_sprite_region_rotated(
        &mut self,
        texture: TextureHandle,
        source: impl Into<SpriteSource>,
        destination: [f32; 4],
        rotation: f32,
        tint: Color,
    ) -> bool {
        self.0
            .draw_sprite_region_rotated(texture, source, destination, rotation, tint)
    }
}

#[derive(Default)]
struct PresentationState {
    observed: Option<([u32; 2], u64, bool)>,
    metrics: Option<WindowMetrics>,
    generation: u64,
    frame: u64,
    presented: Option<PresentedFrame>,
}

impl PresentationState {
    fn observe(&mut self, size: [u32; 2], scale: f64, drawable: bool) -> bool {
        let observation = (size, scale.to_bits(), drawable);
        if self.observed != Some(observation) {
            self.observed = Some(observation);
            self.metrics = drawable
                .then(|| WindowMetrics::new(size, scale).ok())
                .flatten();
            self.generation = self
                .generation
                .checked_add(1)
                .expect("window metrics generation exhausted");
            self.presented = None;
            return true;
        }
        false
    }

    fn did_present(&mut self, prepared: PreparedPresentation) {
        if self.generation == prepared.generation
            && self.metrics == Some(prepared.mapping.metrics())
        {
            self.frame = self
                .frame
                .checked_add(1)
                .expect("presentation frame identity exhausted");
            self.presented = Some(PresentedFrame {
                identity: PresentationIdentity {
                    metrics_generation: WindowMetricsGeneration(self.generation),
                    frame_id: PresentationFrameId(self.frame),
                },
                mapping: prepared.mapping,
            });
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PreparedPresentation {
    pub mapping: ViewportMapping,
    pub viewport: NativeViewport,
    pub world_viewport: NativeViewport,
    pub requested: crate::viewport::ContentRect,
    pub mode: WorldRenderMode,
    pub background: Color,
    generation: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NativeViewport {
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub scissor: PhysicalRect,
}

impl NativeViewport {
    fn attachment(size: [u32; 2]) -> Self {
        Self {
            origin: [0.0; 2],
            size: size.map(|n| n as f32),
            scissor: PhysicalRect {
                origin: [0; 2],
                size,
            },
        }
    }

    pub(crate) fn new(mapping: ViewportMapping) -> Option<Self> {
        let content = mapping.content();
        let min = content.min().0;
        let max = content.max().0;
        let origin = min.map(|v| v as f32);
        let size = content.size().map(|v| v as f32);
        let scissor = mapping.raster_coverage();
        for i in 0..2 {
            let start = f64::from(origin[i]);
            let end = start + f64::from(size[i]);
            let rounded_sum = f64::from(origin[i] + size[i]);
            let limit = f64::from(mapping.metrics().physical_size()[i]);
            // Validate both the mathematical sum of the narrowed parameters
            // and the sum rounded by f32 arithmetic in the graphics backend.
            if size[i] <= 0.0
                || (start - min[i]).abs() > 1.0 / 64.0
                || (end - max[i]).abs() > 1.0 / 64.0
                || end > limit
                || rounded_sum > limit
                || (start - 0.5).ceil() != f64::from(scissor.origin[i])
                || [end, rounded_sum].into_iter().any(|edge| {
                    (edge - 0.5).ceil() != f64::from(scissor.origin[i] + scissor.size[i])
                })
            {
                return None;
            }
        }
        Some(Self {
            origin,
            size,
            scissor,
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(feature = "text")]
mod text_budget;
#[cfg(feature = "text")]
pub use text_budget::TextDrawError;
