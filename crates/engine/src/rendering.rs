use std::sync::{Arc, OnceLock};
#[cfg(feature = "profiling")]
use std::time::{Duration, Instant};

use wgpu::CurrentSurfaceTexture;
use winit::dpi::PhysicalSize;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use crate::Color;
use crate::drawing::{Batch, BatchKind, Draw2d, LayerProjection, SpriteFrame, Vertex};
use crate::presentation::{
    NativeViewport, PreparedPresentation, PresentationFrame, WorldRenderIssue, WorldRenderMode,
    WorldRenderOutcome, WorldRenderReport,
};
#[cfg(feature = "profiling")]
use crate::profiling::{RenderSample, WindowSample};
use crate::{TextureError, TextureRegistry};

const GEOMETRY_SHADER: &str = include_str!("shaders/geometry_2d.wgsl");
const VERTEX_STRIDE: u64 = size_of::<[f32; 6]>() as u64;
const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4];

// Keep stage timers and their optional runtime checks out of default builds.
macro_rules! measure_stage {
    ($profile:ident, $field:ident, $operation:expr) => {{
        #[cfg(not(feature = "profiling"))]
        {
            $operation
        }
        #[cfg(feature = "profiling")]
        {
            measure(
                $profile.as_deref_mut().map(|sample| &mut sample.$field),
                || $operation,
            )
        }
    }};
}

mod headless;
mod offscreen;
mod sprites;
pub use headless::{CaptureError, CapturedFrame, HeadlessRenderer};
use offscreen::Pipelines;
#[cfg(feature = "text")]
mod text;

pub(crate) enum RenderFrame<'a> {
    Legacy(&'a mut Draw2d),
    Configured(&'a mut PresentationFrame),
}

impl<'a> RenderFrame<'a> {
    pub(crate) fn legacy(self) -> &'a mut Draw2d {
        match self {
            Self::Legacy(drawing) => drawing,
            Self::Configured(_) => unreachable!("legacy update has a configured frame"),
        }
    }

    pub(crate) fn configured(self) -> &'a mut PresentationFrame {
        match self {
            Self::Configured(drawing) => drawing,
            Self::Legacy(_) => unreachable!("configured update has a legacy frame"),
        }
    }

    fn observe(&mut self, size: PhysicalSize<u32>, scale: f64) {
        if let Self::Configured(frame) = self {
            frame.observe(
                [size.width, size.height],
                scale,
                drawable_size(size).is_some(),
            );
        }
    }
}

struct Acquired {
    texture: CurrentSurfaceTexture,
    prepared: Option<PreparedPresentation>,
}

struct Encoding {
    background: Color,
    batched: bool,
    world: Option<WorldEncoding>,
}

#[derive(Clone, Copy)]
struct WorldEncoding {
    destination: NativeViewport,
    raster: NativeViewport,
    at_overlay: usize,
    mode: WorldRenderMode,
}

#[cfg(feature = "profiling")]
fn measure<T>(duration: Option<&mut Duration>, operation: impl FnOnce() -> T) -> T {
    if let Some(duration) = duration {
        let started = Instant::now();
        let result = operation();
        *duration += started.elapsed();
        result
    } else {
        operation()
    }
}

pub(super) struct RenderCore {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    pipeline_format: wgpu::TextureFormat,
    vertices: Vec<Vertex>,
    sprite_frame: SpriteFrame,
    upload_bytes: VertexBytes,
    vertex_buffer: Option<wgpu::Buffer>,
    sprites: Option<sprites::SpriteRenderer>,
    textured: sprites::TexturedBuffer,
    offscreen: offscreen::Offscreen,
    #[cfg(feature = "text")]
    text: Option<text::NativeText>,
    gpu_error: Arc<OnceLock<String>>,
}

