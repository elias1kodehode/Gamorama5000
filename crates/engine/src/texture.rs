use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
const BYTE_BUDGET: usize = 256 * 1024 * 1024;
const TEXTURE_LIMIT: usize = 4096;

/// An immutable texture owned by one running application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextureHandle {
    pub(crate) owner: u64,
    pub(crate) index: u32,
    size: [u32; 2],
}

impl TextureHandle {
    /// The texture's width and height in pixels.
    pub fn size(self) -> [u32; 2] {
        self.size
    }

    pub(crate) fn uv_bounds(self, [x, y, width, height]: [u32; 4]) -> Option<[[f32; 2]; 2]> {
        let right = x.checked_add(width)?;
        let bottom = y.checked_add(height)?;
        let [w, h] = self.size;
        if width == 0 || height == 0 || right > w || bottom > h {
            return None;
        }
        Some([
            [x as f32 / w as f32, y as f32 / h as f32],
            [right as f32 / w as f32, bottom as f32 / h as f32],
        ])
    }

    #[cfg(test)]
    pub(crate) fn test(owner: u64, index: u32, size: [u32; 2]) -> Self {
        Self { owner, index, size }
    }
}

/// Sampling between source texels when a sprite is scaled or rotated.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TextureFilter {
    Nearest,
    Linear,
}

/// An image or graphics error during immutable texture registration.
#[derive(Debug, PartialEq, Eq)]
pub enum TextureError {
    InvalidDimensions,
    ImageSizeOverflow,
    ByteLength { expected: usize, actual: usize },
    Capacity,
    Graphics(String),
}

impl fmt::Display for TextureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => {
                f.write_str("texture dimensions are zero or exceed the device limit")
            }
            Self::ImageSizeOverflow => f.write_str("RGBA8 image size cannot be represented"),
            Self::ByteLength { expected, actual } => {
                write!(f, "RGBA8 image needs {expected} bytes, received {actual}")
            }
            Self::Capacity => f.write_str("application texture capacity exceeded"),
            Self::Graphics(error) => write!(f, "graphics texture error ({error})"),
        }
    }
}

impl std::error::Error for TextureError {}

/// Available during texture-enabled application initialization. Registered
/// textures are immutable and live until the application shuts down.
pub struct TextureRegistry<'a> {
    pub(crate) store: &'a mut TextureStore,
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
}

impl TextureRegistry<'_> {
    /// Uploads tightly packed RGBA8 rows from top to bottom. RGB is sRGB and
    /// alpha is straight and linear. The pixels are copied during this call.
    pub fn create_rgba8(
        &mut self,
        [width, height]: [u32; 2],
        pixels: &[u8],
        filter: TextureFilter,
    ) -> Result<TextureHandle, TextureError> {
        let row = image_layout(
            width,
            height,
            self.device.limits().max_texture_dimension_2d,
            pixels.len(),
        )?;
        let bytes = self
            .store
            .bytes
            .checked_add(pixels.len())
            .filter(|&n| n <= BYTE_BUDGET);
        if self.store.textures.len() >= TEXTURE_LIMIT || bytes.is_none() {
            return Err(TextureError::Capacity);
        }
        self.store
            .textures
            .try_reserve(1)
            .map_err(|_| TextureError::Capacity)?;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let filter_index = usize::from(filter == TextureFilter::Linear);
        let resource = gpu_checked(self.device, || {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Immutable RGBA8 sprite texture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let binding = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Sprite texture and sampler"),
                layout: &self.store.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(
                            &self.store.samplers[filter_index],
                        ),
                    },
                ],
            });
            self.queue.write_texture(
                texture.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
                size,
            );
            TextureResource {
                _texture: texture,
                binding,
            }
        })?;
        let handle = TextureHandle {
            owner: self.store.owner,
            index: self.store.textures.len() as u32,
            size: [width, height],
        };
        self.store.textures.push(resource);
        self.store.bytes += pixels.len();
        #[cfg(feature = "profiling")]
        {
            self.store.uploads += 1;
        }
        Ok(handle)
    }

    /// Uploads a CPU-authored [`crate::SpriteImage`] as an immutable GPU texture.
    pub fn register_sprite_image(
        &mut self,
        image: &crate::SpriteImage,
        filter: TextureFilter,
    ) -> Result<TextureHandle, TextureError> {
        self.create_rgba8(image.size(), image.rgba(), filter)
    }
}

