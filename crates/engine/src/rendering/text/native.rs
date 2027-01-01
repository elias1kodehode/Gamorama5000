#[cfg(feature = "profiling")]
use super::atlas::Rejection;
use super::atlas::{MAX_PAGES, PAGE_SIZE, Tile};
use super::{Bucket, GlyphCache, PreparedGlyph};
use crate::drawing::TextDraw;
use crate::presentation::NativeViewport;
use crate::texture::{gpu_checked, sampled_texture_layout};
use crate::viewport::WindowMetrics;

#[cfg(feature = "profiling")]
use crate::profiling::TextRenderSample;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
const USAGE: wgpu::TextureUsages =
    wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_DST);

struct Page {
    texture: wgpu::Texture,
    binding: wgpu::BindGroup,
}

struct PendingWrite {
    tile: Tile,
    range: std::ops::Range<usize>,
}

struct GpuAtlas {
    pages: Vec<Page>,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pending: Vec<PendingWrite>,
    staging: Vec<u8>,
    #[cfg(feature = "profiling")]
    writes: u32,
    #[cfg(feature = "profiling")]
    bytes: usize,
    #[cfg(feature = "profiling")]
    created: u32,
    #[cfg(feature = "profiling")]
    time: Option<std::time::Duration>,
}

pub(in crate::rendering) struct NativeText {
    cache: GlyphCache,
    gpu: GpuAtlas,
    pub pipeline: wgpu::RenderPipeline,
    #[cfg(feature = "profiling")]
    sample: Option<TextRenderSample>,
}

impl NativeText {
    pub fn new(
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        target: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let features = adapter.get_texture_format_features(FORMAT);
        if !features.allowed_usages.contains(USAGE)
            || !features
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
            || device.limits().max_texture_dimension_2d < u32::from(PAGE_SIZE)
        {
            return Err(
                "Text requires filterable 512 by 512 R8Unorm textures with COPY_DST".into(),
            );
        }
        gpu_checked(device, || {
            let layout = sampled_texture_layout(device, "Glyph coverage layout");
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Glyph coverage sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let pipeline =
                super::super::sprites::pipeline(device, target, &layout, "text_fragment");
            Self {
                cache: GlyphCache::default(),
                pipeline,
                gpu: GpuAtlas {
                    pages: Vec::with_capacity(MAX_PAGES),
                    layout,
                    sampler,
                    pending: Vec::new(),
                    staging: Vec::new(),
                    #[cfg(feature = "profiling")]
                    writes: 0,
                    #[cfg(feature = "profiling")]
                    bytes: 0,
                    #[cfg(feature = "profiling")]
                    created: 0,
                    #[cfg(feature = "profiling")]
                    time: None,
                },
                #[cfg(feature = "profiling")]
                sample: None,
            }
        })
        .map_err(|e| e.to_string())
    }