impl RenderCore {
    async fn from_adapter(
        adapter: wgpu::Adapter,
        pipeline_format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Gamorama5000 device"),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|error| format!("Could not create the graphics device ({error})"))?;

        let gpu_error = Arc::new(OnceLock::new());
        let uncaptured_error = Arc::clone(&gpu_error);
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let _ = uncaptured_error.set(error.to_string());
        }));
        let device_lost = Arc::clone(&gpu_error);
        device.set_device_lost_callback(move |reason, message| {
            let _ = device_lost.set(format!("Graphics device lost ({reason:?}) {message}"));
        });

        let pipeline = geometry_pipeline(&device, pipeline_format);
        let core = Self {
            adapter,
            device,
            queue,
            pipeline,
            pipeline_format,
            vertices: Vec::new(),
            sprite_frame: SpriteFrame::default(),
            upload_bytes: VertexBytes::default(),
            vertex_buffer: None,
            sprites: None,
            textured: Default::default(),
            offscreen: Default::default(),
            #[cfg(feature = "text")]
            text: None,
            gpu_error,
        };
        core.check_error()?;
        Ok(core)
    }

    fn check_error(&self) -> Result<(), String> {
        self.gpu_error.get().cloned().map_or(Ok(()), Err)
    }

    fn texture_registry(&mut self) -> Result<TextureRegistry<'_>, TextureError> {
        if self.sprites.is_none() {
            self.sprites = Some(sprites::SpriteRenderer::new(
                &self.device,
                self.pipeline_format,
            )?);
        }
        let sprites = self
            .sprites
            .as_mut()
            .expect("sprite renderer initialized above");
        Ok(TextureRegistry {
            store: &mut sprites.store,
            device: &self.device,
            queue: &self.queue,
        })
    }

    fn texture_owner(&self) -> Option<u64> {
        self.sprites.as_ref().map(|sprites| sprites.store.owner)
    }

    #[cfg(feature = "text")]
    fn ensure_text_renderer(&mut self, drawing: &PresentationFrame) -> Result<(), String> {
        if self.text.is_none() && (drawing.world.has_text() || drawing.overlay.has_text()) {
            self.text = Some(text::NativeText::new(
                &self.adapter,
                &self.device,
                self.pipeline_format,
            )?);
        }
        Ok(())
    }

    fn update_target_format(&mut self, format: wgpu::TextureFormat) -> Result<(), String> {
        if format != self.pipeline_format {
            self.pipeline = geometry_pipeline(&self.device, format);
            if let Some(sprites) = &mut self.sprites {
                sprites.pipeline = sprites::pipeline(
                    &self.device,
                    format,
                    &sprites.store.layout,
                    "sprite_fragment",
                );
            }
            #[cfg(feature = "text")]
            if let Some(text) = &mut self.text {
                text.update_target(&self.device, format);
            }
            self.pipeline_format = format;
            self.check_error()?;
        }
        Ok(())
    }

    fn upload_vertices(
        &mut self,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<u32, String> {
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile.as_deref_mut() {
            sample.vertices = self.vertices.len() as u64;
        }
        let count = u32::try_from(self.vertices.len())
            .map_err(|_| "The 2D frame has too many vertices".to_owned())?;
        if count == 0 {
            return Ok(0);
        }

        let current = self.vertex_buffer.as_ref().map_or(0, wgpu::Buffer::size);
        let required = u64::from(count) * VERTEX_STRIDE;
        let capacity = buffer_capacity(current, required, self.device.limits().max_buffer_size)
            .ok_or_else(|| {
                "The 2D geometry exceeds the graphics device's vertex buffer limit".to_owned()
            })?;
        if capacity > current {
            let buffer = measure_stage!(profile, buffer_growth, {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("2D vertex buffer"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });
            self.vertex_buffer = Some(buffer);
            self.check_error()?;
            #[cfg(feature = "profiling")]
            if let Some(sample) = profile.as_deref_mut() {
                sample.reallocations += 1;
            }
        }
        let buffer = self
            .vertex_buffer
            .as_ref()
            .expect("nonempty geometry has a vertex buffer");
        measure_stage!(
            profile,
            serialization,
            self.upload_bytes.encode(&self.vertices)
        );
        measure_stage!(
            profile,
            write_buffer,
            self.queue
                .write_buffer(buffer, 0, self.upload_bytes.as_slice())
        );
        self.check_error()?;
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile {
            sample.uploaded_bytes = self.upload_bytes.as_slice().len() as u64;
        }
        Ok(count)
    }

    fn upload_geometry(
        &mut self,
        batched: bool,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<u32, String> {
        let vertex_count = self.upload_vertices(
            #[cfg(feature = "profiling")]
            profile.as_deref_mut(),
        )?;
        if batched && !self.sprite_frame.vertices.is_empty() {
            self.textured.upload(
                &self.device,
                &self.queue,
                &self.sprite_frame,
                #[cfg(feature = "profiling")]
                profile,
            )?;
            self.check_error()?;
        }
        Ok(vertex_count)
    }

    fn encode_into(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        [width, height]: [u32; 2],
        vertex_count: u32,
        encoding: &Encoding,
    ) -> Result<(), String> {
        if let Some(world) = encoding.world
            && let WorldRenderMode::Fixed(fixed) = world.mode
        {
            let mut pass = color_pass(
                encoder,
                "Fixed world pass",
                self.offscreen.world_view(),
                fixed.clear(),
            );
            set_viewport(&mut pass, world.raster);
            self.encode_batches(
                &mut pass,
                &self.sprite_frame.batches[..world.at_overlay],
                &self.offscreen.world_pipelines(),
            )?;
        }
        {
            let mut pass = color_pass(encoder, "2D surface pass", target, encoding.background);
            let pipelines = self.surface_pipelines();
            if let Some(world) = encoding.world {
                let (before, after) = self.sprite_frame.batches.split_at(world.at_overlay);
                set_viewport(&mut pass, world.destination);
                match world.mode {
                    WorldRenderMode::Direct => {
                        self.encode_batches(&mut pass, before, &pipelines)?
                    }
                    WorldRenderMode::Fixed(fixed) => {
                        self.offscreen.composite(&mut pass, fixed.sampling())
                    }
                }
                if !after.is_empty() {
                    pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, width, height);
                    self.encode_batches(&mut pass, after, &pipelines)?;
                }
            } else if encoding.batched {
                self.encode_batches(&mut pass, &self.sprite_frame.batches, &pipelines)?;
            } else if vertex_count != 0 {
                let buffer = self
                    .vertex_buffer
                    .as_ref()
                    .expect("nonempty geometry has a vertex buffer");
                pass.set_pipeline(&self.pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..u64::from(vertex_count) * VERTEX_STRIDE));
                pass.draw(0..vertex_count, 0..1);
            }
        }
        self.check_error()
    }

    fn surface_pipelines(&self) -> Pipelines<'_> {
        Pipelines {
            geometry: &self.pipeline,
            sprite: self.sprites.as_ref().map(|sprite| &sprite.pipeline),
            #[cfg(feature = "text")]
            text: self.text.as_ref().map(|text| &text.pipeline),
        }
    }

    fn encode_batches(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        batches: &[Batch],
        pipelines: &Pipelines<'_>,
    ) -> Result<(), String> {
        for batch in batches {
            match batch.kind {
                BatchKind::Primitive => {
                    self.bind_primitive(pass, pipelines.geometry);
                }
                BatchKind::Sprite(texture) => {
                    let sprites = self.sprites.as_ref().expect("sprite batch has a pipeline");
                    let buffer = self
                        .textured
                        .buffer
                        .as_ref()
                        .expect("sprite batch has a buffer");
                    let binding = sprites
                        .store
                        .binding(texture)
                        .ok_or("Sprite batch references an unknown texture")?;
                    pass.set_pipeline(
                        pipelines
                            .sprite
                            .expect("sprite batch has a target pipeline"),
                    );
                    pass.set_bind_group(0, binding, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                }
                #[cfg(feature = "text")]
                BatchKind::Text(page) => {
                    let text = self.text.as_ref().expect("text batch has a renderer");
                    let buffer = self
                        .textured
                        .buffer
                        .as_ref()
                        .expect("text batch has a buffer");
                    let binding = text
                        .binding(page)
                        .ok_or("Text batch references an unpublished atlas page")?;
                    pass.set_pipeline(pipelines.text.expect("text batch has a target pipeline"));
                    pass.set_bind_group(0, binding, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                }
                #[cfg(feature = "text")]
                BatchKind::TextFallback => self.bind_primitive(pass, pipelines.geometry),
            }
            pass.draw(batch.vertices.start as u32..batch.vertices.end as u32, 0..1);
        }
        Ok(())
    }

    fn bind_primitive(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        let buffer = self
            .vertex_buffer
            .as_ref()
            .expect("primitive batch has a buffer");
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
    }

    #[cfg(feature = "profiling")]
    fn vertex_capacity(&self) -> u64 {
        self.vertex_buffer.as_ref().map_or(0, wgpu::Buffer::size)
            + self.textured.buffer.as_ref().map_or(0, wgpu::Buffer::size)
    }
}

pub(crate) struct Renderer {
    surface: wgpu::Surface<'static>,
    instance: wgpu::Instance,
    window: Arc<Window>,
    configured_size: Option<PhysicalSize<u32>>,
    core: RenderCore,
}

impl Renderer {
    pub(crate) fn new(window: Arc<Window>, display: OwnedDisplayHandle) -> Result<Self, String> {
        pollster::block_on(Self::initialize(window, display))
    }

    async fn initialize(window: Arc<Window>, display: OwnedDisplayHandle) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(display),
        ));
        let surface = instance
            .create_surface(Arc::clone(&window))
            .map_err(|error| format!("Could not create the presentation surface ({error})"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|error| format!("No graphics adapter can present to the window ({error})"))?;
        let pipeline_format = preferred_format(&surface.get_capabilities(&adapter).formats)
            .ok_or_else(|| "The graphics adapter reports no supported surface format".to_owned())?;
        let core = RenderCore::from_adapter(adapter, pipeline_format).await?;
        Ok(Self {
            surface,
            instance,
            window,
            configured_size: None,
            core,
        })
    }

    pub(crate) fn check_error(&self) -> Result<(), String> {
        self.core.check_error()
    }

    pub(crate) fn texture_registry(&mut self) -> Result<TextureRegistry<'_>, TextureError> {
        self.core.texture_registry()
    }

    pub(crate) fn texture_owner(&self) -> Option<u64> {
        self.core.texture_owner()
    }

    #[cfg(feature = "profiling")]
    pub(crate) fn profile_window_sample(
        &self,
        at: Instant,
        size: PhysicalSize<u32>,
        scale_factor: f64,
    ) -> WindowSample {
        let logical = size.to_logical::<f32>(scale_factor);
        let info = self.core.adapter.get_info();
        let present_mode = drawable_size(size)
            .and_then(|size| {
                self.surface
                    .get_default_config(&self.core.adapter, size.width, size.height)
            })
            .map(|config| format!("{:?}", config.present_mode));
        WindowSample {
            at,
            logical: (logical.width, logical.height),
            physical: (size.width, size.height),
            scale_factor,
            adapter: info.name,
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            present_mode,
            textures_created: self
                .core
                .sprites
                .as_ref()
                .map_or(0, |sprites| sprites.store.count()),
            texture_uploads: self
                .core
                .sprites
                .as_ref()
                .map_or(0, |sprites| sprites.store.uploads),
        }
    }

    pub(crate) fn render(
        &mut self,
        mut source: RenderFrame<'_>,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<(), String> {
        let mut report = match &source {
            RenderFrame::Legacy(_) => None,
            RenderFrame::Configured(frame) => {
                self.core.offscreen.poll_retirement(&self.core.device);
                if frame.world_rendering() == WorldRenderMode::Direct {
                    self.core.offscreen.direct(&self.core.queue);
                }
                Some(WorldRenderReport {
                    mode: frame.world_rendering(),
                    outcome: WorldRenderOutcome::Skipped(WorldRenderIssue::SurfaceUnavailable),
                    requested: None,
                    displayed: None,
                    attachments: Default::default(),
                })
            }
        };
        let result = self.render_source(
            &mut source,
            report.as_mut(),
            #[cfg(feature = "profiling")]
            profile.as_deref_mut(),
        );
        if let (RenderFrame::Configured(frame), Some(mut report)) = (source, report) {
            if matches!(report.outcome, WorldRenderOutcome::Skipped(_)) {
                self.core.offscreen.skip();
            }
            report.attachments = self.core.offscreen.stats();
            #[cfg(feature = "profiling")]
            if let Some(sample) = profile {
                sample.world_attachment_bytes = report.attachments.active_bytes;
            }
            frame.report_world_render(report);
        }
        result
    }

    fn render_source(
        &mut self,
        source: &mut RenderFrame<'_>,
        mut report: Option<&mut WorldRenderReport>,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<(), String> {
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile.as_deref_mut() {
            let (commands, sprites) = match &*source {
                RenderFrame::Legacy(drawing) => (drawing.command_count(), drawing.sprite_count()),
                RenderFrame::Configured(frame) => (
                    frame.world.command_count() + frame.overlay.command_count(),
                    frame.world.sprite_count() + frame.overlay.sprite_count(),
                ),
            };
            sample.commands = commands;
            sample.sprite_commands = sprites;
            sample.texture_uploads_total = self
                .core
                .sprites
                .as_ref()
                .map_or(0, |sprites| sprites.store.uploads);
            sample.buffer_capacity = self.core.vertex_capacity();
        }
        self.check_error()?;
        let observed_size = self.window.inner_size();
        source.observe(observed_size, self.window.scale_factor());
        let Some(mut size) = drawable_size(observed_size) else {
            if let Some(report) = report {
                report.outcome = WorldRenderOutcome::Skipped(WorldRenderIssue::DrawableUnavailable);
            }
            return Ok(());
        };
        if self.configured_size != Some(size) {
            self.configure_surface(size)?;
        }

        let Some(mut acquired) = self.acquire_source(
            source,
            report.as_deref_mut(),
            #[cfg(feature = "profiling")]
            profile.as_deref_mut(),
        )?
        else {
            return Ok(());
        };
        let surface_was_lost = matches!(acquired.texture, CurrentSurfaceTexture::Lost);
        if surface_was_lost || matches!(acquired.texture, CurrentSurfaceTexture::Outdated) {
            if surface_was_lost {
                self.recreate_surface()?;
            }
            // The native size may have changed before the resize event arrives.
            let latest_size = self.window.inner_size();
            source.observe(latest_size, self.window.scale_factor());
            let Some(latest_size) = drawable_size(latest_size) else {
                if let Some(report) = report.take() {
                    report.outcome =
                        WorldRenderOutcome::Skipped(WorldRenderIssue::DrawableUnavailable);
                }
                return Ok(());
            };
            size = latest_size;
            self.configure_surface(size)?;
            let Some(recovered) = self.acquire_source(
                source,
                report.as_deref_mut(),
                #[cfg(feature = "profiling")]
                profile.as_deref_mut(),
            )?
            else {
                return Ok(());
            };
            acquired = recovered;
        }

        check_acquisition(&acquired.texture, surface_was_lost)?;
        let suboptimal = matches!(acquired.texture, CurrentSurfaceTexture::Suboptimal(_));
        match acquired.texture {
            CurrentSurfaceTexture::Success(texture)
            | CurrentSurfaceTexture::Suboptimal(texture) => {
                if suboptimal {
                    self.configured_size = None;
                }
                self.present_frame(
                    (texture, size, acquired.prepared),
                    source,
                    report,
                    #[cfg(feature = "profiling")]
                    profile,
                )
            }
            CurrentSurfaceTexture::Outdated => {
                self.configured_size = None;
                Ok(())
            }
            // An outdated surface can become lost during the recovery attempt.
            // Replace it now and acquire from the new surface on a later redraw.
            CurrentSurfaceTexture::Lost => self.recreate_surface(),
            // The next drawable game update requests another redraw.
            _ => Ok(()),
        }
    }

    fn acquire_source(
        &mut self,
        source: &RenderFrame<'_>,
        report: Option<&mut WorldRenderReport>,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<Option<Acquired>, String> {
        let mut prepared = None;
        if let RenderFrame::Configured(drawing) = source
            && (drawing.has_custom_world_panel()
                || matches!(drawing.world_rendering(), WorldRenderMode::Fixed(_)))
        {
            let report = report.expect("configured redraw has a report");
            // Deliberate policy skips must happen before swapchain acquisition.
            // Repeated discards can otherwise exhaust native swapchain images.
            let world = match drawing.prepare_world() {
                Ok(prepared) => prepared,
                Err((issue, requested)) => {
                    report.requested = requested;
                    report.outcome = WorldRenderOutcome::Skipped(issue);
                    return Ok(None);
                }
            };
            report.requested = Some(world.requested);
            if let WorldRenderMode::Fixed(settings) = world.mode {
                #[cfg(feature = "text")]
                self.core.ensure_text_renderer(drawing)?;
                let request = offscreen::Request {
                    size: settings.size(),
                    surface: self.core.pipeline_format,
                    sprite_layout: self.core.sprites.as_ref().map(|s| &s.store.layout),
                    #[cfg(feature = "text")]
                    text_layout: self.core.text.as_ref().map(text::NativeText::layout),
                };
                if let Err(issue) = measure_stage!(
                    profile,
                    world_resources,
                    self.core.offscreen.prepare(
                        &self.core.adapter,
                        &self.core.device,
                        &self.core.queue,
                        request,
                    )
                ) {
                    self.check_error()?;
                    report.outcome = WorldRenderOutcome::Skipped(issue);
                    return Ok(None);
                }
            }
            prepared = Some(world);
        }
        let texture = self.acquire_frame(
            #[cfg(feature = "profiling")]
            profile,
        )?;
        Ok(Some(Acquired { texture, prepared }))
    }

    fn recreate_surface(&mut self) -> Result<(), String> {
        self.surface = self
            .instance
            .create_surface(Arc::clone(&self.window))
            .map_err(|error| {
                format!("Could not recreate the lost presentation surface ({error})")
            })?;
        self.configured_size = None;
        Ok(())
    }

    fn configure_surface(&mut self, size: PhysicalSize<u32>) -> Result<(), String> {
        let mut config = self
            .surface
            .get_default_config(&self.core.adapter, size.width, size.height)
            .ok_or_else(|| "The graphics adapter no longer supports the surface".to_owned())?;
        if !config.format.is_srgb() {
            config.format =
                preferred_format(&self.surface.get_capabilities(&self.core.adapter).formats)
                    .unwrap_or(config.format);
        }
        self.core.update_target_format(config.format)?;
        self.surface.configure(&self.core.device, &config);
        self.check_error()?;
        self.configured_size = Some(size);
        Ok(())
    }

    fn acquire_frame(
        &self,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<CurrentSurfaceTexture, String> {
        let frame = measure_stage!(profile, acquisition, self.surface.get_current_texture());
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile
            && matches!(
                frame,
                CurrentSurfaceTexture::Timeout
                    | CurrentSurfaceTexture::Occluded
                    | CurrentSurfaceTexture::Outdated
                    | CurrentSurfaceTexture::Lost
            )
        {
            sample.recoverable_failures += 1;
        }
        self.check_error()?;
        Ok(frame)
    }

    fn present_frame(
        &mut self,
        (frame, size, prepared): (
            wgpu::SurfaceTexture,
            PhysicalSize<u32>,
            Option<PreparedPresentation>,
        ),
        source: &mut RenderFrame<'_>,
        mut report: Option<&mut WorldRenderReport>,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<(), String> {
        let (encoding, publication) = match source {
            RenderFrame::Legacy(drawing) => {
                let logical = size.to_logical::<f32>(self.window.scale_factor());
                let viewport = (logical.width, logical.height);
                let batched = drawing.has_sprites();
                measure_stage!(profile, geometry, {
                    if batched {
                        drawing.generate_mixed(
                            viewport,
                            &mut self.core.vertices,
                            &mut self.core.sprite_frame,
                        );
                    } else {
                        drawing.generate_vertices(viewport, &mut self.core.vertices);
                    }
                });
                (
                    Encoding {
                        background: drawing.clear_color(),
                        batched,
                        world: None,
                    },
                    None,
                )
            }
            RenderFrame::Configured(drawing) => {
                let observed = self.window.inner_size();
                let scale = self.window.scale_factor();
                let drawable =
                    drawable_size(observed).is_some() && self.window.is_minimized() != Some(true);
                drawing.observe([observed.width, observed.height], scale, drawable);
                if [observed.width, observed.height]
                    != [frame.texture.width(), frame.texture.height()]
                    || prepared.is_some_and(|p| drawing.metrics() != Some(p.mapping.metrics()))
                {
                    if prepared.is_some() {
                        // Recover the swapchain if it raced the approved mapping.
                        self.configured_size = None;
                    }
                    return Ok(());
                }
                let world_report = report
                    .as_deref_mut()
                    .expect("configured redraw has a report");
                let prepared = match prepared.map_or_else(|| drawing.prepare_world(), Ok) {
                    Ok(prepared) => prepared,
                    Err((issue, requested)) => {
                        world_report.requested = requested;
                        world_report.outcome = WorldRenderOutcome::Skipped(issue);
                        return Ok(());
                    }
                };
                world_report.requested = Some(prepared.requested);
                #[cfg(feature = "text")]
                self.core.ensure_text_renderer(drawing)?;
                #[cfg(feature = "text")]
                if let Some(text) = &mut self.core.text {
                    text.begin_redraw(
                        #[cfg(feature = "profiling")]
                        profile.is_some(),
                    );
                }
                #[cfg(feature = "profiling")]
                let geometry_started = profile.as_ref().map(|_| Instant::now());
                let at_overlay = {
                    self.core.vertices.clear();
                    self.core.sprite_frame.vertices.clear();
                    self.core.sprite_frame.batches.clear();
                    #[cfg(feature = "text")]
                    let mut world_text = |draw: crate::drawing::TextDraw<'_>| {
                        self.core
                            .text
                            .as_mut()
                            .expect("retained text has a renderer")
                            .append(
                                prepared.mapping.metrics(),
                                Some(prepared.world_viewport),
                                draw,
                            )
                    };
                    measure_stage!(
                        profile,
                        world_preparation,
                        drawing.world.append_layer(
                            LayerProjection::Configured {
                                extent: prepared.mapping.reference_extent(),
                                camera: Some(prepared.mapping.camera()),
                            },
                            &mut self.core.vertices,
                            &mut self.core.sprite_frame,
                            #[cfg(feature = "text")]
                            Some(&mut world_text),
                        )
                    )?;
                    #[cfg(feature = "profiling")]
                    if let Some(sample) = profile.as_deref_mut() {
                        sample.world_vertices = (self.core.vertices.len()
                            + self.core.sprite_frame.vertices.len())
                            as u64;
                    }
                    let at_overlay = self.core.sprite_frame.batches.len();
                    #[cfg(feature = "text")]
                    let mut overlay_text = |draw: crate::drawing::TextDraw<'_>| {
                        self.core
                            .text
                            .as_mut()
                            .expect("retained text has a renderer")
                            .append(prepared.mapping.metrics(), None, draw)
                    };
                    drawing.overlay.append_layer(
                        LayerProjection::Configured {
                            extent: prepared.mapping.metrics().logical_size(),
                            camera: None,
                        },
                        &mut self.core.vertices,
                        &mut self.core.sprite_frame,
                        #[cfg(feature = "text")]
                        Some(&mut overlay_text),
                    )?;
                    #[cfg(feature = "text")]
                    if let Some(text) = &mut self.core.text {
                        text.flush(&self.core.device, &self.core.queue)?;
                    }
                    at_overlay
                };
                #[cfg(feature = "profiling")]
                if let Some(sample) = profile.as_deref_mut() {
                    sample.geometry = geometry_started
                        .expect("configured profile timer")
                        .elapsed();
                    sample.world_batches = at_overlay as u32;
                    sample.overlay_batches =
                        (self.core.sprite_frame.batches.len() - at_overlay) as u32;
                    sample.overlay_vertices =
                        (self.core.vertices.len() + self.core.sprite_frame.vertices.len()) as u64
                            - sample.world_vertices;
                }
                #[cfg(all(feature = "text", feature = "profiling"))]
                if let (Some(sample), Some(text)) =
                    (profile.as_deref_mut(), self.core.text.as_ref())
                {
                    sample.text = text.sample();
                    sample.text.requested = drawing.requested_text_glyphs() as u32;
                    sample.text.batches = self
                        .core
                        .sprite_frame
                        .batches
                        .iter()
                        .filter(|batch| {
                            matches!(batch.kind, BatchKind::Text(_) | BatchKind::TextFallback)
                        })
                        .count() as u32;
                }

                (
                    Encoding {
                        background: prepared.background,
                        batched: true,
                        world: Some(WorldEncoding {
                            destination: prepared.viewport,
                            raster: prepared.world_viewport,
                            at_overlay,
                            mode: prepared.mode,
                        }),
                    },
                    Some((drawing, prepared)),
                )
            }
        };
        let vertex_count = self.core.upload_geometry(
            encoding.batched,
            #[cfg(feature = "profiling")]
            profile.as_deref_mut(),
        )?;
        let commands = measure_stage!(
            profile,
            encoding,
            self.encode_frame(&frame, vertex_count, &encoding)
        )?;
        let fixed = encoding
            .world
            .is_some_and(|world| matches!(world.mode, WorldRenderMode::Fixed(_)));
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile.as_deref_mut() {
            sample.render_passes = 1 + u32::from(fixed);
            sample.composite_draws = u32::from(fixed);
            sample.buffer_capacity = self.core.vertex_capacity();
            sample.draw_calls = u32::from(vertex_count != 0);
            if encoding.batched {
                let batches = &self.core.sprite_frame.batches;
                sample.draw_calls = batches.len() as u32 + sample.composite_draws;
                sample.texture_binds = batches
                    .iter()
                    .filter(|batch| matches!(batch.kind, BatchKind::Sprite(_)))
                    .count() as u32;
            }
        }
        measure_stage!(profile, submit, self.core.queue.submit([commands]));
        if fixed {
            self.core.offscreen.note_submitted();
        }
        self.check_error()?;
        self.window.pre_present_notify();
        measure_stage!(profile, present, self.core.queue.present(frame));
        self.check_error()?;
        if let Some((drawing, prepared)) = publication {
            drawing.did_present(prepared);
            let report = report.expect("configured redraw has a report");
            report.displayed = Some(prepared.mapping.content());
            report.outcome = WorldRenderOutcome::Presented;
        }
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile {
            sample.presented = true;
        }
        Ok(())
    }

    fn encode_frame(
        &self,
        frame: &wgpu::SurfaceTexture,
        vertex_count: u32,
        encoding: &Encoding,
    ) -> Result<wgpu::CommandBuffer, String> {
        let target = frame.texture.create_view(&Default::default());
        let mut encoder =
            self.core
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("2D frame commands"),
                });
        self.core.encode_into(
            &mut encoder,
            &target,
            [frame.texture.width(), frame.texture.height()],
            vertex_count,
            encoding,
        )?;
        Ok(encoder.finish())
    }
}