fn image_layout(width: u32, height: u32, limit: u32, actual: usize) -> Result<u32, TextureError> {
    if width == 0 || height == 0 || width > limit || height > limit {
        return Err(TextureError::InvalidDimensions);
    }
    let row = width
        .checked_mul(4)
        .ok_or(TextureError::ImageSizeOverflow)?;
    let expected = (row as usize)
        .checked_mul(height as usize)
        .ok_or(TextureError::ImageSizeOverflow)?;
    if expected != actual {
        return Err(TextureError::ByteLength { expected, actual });
    }
    Ok(row)
}

pub(crate) struct TextureStore {
    pub(crate) owner: u64,
    pub(crate) layout: wgpu::BindGroupLayout,
    samplers: [wgpu::Sampler; 2],
    textures: Vec<TextureResource>,
    bytes: usize,
    #[cfg(feature = "profiling")]
    pub(crate) uploads: u64,
}

struct TextureResource {
    _texture: wgpu::Texture,
    binding: wgpu::BindGroup,
}

impl TextureStore {
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self, TextureError> {
        let owner = NEXT_OWNER
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| TextureError::Capacity)?;
        gpu_checked(device, || {
            let layout = sampled_texture_layout(device, "Sprite texture layout");
            let samplers = [wgpu::FilterMode::Nearest, wgpu::FilterMode::Linear].map(|filter| {
                device.create_sampler(&wgpu::SamplerDescriptor {
                    mag_filter: filter,
                    min_filter: filter,
                    ..Default::default()
                })
            });
            Self {
                owner,
                layout,
                samplers,
                textures: Vec::new(),
                bytes: 0,
                #[cfg(feature = "profiling")]
                uploads: 0,
            }
        })
    }

    pub(crate) fn binding(&self, index: u32) -> Option<&wgpu::BindGroup> {
        self.textures
            .get(index as usize)
            .map(|texture| &texture.binding)
    }

    #[cfg(feature = "profiling")]
    pub(crate) fn count(&self) -> u64 {
        self.textures.len() as u64
    }
}

pub(crate) fn sampled_texture_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

pub(crate) fn gpu_checked<T>(
    device: &wgpu::Device,
    operation: impl FnOnce() -> T,
) -> Result<T, TextureError> {
    let out_of_memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let result = operation();
    let errors = [
        pollster::block_on(validation.pop()),
        pollster::block_on(internal.pop()),
        pollster::block_on(out_of_memory.pop()),
    ];
    if let Some(error) = errors.into_iter().flatten().next() {
        return Err(TextureError::Graphics(error.to_string()));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_uses_tight_rgba8_rows_and_checks_dimensions_and_size() {
        assert_eq!(image_layout(3, 5, 512, 60), Ok(12));
        assert_eq!(image_layout(1, 7, 512, 28), Ok(4));
        assert_eq!(
            image_layout(0, 7, 512, 0),
            Err(TextureError::InvalidDimensions)
        );
        assert_eq!(
            image_layout(1, 513, 512, 0),
            Err(TextureError::InvalidDimensions)
        );
        assert_eq!(
            image_layout(3, 5, 512, 59),
            Err(TextureError::ByteLength {
                expected: 60,
                actual: 59
            })
        );
        assert_eq!(
            image_layout(u32::MAX, 2, u32::MAX, 0),
            Err(TextureError::ImageSizeOverflow)
        );
    }

    #[test]
    fn source_regions_use_top_left_edges_and_check_overflow() {
        let texture = TextureHandle::test(1, 0, [10, 5]);
        assert_eq!(
            texture.uv_bounds([0, 0, 10, 5]),
            Some([[0.0, 0.0], [1.0, 1.0]])
        );
        assert_eq!(
            texture.uv_bounds([2, 1, 3, 3]),
            Some([[0.2, 0.2], [0.5, 0.8]])
        );
        for region in [
            [0, 0, 0, 5],
            [0, 0, 5, 6],
            [u32::MAX, 0, 2, 1],
            [10, 2, 1, 1],
        ] {
            assert_eq!(texture.uv_bounds(region), None);
        }
    }
}
