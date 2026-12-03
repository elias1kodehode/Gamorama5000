use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::presentation::{CompositeSampling, WorldAttachmentStats, WorldRenderIssue as Issue};
use crate::texture::{gpu_checked, sampled_texture_layout};

mod pool;
use pool::Pool;

// Device lifetime is Renderer lifetime. These attributes are invariant
// across all allocations on that device, leaving extent as the pool key.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const USAGE: wgpu::TextureUsages =
    wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::TEXTURE_BINDING);
const FILTERS: [wgpu::FilterMode; 2] = [wgpu::FilterMode::Nearest, wgpu::FilterMode::Linear];

pub(super) struct Pipelines<'a> {
    pub geometry: &'a wgpu::RenderPipeline,
    pub sprite: Option<&'a wgpu::RenderPipeline>,
    #[cfg(feature = "text")]
    pub text: Option<&'a wgpu::RenderPipeline>,
}

struct Target {
    // Keep the allocation together with both views of its usage.
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    bindings: [wgpu::BindGroup; 2],
}

struct Shared {
    layout: wgpu::BindGroupLayout,
    samplers: [wgpu::Sampler; 2],
    geometry: wgpu::RenderPipeline,
    sprite: Option<wgpu::RenderPipeline>,
    #[cfg(feature = "text")]
    text: Option<wgpu::RenderPipeline>,
    composite: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
}

pub(super) struct Request<'a> {
    pub size: [u32; 2],
    pub surface: wgpu::TextureFormat,
    pub sprite_layout: Option<&'a wgpu::BindGroupLayout>,
    #[cfg(feature = "text")]
    pub text_layout: Option<&'a wgpu::BindGroupLayout>,
}

#[derive(Default)]
pub(super) struct Offscreen {
    pool: Pool<Target>,
    shared: Option<Shared>,
    rejected: Option<([u32; 2], wgpu::TextureFormat, Issue)>,
}

impl Offscreen {
    pub fn poll_retirement(&mut self, device: &wgpu::Device) {
        if self.pool.has_retirement() {
            // Nonblocking native poll drives wgpu completion callbacks.
            let _ = device.poll(wgpu::PollType::Poll);
            self.pool.collect_completed();
        }
    }

    pub fn direct(&mut self, queue: &wgpu::Queue) {
        self.rejected = None;
        self.pool.retire(|done| fence(queue, done));
    }

    pub fn prepare(
        &mut self,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        request: Request<'_>,
    ) -> Result<(), Issue> {
        if let Some((size, format, reason)) = self.rejected {
            if (size, format) == (request.size, request.surface) {
                return Err(reason);
            }
            self.rejected = None;
        }
        let result = self.prepare_request(adapter, device, queue, &request);
        if let Err(issue) = result
            && issue != Issue::RetirementPending
        {
            self.pool.reject();
            self.rejected = Some((request.size, request.surface, issue));
        }
        result
    }

    fn prepare_request(
        &mut self,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        request: &Request<'_>,
    ) -> Result<(), Issue> {
        if !request.surface.is_srgb() {
            return Err(Issue::UnsupportedSurfaceFormat);
        }
        let reuse = self.pool.matches(request.size);
        if !reuse && self.pool.has_retirement() {
            return Err(Issue::RetirementPending);
        }
        let limit = device.limits().max_texture_dimension_2d;
        // Before reserving or allocating anything for an invalid extent.
        if request.size.into_iter().any(|n| n == 0 || n > limit) {
            return Err(Issue::DeviceDimensions);
        }
        if self.shared.is_none() {
            let enabled = device.features();
            let actual = adapter.get_texture_format_features(FORMAT);
            let guaranteed = FORMAT.guaranteed_format_features(enabled);
            let flags = wgpu::TextureFormatFeatureFlags::FILTERABLE
                | wgpu::TextureFormatFeatureFlags::BLENDABLE;
            let supports = |features: wgpu::TextureFormatFeatures| {
                features.allowed_usages.contains(USAGE) && features.flags.contains(flags)
            };
            if !supports(actual)
                || (!enabled.contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
                    && !supports(guaranteed))
            {
                return Err(Issue::UnsupportedAttachmentFormat);
            }
            self.shared = Some(
                gpu_checked(device, || Shared::new(device, request))
                    .map_err(|_| Issue::AllocationFailed)?,
            );
        }
        let shared = self.shared.as_mut().expect("validated pipeline resources");
        // Stage missing pipelines before making a replacement visible.
        shared.ensure_pipelines(device, request)?;
        if reuse {
            self.pool.reuse();
            return Ok(());
        }
        self.pool.replace(
            request.size,
            limit,
            || {
                gpu_checked(device, || shared.target(device, request.size))
                    .map_err(|_| Issue::AllocationFailed)
            },
            |done| fence(queue, done),
        )
    }

    pub fn note_submitted(&mut self) {
        self.pool.note_submitted();
    }
    pub fn skip(&mut self) {
        self.pool.skip();
    }
    pub fn stats(&self) -> WorldAttachmentStats {
        self.pool.stats()
    }

    pub fn world_view(&self) -> &wgpu::TextureView {
        &self.pool.active().expect("prepared world target").view
    }