fn set_viewport(pass: &mut wgpu::RenderPass<'_>, viewport: NativeViewport) {
    let [x, y] = viewport.origin;
    let [w, h] = viewport.size;
    pass.set_viewport(x, y, w, h, 0.0, 1.0);
    let [x, y] = viewport.scissor.origin;
    let [w, h] = viewport.scissor.size;
    pass.set_scissor_rect(x, y, w, h);
}

fn color_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    color: Color,
) -> wgpu::RenderPass<'a> {
    let [r, g, b, a] = color.components().map(f64::from);
    // Straight-source alpha accumulates premultiplied destination color.
    let clear = wgpu::Color {
        r: r * a,
        g: g * a,
        b: b * a,
        a,
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

pub(crate) fn drawable_size(size: PhysicalSize<u32>) -> Option<PhysicalSize<u32>> {
    (size.width != 0 && size.height != 0).then_some(size)
}

fn check_acquisition(frame: &CurrentSurfaceTexture, recreated: bool) -> Result<(), String> {
    match frame {
        CurrentSurfaceTexture::Lost if recreated => {
            Err("The presentation surface remained lost after recovery".to_owned())
        }
        CurrentSurfaceTexture::Validation => {
            Err("Surface acquisition failed graphics validation".to_owned())
        }
        _ => Ok(()),
    }
}

fn preferred_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| formats.first().copied())
}

