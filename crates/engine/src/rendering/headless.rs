//! Display-free offscreen GPU rendering and RGBA/PNG frame readback.

use std::error::Error;
use std::fmt;
use std::sync::mpsc;

#[cfg(feature = "text")]
use super::text;
use super::{Encoding, RenderCore, WorldEncoding, offscreen};
use crate::drawing::{Draw2d, LayerProjection};
use crate::presentation::{
    PresentationFrame, WorldRenderMode, WorldRenderOutcome, WorldRenderReport,
};
use crate::{TextureError, TextureRegistry};

const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const BYTES_PER_PIXEL: u32 = 4;

/// Failure during headless offscreen GPU initialization, rendering, readback,
/// or PNG export.
#[derive(Debug)]
#[non_exhaustive]
pub enum CaptureError {
    /// No hardware or software fallback graphics adapter was available.
    AdapterUnavailable(String),
    /// The headless graphics device could not be created.
    DeviceCreation(String),
    /// Target dimensions were zero or exceeded the graphics device limit.
    InvalidDimensions { width: u32, height: u32 },
    /// Frame preparation, encoding, or GPU submission failed.
    Rendering(String),
    /// Mapping or reading back the rendered RGBA8 pixels failed.
    Readback(String),
    /// Encoding the captured RGBA8 pixels to PNG failed.
    #[cfg(feature = "asset-png")]
    PngEncoding(String),
    /// Writing the encoded PNG file to disk failed.
    #[cfg(feature = "asset-png")]
    Io(std::io::Error),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AdapterUnavailable(msg) => {
                write!(f, "No headless graphics adapter available: {msg}")
            }
            Self::DeviceCreation(msg) => {
                write!(f, "Could not create headless graphics device: {msg}")
            }
            Self::InvalidDimensions { width, height } => {
                write!(f, "Invalid capture target dimensions: {width}x{height}")
            }
            Self::Rendering(msg) => write!(f, "Headless rendering failed: {msg}"),
            Self::Readback(msg) => write!(f, "Headless pixel readback failed: {msg}"),
            #[cfg(feature = "asset-png")]
            Self::PngEncoding(msg) => write!(f, "PNG encoding failed: {msg}"),
            #[cfg(feature = "asset-png")]
            Self::Io(err) => write!(f, "Could not write PNG file: {err}"),
        }
    }
}

impl Error for CaptureError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            #[cfg(feature = "asset-png")]
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

/// Top-down RGBA8 sRGB pixel buffer captured from a headless GPU render pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed row-major RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

impl CapturedFrame {
    /// Returns the `[r, g, b, a]` pixel at `(x, y)` (top-left origin), or
    /// `None` if out of bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let offset = (y as usize * self.width as usize + x as usize) * BYTES_PER_PIXEL as usize;
        let slice = self.rgba.get(offset..offset + 4)?;
        Some([slice[0], slice[1], slice[2], slice[3]])
    }

    /// Encodes this RGBA8 frame to PNG bytes.
    #[cfg(feature = "asset-png")]
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, CaptureError> {
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL as usize));
        if self.width == 0 || self.height == 0 || expected != Some(self.rgba.len()) {
            return Err(CaptureError::InvalidDimensions {
                width: self.width,
                height: self.height,
            });
        }
        let mut out = Vec::new();
        {
            let mut encoder = ::png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(::png::ColorType::Rgba);
            encoder.set_depth(::png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|err| CaptureError::PngEncoding(err.to_string()))?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|err| CaptureError::PngEncoding(err.to_string()))?;
        }
        Ok(out)
    }

    /// Encodes and writes this RGBA8 frame to `path` as a PNG file.
    #[cfg(feature = "asset-png")]
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<(), CaptureError> {
        let bytes = self.to_png_bytes()?;
        std::fs::write(path, bytes).map_err(CaptureError::Io)
    }
}

struct CaptureTarget {
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    staging: wgpu::Buffer,
}

impl CaptureTarget {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self, CaptureError> {
        let limit = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > limit || height > limit {
            return Err(CaptureError::InvalidDimensions { width, height });
        }
        let unpadded_bytes_per_row = width
            .checked_mul(BYTES_PER_PIXEL)
            .ok_or(CaptureError::InvalidDimensions { width, height })?;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row
            .checked_add(align - 1)
            .map(|n| (n / align) * align)
            .ok_or(CaptureError::InvalidDimensions { width, height })?;
        let staging_size = u64::from(padded_bytes_per_row)
            .checked_mul(u64::from(height))
            .ok_or(CaptureError::InvalidDimensions { width, height })?;
        if staging_size > device.limits().max_buffer_size {
            return Err(CaptureError::InvalidDimensions { width, height });
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Headless capture color attachment"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Headless capture readback buffer"),
            size: staging_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Self {
            width,
            height,
            padded_bytes_per_row,
            texture,
            view,
            staging,
        })
    }
}