    pub fn world_pipelines(&self) -> Pipelines<'_> {
        let shared = self.shared.as_ref().expect("prepared world pipelines");
        Pipelines {
            geometry: &shared.geometry,
            sprite: shared.sprite.as_ref(),
            #[cfg(feature = "text")]
            text: shared.text.as_ref(),
        }
    }

    pub fn composite(&self, pass: &mut wgpu::RenderPass<'_>, sampling: CompositeSampling) {
        let target = self.pool.active().expect("prepared composite target");
        let shared = self.shared.as_ref().expect("prepared composite pipeline");
        let (_, pipeline) = shared.composite.as_ref().expect("prepared surface format");
        pass.set_pipeline(pipeline);
        pass.set_bind_group(
            0,
            &target.bindings[usize::from(sampling == CompositeSampling::Linear)],
            &[],
        );
        pass.draw(0..3, 0..1);
    }
}

fn fence(queue: &wgpu::Queue, done: Arc<AtomicBool>) {
    // Called between submits from the single renderer thread. All prior
    // submitted uses of the retired target are covered by this callback.
    queue.on_submitted_work_done(move || done.store(true, Ordering::Release));
}

impl Shared {
    fn new(device: &wgpu::Device, request: &Request<'_>) -> Self {
        Self {
            geometry: super::geometry_pipeline(device, FORMAT),
            sprite: request
                .sprite_layout
                .map(|l| super::sprites::pipeline(device, FORMAT, l, "sprite_fragment")),
            #[cfg(feature = "text")]
            text: request
                .text_layout
                .map(|l| super::sprites::pipeline(device, FORMAT, l, "text_fragment")),
            layout: sampled_texture_layout(device, "World composite texture layout"),
            samplers: FILTERS.map(|filter| {
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("World composite sampler"),
                    mag_filter: filter,
                    min_filter: filter,
                    ..Default::default()
                })
            }),
            composite: None,
        }
    }

    fn ensure_pipelines(
        &mut self,
        device: &wgpu::Device,
        request: &Request<'_>,
    ) -> Result<(), Issue> {
        if self
            .composite
            .as_ref()
            .is_none_or(|(format, _)| *format != request.surface)
        {
            let pipeline = gpu_checked(device, || {
                composite_pipeline(device, &self.layout, request.surface)
            })
            .map_err(|_| Issue::AllocationFailed)?;
            self.composite = Some((request.surface, pipeline));
        }
        #[cfg(feature = "text")]
        if self.text.is_none()
            && let Some(layout) = request.text_layout
        {
            self.text = Some(
                gpu_checked(device, || {
                    super::sprites::pipeline(device, FORMAT, layout, "text_fragment")
                })
                .map_err(|_| Issue::AllocationFailed)?,
            );
        }
        Ok(())
    }

    fn target(&self, device: &wgpu::Device, [width, height]: [u32; 2]) -> Target {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Fixed world color attachment"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: USAGE,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bindings = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Fixed world target sampling"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[i]),
                    },
                ],
            })
        });
        Target {
            _texture: texture,
            view,
            bindings,
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "runs on a native graphics adapter"]
    fn offscreen_retirement_observes_the_final_gpu_submission() {
        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        println!("retirement adapter {:?}", adapter.get_info());
        let mut offscreen = Offscreen::default();
        let request = |size| Request {
            size,
            surface: FORMAT,
            sprite_layout: None,
            #[cfg(feature = "text")]
            text_layout: None,
        };
        offscreen
            .prepare(&adapter, &device, &queue, request([32; 2]))
            .unwrap();
        let source = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 4,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let result = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        for marker in [1u32, 62] {
            queue.write_buffer(&source, 0, &marker.to_ne_bytes());
            let mut encoder = device.create_command_encoder(&Default::default());
            drop(super::super::color_pass(
                &mut encoder,
                "Retirement test world",
                offscreen.world_view(),
                crate::Color::WHITE,
            ));
            encoder.copy_buffer_to_buffer(&source, 0, &result, 0, 4);
            queue.submit([encoder.finish()]);
            offscreen.note_submitted();
        }
        let (send, receive) = mpsc::channel();
        result
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |outcome| {
                send.send(outcome).unwrap()
            });
        offscreen
            .prepare(&adapter, &device, &queue, request([16; 2]))
            .unwrap();
        assert_eq!(offscreen.stats().retired_last_use, 2);
        assert_eq!(offscreen.stats().retired_bytes, 4096);
        let started = Instant::now();
        loop {
            offscreen.poll_retirement(&device);
            if offscreen.stats().retired_bytes == 0 {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "retirement timed out"
            );
            std::thread::yield_now();
        }
        assert_eq!(offscreen.stats().completed_last_use, 2);
        receive
            .try_recv()
            .expect("GPU mapping preceding retirement already finished")
            .unwrap();
        let mapped = result.slice(..).get_mapped_range().unwrap();
        assert_eq!(&*mapped, &62u32.to_ne_bytes());
        println!("retired last_use=2, completion observed, final submission marker=62");
    }
}

fn composite_pipeline(
    device: &wgpu::Device,
    bind: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("World composite shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/world_composite.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("World composite pipeline layout"),
        bind_group_layouts: &[Some(bind)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("World composite pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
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
