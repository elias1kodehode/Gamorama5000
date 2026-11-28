use std::sync::{Arc, OnceLock};

use wgpu::CurrentSurfaceTexture;
use winit::dpi::PhysicalSize;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

const TRIANGLE_SHADER: &str = include_str!("shaders/triangle.wgsl");
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.013,
    g: 0.019,
    b: 0.036,
    a: 1.0,
};
const MAX_RETRY_REDRAWS: u8 = 3;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FrameOutcome {
    Done,
    Retry,
}

pub(crate) struct Renderer {
    surface: wgpu::Surface<'static>,
    instance: wgpu::Instance,
    window: Arc<Window>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    pipeline_format: wgpu::TextureFormat,
    size: PhysicalSize<u32>,
    configured_size: Option<PhysicalSize<u32>>,
    retries_remaining: u8,
    gpu_error: Arc<OnceLock<String>>,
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

        let pipeline_format = surface
            .get_capabilities(&adapter)
            .formats
            .first()
            .copied()
            .ok_or_else(|| "The graphics adapter reports no supported surface format".to_owned())?;
        let pipeline = triangle_pipeline(&device, pipeline_format);
        let size = window.inner_size();
        let renderer = Self {
            surface,
            instance,
            window,
            adapter,
            device,
            queue,
            pipeline,
            pipeline_format,
            size,
            configured_size: None,
            retries_remaining: MAX_RETRY_REDRAWS,
            gpu_error,
        };
        renderer.check_error()?;
        let info = renderer.adapter.get_info();
        println!(
            "GPU adapter: {} | backend: {:?} | device type: {:?}",
            info.name, info.backend, info.device_type
        );
        Ok(renderer)
    }

    pub(crate) fn resize(&mut self, size: PhysicalSize<u32>) {
        if self.size != size {
            self.size = size;
            self.configured_size = None;
            self.retries_remaining = MAX_RETRY_REDRAWS;
        }
    }

    pub(crate) fn check_error(&self) -> Result<(), String> {
        self.gpu_error.get().cloned().map_or(Ok(()), Err)
    }

    pub(crate) fn render(&mut self) -> Result<FrameOutcome, String> {
        self.check_error()?;
        let Some(size) = drawable_size(self.size) else {
            return Ok(FrameOutcome::Done);
        };
        if self.configured_size != Some(size) {
            self.configure_surface(size)?;
        }

        let mut frame = self.acquire_frame()?;
        let surface_was_lost = matches!(frame, CurrentSurfaceTexture::Lost);
        if surface_was_lost || matches!(frame, CurrentSurfaceTexture::Outdated) {
            // The native size may have changed before the resize event arrives.
            self.resize(self.window.inner_size());
            let Some(size) = drawable_size(self.size) else {
                return Ok(FrameOutcome::Done);
            };
            if surface_was_lost {
                self.surface = self
                    .instance
                    .create_surface(Arc::clone(&self.window))
                    .map_err(|error| {
                        format!("Could not recreate the lost presentation surface ({error})")
                    })?;
            }
            self.configure_surface(size)?;
            frame = self.acquire_frame()?;
        }

        match frame {
            CurrentSurfaceTexture::Success(texture) => self.present_frame(texture),
            CurrentSurfaceTexture::Suboptimal(texture) => {
                let outcome = self.present_frame(texture)?;
                self.configured_size = None;
                Ok(outcome)
            }
            CurrentSurfaceTexture::Timeout => {
                schedule_retry(&mut self.retries_remaining, "Surface acquisition timed out")
            }
            CurrentSurfaceTexture::Occluded => Ok(FrameOutcome::Done),
            CurrentSurfaceTexture::Outdated => {
                self.configured_size = None;
                schedule_retry(
                    &mut self.retries_remaining,
                    "The presentation surface stayed outdated",
                )
            }
            CurrentSurfaceTexture::Lost if !surface_was_lost => schedule_retry(
                &mut self.retries_remaining,
                "The presentation surface became lost during reconfiguration",
            ),
            CurrentSurfaceTexture::Lost => {
                Err("The presentation surface remained lost after recovery".to_owned())
            }
            CurrentSurfaceTexture::Validation => {
                Err("Surface acquisition failed graphics validation".to_owned())
            }
        }
    }

    fn configure_surface(&mut self, size: PhysicalSize<u32>) -> Result<(), String> {
        let config = self
            .surface
            .get_default_config(&self.adapter, size.width, size.height)
            .ok_or_else(|| "The graphics adapter no longer supports the surface".to_owned())?;
        if config.format != self.pipeline_format {
            self.pipeline = triangle_pipeline(&self.device, config.format);
            self.pipeline_format = config.format;
            self.check_error()?;
        }
        self.surface.configure(&self.device, &config);
        self.check_error()?;
        self.configured_size = Some(size);
        Ok(())
    }

    fn acquire_frame(&self) -> Result<CurrentSurfaceTexture, String> {
        let frame = self.surface.get_current_texture();
        self.check_error()?;
        Ok(frame)
    }

    fn present_frame(&mut self, frame: wgpu::SurfaceTexture) -> Result<FrameOutcome, String> {
        let target = frame.texture.create_view(&Default::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Triangle commands"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Triangle draw"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(CLEAR_COLOR),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.draw(0..3, 0..1);
        }
        self.check_error()?;
        self.queue.submit([encoder.finish()]);
        self.check_error()?;
        self.window.pre_present_notify();
        self.queue.present(frame);
        self.check_error()?;
        self.retries_remaining = MAX_RETRY_REDRAWS;
        Ok(FrameOutcome::Done)
    }
}

fn drawable_size(size: PhysicalSize<u32>) -> Option<PhysicalSize<u32>> {
    (size.width != 0 && size.height != 0).then_some(size)
}

fn schedule_retry(retries_remaining: &mut u8, reason: &str) -> Result<FrameOutcome, String> {
    if *retries_remaining == 0 {
        return Err(format!("{reason} after {MAX_RETRY_REDRAWS} redraw retries"));
    }
    *retries_remaining -= 1;
    Ok(FrameOutcome::Retry)
}

fn triangle_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Triangle shader"),
        source: wgpu::ShaderSource::Wgsl(TRIANGLE_SHADER.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Triangle pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("triangle_vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("triangle_fragment"),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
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
    fn consecutive_skips_exhaust_the_retry_budget() {
        let mut retries_remaining = MAX_RETRY_REDRAWS;
        for _ in 0..MAX_RETRY_REDRAWS {
            assert_eq!(
                schedule_retry(&mut retries_remaining, "Test acquisition failure"),
                Ok(FrameOutcome::Retry)
            );
        }
        assert!(schedule_retry(&mut retries_remaining, "Test acquisition failure").is_err());
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn triangle_shader_is_valid_wgsl() {
        use wgpu::naga::{front::wgsl, valid};

        let module = wgsl::parse_str(TRIANGLE_SHADER).expect("parse the embedded triangle shader");
        valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
            .validate(&module)
            .expect("validate the triangle shader without optional GPU capabilities");
    }
}