/// Reusable, display-free `wgpu` offscreen renderer for capturing headless frames.
///
/// Shares the engine's production 2D geometry, sprite, text, and offscreen
/// world-composition pipelines without creating a native window or surface.
pub struct HeadlessRenderer {
    core: RenderCore,
    target: Option<CaptureTarget>,
}

impl HeadlessRenderer {
    /// Initializes a headless GPU device without creating a window or surface.
    ///
    /// Falls back to a software adapter if no hardware adapter is available.
    pub fn new() -> Result<Self, CaptureError> {
        pollster::block_on(Self::initialize())
    }

    async fn initialize() -> Result<Self, CaptureError> {
        let instance = wgpu::Instance::default();
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
        {
            Ok(adapter) => adapter,
            Err(primary_err) => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    compatible_surface: None,
                    force_fallback_adapter: true,
                    ..Default::default()
                })
                .await
                .map_err(|fallback_err| {
                    CaptureError::AdapterUnavailable(format!(
                        "{primary_err}; fallback: {fallback_err}"
                    ))
                })?,
        };
        let core = RenderCore::from_adapter(adapter, TARGET_FORMAT)
            .await
            .map_err(CaptureError::DeviceCreation)?;
        Ok(Self { core, target: None })
    }

    /// Registers immutable GPU textures on this headless renderer.
    pub fn texture_registry(&mut self) -> Result<TextureRegistry<'_>, TextureError> {
        self.core.texture_registry()
    }

    /// Returns the texture owner token when startup textures were registered.
    pub(crate) fn texture_owner(&self) -> Option<u64> {
        self.core.texture_owner()
    }

    /// Renders a retained [`Draw2d`] frame into an offscreen `width x height`
    /// RGBA8 target and reads back the pixels.
    pub fn render_draw2d(
        &mut self,
        drawing: &mut Draw2d,
        width: u32,
        height: u32,
    ) -> Result<CapturedFrame, CaptureError> {
        self.core.check_error().map_err(CaptureError::Rendering)?;
        self.ensure_target(width, height)?;
        let viewport = (width as f32, height as f32);
        let batched = drawing.has_sprites();
        if batched {
            drawing.generate_mixed(
                viewport,
                &mut self.core.vertices,
                &mut self.core.sprite_frame,
            );
        } else {
            drawing.generate_vertices(viewport, &mut self.core.vertices);
        }
        let encoding = Encoding {
            background: drawing.clear_color(),
            batched,
            world: None,
        };
        self.submit_and_readback(&encoding, false)
    }

    /// Renders a retained [`PresentationFrame`] into an offscreen `width x height`
    /// RGBA8 target and reads back the pixels.
    pub fn render_presentation(
        &mut self,
        frame: &mut PresentationFrame,
        width: u32,
        height: u32,
    ) -> Result<CapturedFrame, CaptureError> {
        self.core.check_error().map_err(CaptureError::Rendering)?;
        self.ensure_target(width, height)?;
        self.core.offscreen.poll_retirement(&self.core.device);
        if frame.world_rendering() == WorldRenderMode::Direct {
            self.core.offscreen.direct(&self.core.queue);
        }
        frame.observe([width, height], 1.0, true);
        let prepared = frame.prepare_world().map_err(|(issue, _)| {
            CaptureError::Rendering(format!("Presentation could not be prepared: {issue:?}"))
        })?;
        #[cfg(feature = "text")]
        self.core
            .ensure_text_renderer(frame)
            .map_err(CaptureError::Rendering)?;
        if let WorldRenderMode::Fixed(settings) = prepared.mode {
            let request = offscreen::Request {
                size: settings.size(),
                surface: self.core.pipeline_format,
                sprite_layout: self.core.sprites.as_ref().map(|s| &s.store.layout),
                #[cfg(feature = "text")]
                text_layout: self.core.text.as_ref().map(text::NativeText::layout),
            };
            self.core
                .offscreen
                .prepare(
                    &self.core.adapter,
                    &self.core.device,
                    &self.core.queue,
                    request,
                )
                .map_err(|issue| {
                    CaptureError::Rendering(format!(
                        "Fixed-resolution world target preparation failed: {issue:?}"
                    ))
                })?;
        }
        #[cfg(feature = "text")]
        if let Some(text) = &mut self.core.text {
            text.begin_redraw_unbounded(
                #[cfg(feature = "profiling")]
                false,
            );
        }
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
        frame
            .world
            .append_layer(
                LayerProjection::Configured {
                    extent: prepared.mapping.reference_extent(),
                    camera: Some(prepared.mapping.camera()),
                },
                &mut self.core.vertices,
                &mut self.core.sprite_frame,
                #[cfg(feature = "text")]
                Some(&mut world_text),
            )
            .map_err(CaptureError::Rendering)?;
        let at_overlay = self.core.sprite_frame.batches.len();
        #[cfg(feature = "text")]
        let mut overlay_text = |draw: crate::drawing::TextDraw<'_>| {
            self.core
                .text
                .as_mut()
                .expect("retained text has a renderer")
                .append(prepared.mapping.metrics(), None, draw)
        };
        frame
            .overlay
            .append_layer(
                LayerProjection::Configured {
                    extent: prepared.mapping.metrics().logical_size(),
                    camera: None,
                },
                &mut self.core.vertices,
                &mut self.core.sprite_frame,
                #[cfg(feature = "text")]
                Some(&mut overlay_text),
            )
            .map_err(CaptureError::Rendering)?;
        #[cfg(feature = "text")]
        if let Some(text) = &mut self.core.text {
            text.flush(&self.core.device, &self.core.queue)
                .map_err(CaptureError::Rendering)?;
        }

        let fixed = matches!(prepared.mode, WorldRenderMode::Fixed(_));
        let encoding = Encoding {
            background: prepared.background,
            batched: true,
            world: Some(WorldEncoding {
                destination: prepared.viewport,
                raster: prepared.world_viewport,
                at_overlay,
                mode: prepared.mode,
            }),
        };
        let captured = self.submit_and_readback(&encoding, fixed)?;
        frame.did_present(prepared);
        frame.report_world_render(WorldRenderReport {
            mode: prepared.mode,
            outcome: WorldRenderOutcome::Presented,
            requested: Some(prepared.requested),
            displayed: Some(prepared.mapping.content()),
            attachments: self.core.offscreen.stats(),
        });
        Ok(captured)
    }

    fn ensure_target(&mut self, width: u32, height: u32) -> Result<(), CaptureError> {
        let needs_new = self
            .target
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height);
        if needs_new {
            self.target = Some(CaptureTarget::new(&self.core.device, width, height)?);
        }
        Ok(())
    }

    fn submit_and_readback(
        &mut self,
        encoding: &Encoding,
        fixed_world: bool,
    ) -> Result<CapturedFrame, CaptureError> {
        let vertex_count = self
            .core
            .upload_geometry(
                encoding.batched,
                #[cfg(feature = "profiling")]
                None,
            )
            .map_err(CaptureError::Rendering)?;
        let target = self
            .target
            .as_ref()
            .expect("capture target prepared before encoding");
        let mut encoder =
            self.core
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Headless 2D capture commands"),
                });
        self.core
            .encode_into(
                &mut encoder,
                &target.view,
                [target.width, target.height],
                vertex_count,
                encoding,
            )
            .map_err(CaptureError::Rendering)?;
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.padded_bytes_per_row),
                    rows_per_image: Some(target.height),
                },
            },
            wgpu::Extent3d {
                width: target.width,
                height: target.height,
                depth_or_array_layers: 1,
            },
        );
        self.core.queue.submit([encoder.finish()]);
        if fixed_world {
            self.core.offscreen.note_submitted();
        }
        self.core.check_error().map_err(CaptureError::Rendering)?;

        let slice = target.staging.slice(..);
        let (send, recv) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |outcome| {
            let _ = send.send(outcome);
        });
        let _ = self.core.device.poll(wgpu::PollType::wait_indefinitely());
        let outcome = recv
            .recv()
            .map_err(|err| CaptureError::Readback(format!("Readback callback dropped: {err}")))?;
        outcome
            .map_err(|err| CaptureError::Readback(format!("Staging buffer map failed: {err}")))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|err| CaptureError::Readback(format!("Staging range access failed: {err}")))?;
        let unpadded_row = (target.width * BYTES_PER_PIXEL) as usize;
        let padded_row = target.padded_bytes_per_row as usize;
        let mut rgba = Vec::with_capacity(unpadded_row * target.height as usize);
        for row in 0..target.height as usize {
            let start = row * padded_row;
            rgba.extend_from_slice(&mapped[start..start + unpadded_row]);
        }
        drop(mapped);
        target.staging.unmap();
        self.core.check_error().map_err(CaptureError::Readback)?;

        Ok(CapturedFrame {
            width: target.width,
            height: target.height,
            rgba,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::PresentationConfig;
    use crate::{AppBuilder, Color, WindowConfig};

    #[test]
    fn captured_frame_pixel_indexing_and_bounds() {
        let frame = CapturedFrame {
            width: 2,
            height: 2,
            rgba: vec![
                10, 20, 30, 255, // (0, 0)
                40, 50, 60, 255, // (1, 0)
                70, 80, 90, 255, // (0, 1)
                100, 110, 120, 255, // (1, 1)
            ],
        };
        assert_eq!(frame.pixel(0, 0), Some([10, 20, 30, 255]));
        assert_eq!(frame.pixel(1, 0), Some([40, 50, 60, 255]));
        assert_eq!(frame.pixel(0, 1), Some([70, 80, 90, 255]));
        assert_eq!(frame.pixel(1, 1), Some([100, 110, 120, 255]));
        assert_eq!(frame.pixel(2, 0), None);
        assert_eq!(frame.pixel(0, 2), None);
    }

    #[cfg(feature = "asset-png")]
    #[test]
    fn captured_frame_png_encoding_round_trips_and_validates() {
        let invalid_zero = CapturedFrame {
            width: 0,
            height: 2,
            rgba: Vec::new(),
        };
        assert!(matches!(
            invalid_zero.to_png_bytes(),
            Err(CaptureError::InvalidDimensions {
                width: 0,
                height: 2
            })
        ));

        let invalid_len = CapturedFrame {
            width: 2,
            height: 2,
            rgba: vec![0; 8],
        };
        assert!(matches!(
            invalid_len.to_png_bytes(),
            Err(CaptureError::InvalidDimensions {
                width: 2,
                height: 2
            })
        ));

        let frame = CapturedFrame {
            width: 3,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255, 0, 255, 255, 255,
                255, 0, 255, 128,
            ],
        };
        let bytes = frame.to_png_bytes().expect("valid PNG bytes");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = crate::assets::decode_png(&bytes).expect("round-trip decode");
        assert_eq!(decoded.size(), [3, 2]);
        assert_eq!(decoded.rgba(), frame.rgba.as_slice());

        let unique = format!("gamorama5000_013b2_capture_{}.png", std::process::id());
        let path = std::env::temp_dir().join(unique);
        frame.save_png(&path).expect("write PNG file");
        let on_disk = std::fs::read(&path).expect("read written PNG");
        let _ = std::fs::remove_file(&path);
        assert_eq!(on_disk, bytes);
    }

    #[test]
    fn headless_app_legacy_mode_captures_expected_pixels() {
        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let mut empty = Draw2d::default();
        assert!(matches!(
            renderer.render_draw2d(&mut empty, 0, 64),
            Err(CaptureError::InvalidDimensions {
                width: 0,
                height: 64
            })
        ));

        let mut app = AppBuilder::new(WindowConfig {
            title: "Legacy Capture".into(),
            width: 64,
            height: 64,
        })
        .build_headless(|_, _delta, _input, draw| {
            draw.set_clear_color(Color::rgba(0.0, 0.0, 0.8, 1.0));
            draw.fill_rectangle(16.0, 16.0, 32.0, 32.0, Color::rgba(1.0, 0.0, 0.0, 1.0));
        })
        .expect("build headless legacy app");

        app.step();
        let captured = app
            .capture_frame(&mut renderer)
            .expect("capture legacy headless frame");
        assert_eq!(captured.width, 64);
        assert_eq!(captured.height, 64);
        assert_eq!(captured.rgba.len(), 64 * 64 * 4);

        let corner = captured.pixel(2, 2).expect("corner pixel");
        let center = captured.pixel(32, 32).expect("center pixel");
        assert_ne!(corner, center);
        assert!(corner[2] > 180 && corner[0] < 20 && corner[3] == 255);
        assert!(center[0] > 200 && center[2] < 20 && center[3] == 255);

        // Exercise non-256-aligned row unpadding (37 * 4 = 148 bytes/row).
        let mut unaligned = AppBuilder::new(WindowConfig {
            title: "Unaligned Capture".into(),
            width: 37,
            height: 29,
        })
        .build_headless(|_, _delta, _input, draw| {
            draw.set_clear_color(Color::rgba(0.0, 0.6, 0.0, 1.0));
            draw.fill_rectangle(10.0, 8.0, 17.0, 13.0, Color::WHITE);
        })
        .expect("build unaligned headless app");
        unaligned.step();
        let small = unaligned
            .capture_frame(&mut renderer)
            .expect("capture unaligned frame");
        assert_eq!(small.width, 37);
        assert_eq!(small.height, 29);
        assert_eq!(small.rgba.len(), 37 * 29 * 4);
        let bg = small.pixel(1, 1).expect("background pixel");
        let fg = small.pixel(18, 14).expect("foreground pixel");
        assert!(bg[1] > 150 && bg[0] < 20 && bg[2] < 20 && bg[3] == 255);
        assert!(fg[0] > 240 && fg[1] > 240 && fg[2] > 240 && fg[3] == 255);
    }

    #[test]
    fn headless_app_presented_mode_captures_world_overlay_and_png() {
        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let config = PresentationConfig {
            background: Color::rgba(0.0, 0.7, 0.0, 1.0),
            ..PresentationConfig::default()
        };
        let mut app = AppBuilder::new(WindowConfig {
            title: "Presented Capture".into(),
            width: 64,
            height: 64,
        })
        .presentation(config)
        .build_headless(|_, _delta, _input, frame| {
            // Camera sits at world origin (0, 0) -> screen center (32, 32), so
            // [-16..16, -16..16] in world space maps to [16..48, 16..48] on screen.
            frame
                .world()
                .fill_rectangle(-16.0, -16.0, 32.0, 32.0, Color::WHITE);
            frame
                .overlay()
                .fill_rectangle(0.0, 0.0, 24.0, 24.0, Color::rgba(0.0, 0.0, 1.0, 1.0));
        })
        .expect("build headless presented app");

        app.step();
        let captured = app
            .capture_frame(&mut renderer)
            .expect("capture presented headless frame");
        assert_eq!(captured.width, 64);
        assert_eq!(captured.height, 64);
        assert_eq!(captured.rgba.len(), 64 * 64 * 4);

        let bg = captured.pixel(60, 60).expect("background pixel");
        let world = captured.pixel(36, 36).expect("world pixel");
        let overlay = captured.pixel(8, 8).expect("overlay pixel");
        let overlay_over_world = captured.pixel(20, 20).expect("overlay-over-world pixel");

        assert!(
            bg[1] > 180 && bg[0] < 20 && bg[2] < 20 && bg[3] == 255,
            "unexpected background pixel: {bg:?}"
        );
        assert!(
            world[0] > 240 && world[1] > 240 && world[2] > 240 && world[3] == 255,
            "unexpected world pixel: {world:?}"
        );
        assert!(
            overlay[2] > 240 && overlay[0] < 20 && overlay[1] < 20 && overlay[3] == 255,
            "unexpected overlay pixel: {overlay:?}"
        );
        assert!(
            overlay_over_world[2] > 240
                && overlay_over_world[0] < 20
                && overlay_over_world[1] < 20
                && overlay_over_world[3] == 255,
            "unexpected overlay-over-world pixel: {overlay_over_world:?}"
        );

        #[cfg(feature = "asset-png")]
        {
            let png = captured.to_png_bytes().expect("encode captured frame");
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            let decoded = crate::assets::decode_png(&png).expect("decode captured PNG");
            assert_eq!(decoded.size(), [64, 64]);
            assert_eq!(decoded.rgba(), captured.rgba.as_slice());
        }
    }

    #[cfg(feature = "text")]
    #[test]
    fn headless_app_single_shot_text_capture_renders_more_than_64_unique_glyphs() {
        use crate::text::{HorizontalAlign, TextStyle};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let (mut fonts, font) = crate::text::tests::catalog();
        let style = TextStyle {
            size: 16.0,
            line_align: HorizontalAlign::Start,
        };
        // 68 distinct visible glyphs exceed the real-time per-redraw cap of 64.
        let prefix = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!@#$%&";
        // Distinct glyphs absent from `prefix`, placed on a separate row to verify
        // late glyphs (>64th unique glyph) render on the very first capture.
        let late = "*+=?~^<>[]{}";
        let prefix_layout = fonts.layout(font, prefix, style).expect("prefix layout");
        let late_layout = fonts.layout(font, late, style).expect("late layout");

        let config = PresentationConfig {
            background: Color::rgba(0.0, 0.0, 0.0, 1.0),
            ..PresentationConfig::default()
        };
        let mut app = AppBuilder::new(WindowConfig {
            title: "Headless Text Flush".into(),
            width: 512,
            height: 128,
        })
        .presentation(config)
        .build_headless(move |_, _delta, _input, frame| {
            frame
                .overlay()
                .draw_layout(&prefix_layout, [8.0, 8.0], Color::WHITE)
                .expect("draw prefix layout");
            frame
                .overlay()
                .draw_layout(&late_layout, [8.0, 64.0], Color::WHITE)
                .expect("draw late layout");
        })
        .expect("build headless text app");

        app.step();
        let captured = app
            .capture_frame(&mut renderer)
            .expect("single-shot capture with >64 unique glyphs");

        let mut prefix_lit = 0usize;
        for y in 4..40 {
            for x in 4..500 {
                let px = captured.pixel(x, y).expect("prefix region pixel");
                if px[0] > 80 || px[1] > 80 || px[2] > 80 {
                    prefix_lit += 1;
                }
            }
        }
        let mut late_lit = 0usize;
        for y in 60..100 {
            for x in 4..260 {
                let px = captured.pixel(x, y).expect("late region pixel");
                if px[0] > 80 || px[1] > 80 || px[2] > 80 {
                    late_lit += 1;
                }
            }
        }
        assert!(prefix_lit > 0, "expected prefix glyphs to render");
        assert!(
            late_lit > 0,
            "expected glyphs past the 64-glyph real-time cap to render on the first capture"
        );
    }

    #[test]
    fn headless_renderer_texture_registry_is_idempotent_and_preserves_handles() {
        use crate::TextureFilter;

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let red = [255, 0, 0, 255].repeat(4);
        let green = [0, 255, 0, 255].repeat(4);

        let first = renderer
            .texture_registry()
            .expect("first texture_registry")
            .create_rgba8([2, 2], &red, TextureFilter::Nearest)
            .expect("register first texture");
        let owner_after_first = renderer.texture_owner();
        assert!(owner_after_first.is_some());

        let second = renderer
            .texture_registry()
            .expect("second texture_registry")
            .create_rgba8([2, 2], &green, TextureFilter::Nearest)
            .expect("register second texture");
        assert_eq!(renderer.texture_owner(), owner_after_first);

        let mut app = AppBuilder::new(WindowConfig {
            title: "Idempotent Textures".into(),
            width: 64,
            height: 32,
        })
        .presentation(PresentationConfig::default())
        .build_headless(move |_, _delta, _input, frame| {
            frame
                .overlay()
                .draw_sprite(first, [0.0, 0.0, 32.0, 32.0], Color::WHITE);
            frame
                .overlay()
                .draw_sprite(second, [32.0, 0.0, 32.0, 32.0], Color::WHITE);
        })
        .expect("build headless sprite app");
        app.bind_textures(&renderer);
        app.step();

        let captured = app
            .capture_frame(&mut renderer)
            .expect("capture idempotent sprite frame");
        let left = captured.pixel(16, 16).expect("left sprite pixel");
        let right = captured.pixel(48, 16).expect("right sprite pixel");
        assert!(
            left[0] > 240 && left[1] < 20 && left[2] < 20 && left[3] == 255,
            "first handle should remain valid after second texture_registry call: {left:?}"
        );
        assert!(
            right[1] > 240 && right[0] < 20 && right[2] < 20 && right[3] == 255,
            "second handle should render cleanly: {right:?}"
        );
    }

    #[test]
    fn app_builder_try_with_textures_and_build_headless_with_renderer_work_end_to_end() {
        use crate::{ApplicationError, TextureFilter};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let err = AppBuilder::new(WindowConfig {
            title: "Failing Init".into(),
            width: 32,
            height: 32,
        })
        .presentation(PresentationConfig::default())
        .try_with_textures(|_textures| Err::<(), &str>("custom startup error"))
        .build_headless_with_renderer(&mut renderer, |_, _, _, _| {});
        assert!(matches!(
            err,
            Err(ApplicationError::GraphicsInitialization(msg)) if msg.contains("custom startup error")
        ));

        let blue = [0, 0, 255, 255].repeat(4);
        let mut app = AppBuilder::new(WindowConfig {
            title: "Shared Init".into(),
            width: 32,
            height: 32,
        })
        .presentation(PresentationConfig::default())
        .try_with_textures(move |textures| -> Result<_, Box<dyn std::error::Error>> {
            Ok(textures.create_rgba8([2, 2], &blue, TextureFilter::Nearest)?)
        })
        .build_headless_with_renderer(&mut renderer, |handle, _delta, _input, frame| {
            frame
                .overlay()
                .draw_sprite(*handle, [0.0, 0.0, 32.0, 32.0], Color::WHITE);
        })
        .expect("build headless app with renderer");
        app.step();
        let captured = app
            .capture_frame(&mut renderer)
            .expect("capture shared-init sprite frame");
        let px = captured.pixel(16, 16).expect("center pixel");
        assert!(
            px[2] > 240 && px[0] < 20 && px[1] < 20 && px[3] == 255,
            "expected blue sprite from try_with_textures: {px:?}"
        );
    }

    #[test]
    fn headless_sprite_sheet_regions_and_horizontal_flip_render_expected_quadrants() {
        use crate::{Flipbook, SpriteRegion, SpriteSheet, TextureFilter};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        // 2x2 RGBA atlas:
        // (0,0) red    | (1,0) green
        // (0,1) blue   | (1,1) yellow
        let atlas_rgba: Vec<u8> = vec![
            255, 0, 0, 255, 0, 255, 0, 255, // top row
            0, 0, 255, 255, 255, 255, 0, 255, // bottom row
        ];
        let tex = renderer
            .texture_registry()
            .expect("texture registry")
            .create_rgba8([2, 2], &atlas_rgba, TextureFilter::Nearest)
            .expect("create 2x2 atlas");
        let sheet = SpriteSheet::grid(tex, 2, 2).expect("2x2 sprite sheet");
        let top_row_flipped = SpriteRegion::from_uv(0.0, 0.0, 1.0, 0.5)
            .expect("top row region")
            .flipped(true, false);

        let mut flipbook = Flipbook::from_range(0..4, 10.0, true).expect("flipbook");
        // Advance 2 frames (0.2s) -> frame 2 (bottom-left = blue).
        flipbook.advance(0.2);

        let mut app = AppBuilder::new(WindowConfig {
            title: "SpriteSheet Quadrants".into(),
            width: 128,
            height: 64,
        })
        .presentation(PresentationConfig::default())
        .build_headless(move |_, _delta, _input, frame| {
            let mut overlay = frame.overlay();
            // Draw all 4 quadrants into 4 adjacent 16x16 tiles at y=0:
            // x=[0..16] frame 0 (red), [16..32] frame 1 (green),
            // [32..48] frame 2 (blue), [48..64] frame 3 (yellow).
            for idx in 0..4 {
                let region = sheet.frame(idx).expect("valid frame");
                assert!(overlay.draw_sprite_region(
                    sheet.texture(),
                    region,
                    [(idx * 16) as f32, 0.0, 16.0, 16.0],
                    Color::WHITE,
                ));
            }
            // Draw top row [red | green] horizontally flipped into x=[0..32], y=[32..48]:
            // Left half must now sample green, right half must sample red.
            assert!(overlay.draw_sprite_region(
                sheet.texture(),
                top_row_flipped,
                [0.0, 32.0, 32.0, 16.0],
                Color::WHITE,
            ));
            // Draw active flipbook frame (frame 2 = blue) into x=[64..80], y=[32..48].
            let active = flipbook.current_region(&sheet).expect("active region");
            assert!(overlay.draw_sprite_region_rotated(
                sheet.texture(),
                active,
                [64.0, 32.0, 16.0, 16.0],
                std::f32::consts::FRAC_PI_4,
                Color::WHITE,
            ));
        })
        .expect("build sprite sheet app");
        app.bind_textures(&renderer);
        app.step();

        let captured = app
            .capture_frame(&mut renderer)
            .expect("capture sprite sheet frame");

        let q0 = captured.pixel(8, 8).expect("q0");
        let q1 = captured.pixel(24, 8).expect("q1");
        let q2 = captured.pixel(40, 8).expect("q2");
        let q3 = captured.pixel(56, 8).expect("q3");
        assert!(q0[0] > 240 && q0[1] < 20 && q0[2] < 20, "q0 red: {q0:?}");
        assert!(q1[1] > 240 && q1[0] < 20 && q1[2] < 20, "q1 green: {q1:?}");
        assert!(q2[2] > 240 && q2[0] < 20 && q2[1] < 20, "q2 blue: {q2:?}");
        assert!(
            q3[0] > 240 && q3[1] > 240 && q3[2] < 20,
            "q3 yellow: {q3:?}"
        );

        let flip_left = captured.pixel(8, 40).expect("flip left");
        let flip_right = captured.pixel(24, 40).expect("flip right");
        assert!(
            flip_left[1] > 240 && flip_left[0] < 20 && flip_left[2] < 20,
            "flipped left half should be green: {flip_left:?}"
        );
        assert!(
            flip_right[0] > 240 && flip_right[1] < 20 && flip_right[2] < 20,
            "flipped right half should be red: {flip_right:?}"
        );

        let rot_center = captured.pixel(72, 40).expect("rotated flipbook center");
        assert!(
            rot_center[2] > 240 && rot_center[0] < 20 && rot_center[1] < 20,
            "rotated flipbook frame 2 should be blue at center: {rot_center:?}"
        );
    }

    #[test]
    fn headless_pixel_sprite_strip_and_flipbook_render_both_frames_crisply() {
        use crate::{Flipbook, PixelSprite, SpriteImage, SpriteSheet, TextureFilter};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let red = Color::rgba(1.0, 0.0, 0.0, 1.0);
        let cyan = Color::rgba(0.0, 1.0, 1.0, 1.0);
        let dark = Color::rgba(0.0, 0.0, 0.0, 1.0);
        let palette = [('R', red), ('C', cyan)];

        let f0 = PixelSprite::parse_mirrored_x(&palette, &[".R", "RR"])
            .expect("frame 0")
            .with_outline(dark);
        let f1 = PixelSprite::parse_mirrored_x(&palette, &[".C", "CC"])
            .expect("frame 1")
            .with_outline(dark);
        let strip = SpriteImage::pack_strip(&[f0, f1]).expect("pack 2-frame strip");
        let tex = strip
            .upload(
                &mut renderer.texture_registry().expect("registry"),
                TextureFilter::Nearest,
            )
            .expect("upload strip");
        let sheet = SpriteSheet::grid(tex, 2, 1).expect("2x1 sheet");

        let mut app = AppBuilder::new(WindowConfig {
            title: "PixelSprite Strip".into(),
            width: 64,
            height: 64,
        })
        .update_rate_hz(10)
        .expect("10 Hz")
        .presentation(PresentationConfig {
            background: Color::rgba(0.0, 0.4, 0.0, 1.0),
            ..PresentationConfig::default()
        })
        .with_state(Flipbook::from_range(0..2, 10.0, true).expect("flipbook"))
        .build_headless(move |anim, dt, _input, frame| {
            let region = anim.current_region(&sheet).expect("active frame");
            assert!(frame.overlay().draw_sprite_region(
                sheet.texture(),
                region,
                [0.0, 0.0, 64.0, 64.0],
                Color::WHITE,
            ));
            anim.advance(dt.as_secs_f64());
        })
        .expect("build strip app");
        app.bind_textures(&renderer);

        // Tick 0 draws frame 0 (red center, black outline around perimeter).
        app.step();
        let cap0 = app.capture_frame(&mut renderer).expect("capture frame 0");
        let center0 = cap0.pixel(32, 36).expect("frame 0 center");
        assert!(
            center0[0] > 240 && center0[1] < 20 && center0[2] < 20 && center0[3] == 255,
            "frame 0 center should be red: {center0:?}"
        );
        // Bottom-middle outline row (y = 56..64 is row 3 of 4-row outlined sprite).
        let outline0 = cap0.pixel(32, 60).expect("frame 0 outline");
        assert!(
            outline0[0] < 20 && outline0[1] < 20 && outline0[2] < 20 && outline0[3] == 255,
            "frame 0 bottom outline should be black: {outline0:?}"
        );

        // Tick 1 draws frame 1 (cyan center).
        app.step();
        let cap1 = app.capture_frame(&mut renderer).expect("capture frame 1");
        let center1 = cap1.pixel(32, 36).expect("frame 1 center");
        assert!(
            center1[0] < 20 && center1[1] > 240 && center1[2] > 240 && center1[3] == 255,
            "frame 1 center should be cyan: {center1:?}"
        );
    }

    #[test]
    fn headless_particle_burst_renders_visible_pixels_then_clears_after_expiry() {
        use crate::{ParticleBurstConfig, ParticleSystem2d};

        let mut renderer = match HeadlessRenderer::new() {
            Ok(renderer) => renderer,
            Err(CaptureError::AdapterUnavailable(_)) => return,
            Err(err) => panic!("unexpected headless renderer error: {err}"),
        };

        let mut system = ParticleSystem2d::new(64, 123);
        let cfg = ParticleBurstConfig {
            count: 24,
            speed_min: 10.0,
            speed_max: 35.0,
            lifetime_min: 0.15,
            lifetime_max: 0.25,
            size_start: 8.0,
            size_end: 4.0,
            color_start: Color::rgba(1.0, 0.9, 0.1, 1.0),
            color_end: Color::rgba(1.0, 0.2, 0.0, 0.0),
            ..ParticleBurstConfig::explosion()
        };
        system.emit_burst([0.0, 0.0], &cfg);

        let mut app = AppBuilder::new(WindowConfig {
            title: "Particle Burst".into(),
            width: 64,
            height: 64,
        })
        .update_rate_hz(60)
        .expect("60 Hz")
        .presentation(PresentationConfig {
            background: Color::rgba(0.0, 0.0, 0.0, 1.0),
            ..PresentationConfig::default()
        })
        .with_state(system)
        .build_headless(|particles, dt, _input, frame| {
            particles.update(dt.as_secs_f64());
            let mut world = frame.world();
            particles.draw(&mut world);
        })
        .expect("build particle app");

        // After 3 ticks (~0.05s), bright yellow/orange particles must be visible.
        app.step_ticks(3);
        assert!(app.state().active_count() > 0);
        let mid = app.capture_frame(&mut renderer).expect("capture mid-burst");
        let lit_mid = mid
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 100)
            .count();
        assert!(lit_mid > 0, "expected visible particle pixels mid-burst");

        // After 30 more ticks (~0.55s total), all particles expire and screen returns to black.
        app.step_ticks(30);
        assert_eq!(app.state().active_count(), 0);
        let end = app
            .capture_frame(&mut renderer)
            .expect("capture post-expiry");
        let lit_end = end
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 10 || px[1] > 10 || px[2] > 10)
            .count();
        assert_eq!(
            lit_end, 0,
            "expected black background after particle expiry"
        );
    }
}
