use crate::TextureError;
use crate::drawing::SpriteFrame;
use crate::texture::{TextureStore, gpu_checked};

use super::buffer_capacity;
#[cfg(feature = "profiling")]
use super::{RenderSample, measure};

const SPRITE_SHADER: &str = include_str!("../shaders/sprite_2d.wgsl");
pub(super) const SPRITE_STRIDE: u64 = size_of::<[f32; 8]>() as u64;
const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];

pub(super) struct SpriteRenderer {
    pub store: TextureStore,
    pub pipeline: wgpu::RenderPipeline,
}

impl SpriteRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<Self, TextureError> {
        let store = TextureStore::new(device)?;
        let pipeline = gpu_checked(device, || {
            pipeline(device, format, &store.layout, "sprite_fragment")
        })?;
        Ok(Self { store, pipeline })
    }
}

#[derive(Default)]
pub(super) struct TexturedBuffer {
    pub buffer: Option<wgpu::Buffer>,
    bytes: Vec<[[u8; 4]; 8]>,
}

impl TexturedBuffer {
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &SpriteFrame,
        #[cfg(feature = "profiling")] mut profile: Option<&mut RenderSample>,
    ) -> Result<(), String> {
        let count = u32::try_from(frame.vertices.len())
            .map_err(|_| "The 2D frame has too many sprite vertices".to_owned())?;
        if count == 0 {
            return Ok(());
        }
        let required = u64::from(count) * SPRITE_STRIDE;
        let current = self.buffer.as_ref().map_or(0, wgpu::Buffer::size);
        let capacity = buffer_capacity(current, required, device.limits().max_buffer_size)
            .ok_or_else(|| "Sprite geometry exceeds the device's vertex-buffer limit".to_owned())?;
        if capacity > current {
            self.buffer = Some(measure_stage!(
                profile,
                buffer_growth,
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Sprite vertex buffer"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            ));
            #[cfg(feature = "profiling")]
            if let Some(sample) = profile.as_deref_mut() {
                sample.reallocations += 1;
            }
        }
        measure_stage!(profile, serialization, {
            self.bytes.clear();
            self.bytes.extend(
                frame
                    .vertices
                    .iter()
                    .map(|v| pack(v.position, v.uv, v.color)),
            );
        });
        let buffer = self
            .buffer
            .as_ref()
            .expect("nonempty sprites have a vertex buffer");
        let bytes = self.bytes.as_slice().as_flattened().as_flattened();
        measure_stage!(profile, write_buffer, queue.write_buffer(buffer, 0, bytes));
        #[cfg(feature = "profiling")]
        if let Some(sample) = profile {
            let sprite_vertices = frame
                .batches
                .iter()
                .filter(|batch| matches!(batch.kind, crate::drawing::BatchKind::Sprite(_)))
                .map(|batch| batch.vertices.len() as u64)
                .sum::<u64>();
            sample.sprite_vertices = sprite_vertices;
            sample.sprite_vertex_bytes = sprite_vertices * SPRITE_STRIDE;
            sample.vertices += u64::from(count);
            sample.uploaded_bytes += required;
        }
        Ok(())
    }
}

fn pack([x, y]: [f32; 2], [u, v]: [f32; 2], [r, g, b, a]: [f32; 4]) -> [[u8; 4]; 8] {
    [x, y, u, v, r, g, b, a].map(f32::to_ne_bytes)
}

pub(super) fn pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::BindGroupLayout,
    fragment: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("2D sprite shader"),
        source: wgpu::ShaderSource::Wgsl(SPRITE_SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("2D sprite pipeline layout"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("2D sprite pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("sprite_vertex"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: SPRITE_STRIDE,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &ATTRIBUTES,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment),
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
    fn sprite_bytes_match_shader_attributes_and_retain_exact_bits() {
        let values = [-0.0, 1.0, 0.25, 0.75, 1.0, 0.5, 0.0, 0.125];
        let bytes = pack(
            [values[0], values[1]],
            [values[2], values[3]],
            [values[4], values[5], values[6], values[7]],
        );
        assert_eq!(bytes.as_slice().as_flattened().len() as u64, SPRITE_STRIDE);
        assert_eq!(
            bytes.map(f32::from_ne_bytes).map(f32::to_bits),
            values.map(f32::to_bits)
        );
        assert_eq!(ATTRIBUTES.map(|attribute| attribute.offset), [0, 8, 16]);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn sprite_shader_is_valid_wgsl() {
        use wgpu::naga::{front::wgsl, valid};
        let shader = wgsl::parse_str(SPRITE_SHADER).expect("parse 2D sprite shader");
        valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
            .validate(&shader)
            .expect("validate 2D sprite shader");
    }
}