    pub(in crate::rendering) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.gpu.layout
    }

    pub fn update_target(&mut self, device: &wgpu::Device, target: wgpu::TextureFormat) {
        self.pipeline =
            super::super::sprites::pipeline(device, target, &self.gpu.layout, "text_fragment");
    }

    pub fn begin_redraw(&mut self, #[cfg(feature = "profiling")] profile: bool) {
        self.cache.begin_redraw();
        self.reset_redraw(
            #[cfg(feature = "profiling")]
            profile,
        );
    }

    pub fn begin_redraw_unbounded(&mut self, #[cfg(feature = "profiling")] profile: bool) {
        self.cache.begin_redraw_unbounded();
        self.reset_redraw(
            #[cfg(feature = "profiling")]
            profile,
        );
    }

    fn reset_redraw(&mut self, #[cfg(feature = "profiling")] profile: bool) {
        self.gpu.pending.clear();
        self.gpu.staging.clear();
        #[cfg(feature = "profiling")]
        {
            self.sample = profile.then(TextRenderSample::default);
            self.cache.raster_time = profile.then_some(std::time::Duration::ZERO);
            self.gpu.time = self.cache.raster_time;
            self.gpu.writes = 0;
            self.gpu.bytes = 0;
            self.gpu.created = 0;
        }
    }

    pub fn append(
        &mut self,
        metrics: WindowMetrics,
        world: Option<NativeViewport>,
        mut draw: TextDraw<'_>,
    ) -> Result<(), String> {
        let layout = &draw.command.layout;
        #[cfg(feature = "profiling")]
        if let Some(sample) = &mut self.sample {
            sample.empty += layout.empty_outline_count() as u32;
        }
        let bucket = match world {
            Some(viewport) => {
                Bucket::world(layout.local_em(), draw.transform, draw.extent, viewport)
            }
            None => Bucket::overlay(layout.local_em(), draw.transform, metrics),
        };
        let Some(bucket) = bucket else { return Ok(()) };
        for index in layout.drawable_indices() {
            let glyph = self.cache.prepare(layout, index, bucket, |tile, data| {
                self.gpu.stage(tile, data)
            })?;
            #[cfg(feature = "profiling")]
            let started = self.sample.map(|_| std::time::Instant::now());
            let vertices = match &glyph {
                PreparedGlyph::Coverage { quad, .. } => {
                    draw.coverage(quad.page, quad.local, quad.uv)
                }
                PreparedGlyph::Box { edges, .. } => draw.fallback(*edges),
                _ => 0,
            };
            #[cfg(feature = "profiling")]
            if let Some(sample) = &mut self.sample {
                sample.geometry += started.expect("profile timer").elapsed();
                sample.vertices += vertices as u32;
                match glyph {
                    PreparedGlyph::Coverage { missing, .. } => sample.missing += u32::from(missing),
                    PreparedGlyph::Box { missing, .. } => {
                        sample.fallback += 1;
                        sample.missing += u32::from(missing);
                        sample.raster_failures += u32::from(!missing);
                    }
                    PreparedGlyph::Empty => sample.empty += 1,
                    PreparedGlyph::Deferred => sample.deferred += 1,
                    PreparedGlyph::Rejected(reason) => {
                        sample.rejected += 1;
                        sample.raster_failures += u32::from(matches!(reason, Rejection::Raster(_)));
                    }
                    PreparedGlyph::Whitespace => {}
                }
            }
            #[cfg(not(feature = "profiling"))]
            let _ = vertices;
        }
        Ok(())
    }

    pub fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        self.gpu.flush(device, queue)
    }

    pub fn binding(&self, page: u8) -> Option<&wgpu::BindGroup> {
        self.gpu
            .pages
            .get(usize::from(page))
            .map(|page| &page.binding)
    }

    #[cfg(feature = "profiling")]
    pub fn sample(&self) -> TextRenderSample {
        let mut sample = self.sample.unwrap_or_default();
        let atlas = &self.cache.atlas;
        sample.cache_hits = atlas.redraw.hits;
        sample.cache_misses = atlas.redraw.misses;
        sample.raster_attempts = atlas.redraw.attempts;
        sample.new_residents = atlas.redraw.new_residents;
        sample.accepted_coverage_bytes = atlas.redraw.accepted_bytes;
        sample.queue_writes = self.gpu.writes;
        sample.queue_coverage_bytes = self.gpu.bytes;
        sample.pages_created = self.gpu.created;
        sample.atlas_pages = self.gpu.pages.len();
        sample.cache_entries = atlas.entry_count();
        sample.padded_occupied_area = atlas.occupied;
        sample.raster = self.cache.raster_time.unwrap_or_default();
        sample.upload = self.gpu.time.unwrap_or_default();
        sample
    }
}

impl GpuAtlas {
    fn stage(&mut self, tile: Tile, data: &[u8]) -> Result<(), String> {
        let start = self.staging.len();
        self.pending
            .try_reserve(1)
            .map_err(|_| "cannot reserve glyph upload queue".to_owned())?;
        self.staging
            .try_reserve(data.len())
            .map_err(|_| "cannot reserve glyph upload staging".to_owned())?;
        self.staging.extend_from_slice(data);
        self.pending.push(PendingWrite {
            tile,
            range: start..self.staging.len(),
        });
        Ok(())
    }

    fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        if self.pending.is_empty() {
            return Ok(());
        }
        #[cfg(feature = "profiling")]
        let started = self.time.map(|_| std::time::Instant::now());
        let required_pages = self
            .pending
            .iter()
            .map(|write| usize::from(write.tile.page) + 1)
            .max()
            .unwrap_or(0);
        let existing_pages = self.pages.len();
        let new_count = required_pages.saturating_sub(existing_pages);
        let edge = u32::from(PAGE_SIZE);
        let result = gpu_checked(device, || {
            let mut created_pages = Vec::with_capacity(new_count);
            for _ in 0..new_count {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Glyph coverage page"),
                    size: wgpu::Extent3d {
                        width: edge,
                        height: edge,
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
                let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Glyph coverage page binding"),
                    layout: &self.layout,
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
                created_pages.push(Page { texture, binding });
            }
            for write in &self.pending {
                let index = usize::from(write.tile.page);
                let texture = if index < existing_pages {
                    &self.pages[index].texture
                } else {
                    &created_pages[index - existing_pages].texture
                };
                let [width, height] = write.tile.mask.size.map(u32::from);
                let [x, y] = write.tile.origin.map(u32::from);
                let data = &self.staging[write.range.clone()];
                // Queue writes accept tight rows. The backend may repack and initialize
                // the new texture internally before its first partial write or sample.
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        ..texture.as_image_copy()
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width),
                        rows_per_image: None,
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
            created_pages
        })
        .map_err(|e| e.to_string());
        #[cfg(feature = "profiling")]
        let (writes, bytes) = (self.pending.len() as u32, self.staging.len());
        self.pending.clear();
        self.staging.clear();
        let created_pages = result?;
        #[cfg(feature = "profiling")]
        {
            self.created += created_pages.len() as u32;
            self.writes += writes;
            self.bytes += bytes;
            if let (Some(time), Some(started)) = (&mut self.time, started) {
                *time += started.elapsed();
            }
        }
        self.pages.extend(created_pages);
        Ok(())
    }
}
