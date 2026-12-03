use std::time::Instant;

use wgpu::{Device, RenderPipeline, TextureFormat, TextureView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Direct,
    Matched,
    Nearest,
    Linear,
}

struct Target {
    size: [u32; 2],
    view: TextureView,
    binding: wgpu::BindGroup,
}

pub(super) struct Presentation {
    mode: Mode,
    stretch: bool,
    target: Option<Target>,
    compose: RenderPipeline,
    hud: RenderPipeline,
    sampler: wgpu::Sampler,
    format: TextureFormat,
    capture: bool,
    pub number: u32,
}

pub(super) fn content([w, h]: [u32; 2], stretch: bool) -> [u32; 4] {
    if stretch {
        return [0, 0, w, h];
    }
    let scale = (w as f64 / 800.0).min(h as f64 / 600.0);
    let width = (800.0 * scale).round().clamp(1.0, w as f64) as u32;
    let height = (600.0 * scale).round().clamp(1.0, h as f64) as u32;
    [(w - width) / 2, (h - height) / 2, width, height]
}

fn pipeline(device: &Device, format: TextureFormat, fragment: &str) -> RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(fragment),
        source: wgpu::ShaderSource::Wgsl(include_str!("composite.wgsl").into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment),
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

impl Presentation {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let mode = match std::env::var("VIEW_MODE").as_deref() {
            Ok("direct") => Mode::Direct,
            Ok("matched") => Mode::Matched,
            Ok("nearest") => Mode::Nearest,
            Ok("linear") => Mode::Linear,
            other => panic!("unsupported experiment mode: {other:?}"),
        };
        let filter = if mode == Mode::Linear {
            wgpu::FilterMode::Linear
        } else {
            wgpu::FilterMode::Nearest
        };
        Self {
            mode,
            stretch: std::env::var("VIEW_POLICY").as_deref() == Ok("stretch"),
            target: None,
            compose: pipeline(device, format, "compose"),
            hud: pipeline(device, format, "hud"),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("world sampling"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            }),
            format,
            capture: std::env::var_os("VIEW_CAPTURE").is_some(),
            number: 0,
        }
    }

    pub fn capture_enabled(&self) -> bool {
        self.capture
    }
    pub fn capture_due(&self) -> bool {
        self.capture && matches!(self.number, 9 | 40 | 70)
    }

    pub fn ensure_target(&mut self, device: &Device, surface: [u32; 2]) -> Result<(), String> {
        let [_, _, width, height] = content(surface, self.stretch);
        let size = match self.mode {
            Mode::Direct => return Ok(()),
            Mode::Matched => [width, height],
            _ => [160, 120],
        };
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return Ok(());
        }
        if size
            .into_iter()
            .any(|v| v == 0 || v > device.limits().max_texture_dimension_2d)
            || u64::from(size[0]) * u64::from(size[1]) * 4 > 64 * 1024 * 1024
        {
            return Err(format!(
                "research target exceeds dimension or 64 MiB limit {size:?}"
            ));
        }
        let start = Instant::now();
        let target = crate::texture::gpu_checked(device, || {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("experiment world"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("world view"),
                layout: &self.compose.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            Target {
                size,
                view,
                binding,
            }
        })
        .map_err(|e| e.to_string())?;
        self.target = Some(target);
        println!(
            "allocation,{},{},{},{},{}",
            self.number,
            size[0],
            size[1],
            size[0] as u64 * size[1] as u64 * 4,
            start.elapsed().as_nanos()
        );
        Ok(())
    }

    pub fn world_target<'a>(&'a self, surface: &'a TextureView) -> &'a TextureView {
        self.target.as_ref().map_or(surface, |t| &t.view)
    }

    pub fn world_rect(&self, surface: [u32; 2]) -> [u32; 4] {
        self.target.as_ref().map_or_else(
            || content(surface, self.stretch),
            |t| [0, 0, t.size[0], t.size[1]],
        )
    }

    pub fn finish(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        surface: &TextureView,
        size: [u32; 2],
    ) {
        let Some(target) = &self.target else { return };
        let load = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("world composition and native overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: surface,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        set_rect(&mut pass, content(size, self.stretch));
        pass.set_pipeline(&self.compose);
        pass.set_bind_group(0, &target.binding, &[]);
        pass.draw(0..3, 0..1);
        self.overlay(&mut pass, size);
    }

    pub fn direct_overlay(&self, pass: &mut wgpu::RenderPass<'_>, size: [u32; 2]) {
        if self.target.is_none() {
            self.overlay(pass, size);
        }
    }

    fn overlay(&self, pass: &mut wgpu::RenderPass<'_>, size: [u32; 2]) {
        // Bound fragment work to the native HUD rectangle. Clip tiny windows.
        set_rect(pass, [0, 0, size[0], size[1]]);
        pass.set_scissor_rect(0, 0, 84.min(size[0]), 30.min(size[1]));
        pass.set_pipeline(&self.hud);
        pass.draw(0..3, 0..1);
    }
}

pub(super) fn set_rect(pass: &mut wgpu::RenderPass<'_>, [x, y, w, h]: [u32; 4]) {
    pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
    pass.set_scissor_rect(x, y, w, h);
}

// Used only by the photographic runs, after normal rendering and before presentation.
pub(super) fn capture(
    device: &Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    number: u32,
) -> Result<(), String> {
    let size = texture.size();
    let pitch = (size.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture readback"),
        size: u64::from(pitch) * u64::from(size.height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    rx.recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let view = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|e| e.to_string())?;
    let is_bgra = match texture.format() {
        TextureFormat::Bgra8UnormSrgb | TextureFormat::Bgra8Unorm => true,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm => false,
        other => return Err(format!("unsupported evidence readback format {other:?}")),
    };
    let mut image = format!("P6\n{} {}\n255\n", size.width, size.height).into_bytes();
    for row in view.chunks_exact(pitch as usize) {
        for p in row[..size.width as usize * 4].as_chunks::<4>().0 {
            image.extend_from_slice(&if is_bgra {
                [p[2], p[1], p[0]]
            } else {
                [p[0], p[1], p[2]]
            });
        }
    }
    let prefix = std::env::var("VIEW_CAPTURE").map_err(|e| e.to_string())?;
    std::fs::write(format!("{prefix}-{number}.ppm"), image).map_err(|e| e.to_string())
}