fn buffer_capacity(current: u64, required: u64, limit: u64) -> Option<u64> {
    if required > limit {
        return None;
    }
    if required <= current {
        return Some(current);
    }
    Some(
        required
            .checked_next_power_of_two()
            .unwrap_or(limit)
            .min(limit),
    )
}

// Each entry has the same 24-byte layout as the GPU's position and RGBA attributes.
#[derive(Default)]
pub(crate) struct VertexBytes(Vec<[[u8; 4]; 6]>);

impl VertexBytes {
    pub(crate) fn encode(&mut self, vertices: &[Vertex]) {
        self.0.clear();
        self.0.extend(vertices.iter().map(|vertex| {
            let [x, y] = vertex.position;
            let [r, g, b, a] = vertex.color;
            [x, y, r, g, b, a].map(f32::to_ne_bytes)
        }));
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        self.0.as_slice().as_flattened().as_flattened()
    }
}

fn geometry_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("2D geometry shader"),
        source: wgpu::ShaderSource::Wgsl(GEOMETRY_SHADER.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("2D geometry pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("geometry_vertex"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_STRIDE,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRIBUTES,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("geometry_fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_requires_two_nonzero_dimensions() {
        assert_eq!(drawable_size(PhysicalSize::new(0, 0)), None);
        assert_eq!(drawable_size(PhysicalSize::new(640, 0)), None);
        assert_eq!(drawable_size(PhysicalSize::new(0, 480)), None);
        let restored_size = PhysicalSize::new(640, 480);
        assert_eq!(drawable_size(restored_size), Some(restored_size));
    }

    #[test]
    fn transient_acquisition_skips_stay_nonfatal_across_paced_redraws() {
        for _ in 0..8 {
            assert!(check_acquisition(&CurrentSurfaceTexture::Timeout, false).is_ok());
        }
        assert!(check_acquisition(&CurrentSurfaceTexture::Outdated, false).is_ok());
        assert!(check_acquisition(&CurrentSurfaceTexture::Occluded, false).is_ok());
        assert!(check_acquisition(&CurrentSurfaceTexture::Lost, false).is_ok());
        assert!(check_acquisition(&CurrentSurfaceTexture::Lost, true).is_err());
        assert!(check_acquisition(&CurrentSurfaceTexture::Validation, false).is_err());
    }

    #[test]
    fn buffer_capacity_reuses_storage_and_respects_the_device_limit() {
        assert_eq!(buffer_capacity(0, 0, 200), Some(0));
        assert_eq!(buffer_capacity(0, 72, 200), Some(128));
        assert_eq!(buffer_capacity(128, 72, 200), Some(128));
        assert_eq!(buffer_capacity(128, 144, 200), Some(200));
        assert_eq!(buffer_capacity(128, 201, 200), None);
    }

    #[test]
    fn vertex_bytes_match_the_original_encoder_through_growth_and_reuse() {
        let vertices = [
            Vertex {
                position: [-1.0, 0.5],
                color: [1.0, 0.0, 0.25, 0.75],
            },
            Vertex {
                position: [-0.0, f32::from_bits(1)],
                color: [
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::from_bits(0x7fc0_1234),
                    -3.5,
                ],
            },
            Vertex {
                position: [f32::MAX, f32::MIN],
                color: [0.1, 0.2, 0.3, 0.4],
            },
        ];
        let mut bytes = VertexBytes(Vec::with_capacity(1));
        let mut expected = Vec::new();
        for vertex in &vertices {
            for component in vertex.position.into_iter().chain(vertex.color) {
                expected.extend_from_slice(&component.to_ne_bytes());
            }
        }

        bytes.encode(&vertices);
        let slice = bytes.as_slice();
        assert_eq!(slice.len(), vertices.len() * VERTEX_STRIDE as usize);
        assert_eq!(slice, expected);
        let capacity = bytes.0.capacity();
        let pointer = bytes.0.as_ptr();

        bytes.encode(&vertices[1..]);
        assert_eq!(bytes.as_slice(), &expected[VERTEX_STRIDE as usize..]);
        bytes.encode(&[]);
        assert!(bytes.as_slice().is_empty());
        bytes.encode(&vertices);
        assert_eq!(bytes.as_slice(), expected);
        assert_eq!(bytes.0.capacity(), capacity);
        assert_eq!(bytes.0.as_ptr(), pointer);
    }

    #[test]
    fn prefers_an_srgb_surface_when_available() {
        let linear = wgpu::TextureFormat::Rgba8Unorm;
        let srgb = wgpu::TextureFormat::Rgba8UnormSrgb;
        assert_eq!(preferred_format(&[linear, srgb]), Some(srgb));
        assert_eq!(preferred_format(&[linear]), Some(linear));
        assert_eq!(preferred_format(&[]), None);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn geometry_shader_is_valid_wgsl() {
        use wgpu::naga::{front::wgsl, valid};

        let module = wgsl::parse_str(GEOMETRY_SHADER).expect("parse the embedded geometry shader");
        valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
            .validate(&module)
            .expect("validate the geometry shader without optional GPU capabilities");
    }
}
