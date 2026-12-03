//! Opt-in CPU timings and counters for the existing draw and presentation paths.
//!
//! GPU-related durations measure CPU calls, including any time spent waiting
//! inside those calls. They do not measure execution on the GPU.

use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::drawing::{Draw2d, Vertex};
use crate::rendering::VertexBytes;

pub use crate::application::{
    run_profiled, run_profiled_presented_with_redraw, run_profiled_presented_with_textures,
    run_profiled_with_textures,
};

/// The engine package version used by this build.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Controls whether the profiled application should keep updating.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileControl {
    Continue,
    Exit,
}

/// Measurements emitted from the application thread.
#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "Inline samples avoid a heap allocation per redraw"
)]
pub enum ProfileEvent {
    Started(WindowSample),
    Update(UpdateSample),
    Render(RenderSample),
    /// A native size, scale, or visibility change interrupted the run.
    Interrupted,
}

/// Window and renderer metadata from startup.
#[derive(Debug)]
pub struct WindowSample {
    pub at: Instant,
    pub logical: (f32, f32),
    pub physical: (u32, u32),
    pub scale_factor: f64,
    pub adapter: String,
    pub backend: String,
    pub device_type: String,
    pub present_mode: Option<String>,
    pub textures_created: u64,
    pub texture_uploads: u64,
}

/// One completed application update. `at` is the callback completion time.
#[derive(Clone, Copy, Debug)]
pub struct UpdateSample {
    pub at: Instant,
    pub callback: Duration,
    pub commands: usize,
    pub drawable: bool,
}

/// One native redraw attempt. `at` is the attempt's completion time.
///
/// A zero stage duration can mean the stage did not run. `presented` indicates
/// that the submit and present calls returned without a reported error.
#[derive(Clone, Copy, Debug)]
pub struct RenderSample {
    pub at: Instant,
    /// Time spent building fresh commands in the opt-in draw callback.
    pub draw_callback: Duration,
    pub geometry: Duration,
    pub world_preparation: Duration,
    pub world_resources: Duration,
    pub serialization: Duration,
    pub buffer_growth: Duration,
    pub write_buffer: Duration,
    pub acquisition: Duration,
    pub encoding: Duration,
    pub submit: Duration,
    pub present: Duration,
    pub total: Duration,
    pub commands: usize,
    pub vertices: u64,
    pub uploaded_bytes: u64,
    pub sprite_commands: usize,
    pub sprite_vertices: u64,
    pub sprite_vertex_bytes: u64,
    pub texture_binds: u32,
    /// Cumulative successful immutable texture uploads, including startup.
    pub texture_uploads_total: u64,
    pub buffer_capacity: u64,
    pub reallocations: u32,
    pub draw_calls: u32,
    pub render_passes: u32,
    pub composite_draws: u32,
    pub world_vertices: u64,
    pub overlay_vertices: u64,
    pub world_batches: u32,
    pub overlay_batches: u32,
    pub world_attachment_bytes: u64,
    pub presented: bool,
    pub skipped: bool,
    pub recoverable_failures: u32,
    #[cfg(feature = "text")]
    pub text: TextRenderSample,
}

impl RenderSample {
    /// Constructs an empty sample at the supplied completion timestamp.
    pub fn new(at: Instant) -> Self {
        Self {
            at,
            draw_callback: Duration::ZERO,
            geometry: Duration::ZERO,
            world_preparation: Duration::ZERO,
            world_resources: Duration::ZERO,
            serialization: Duration::ZERO,
            buffer_growth: Duration::ZERO,
            write_buffer: Duration::ZERO,
            acquisition: Duration::ZERO,
            encoding: Duration::ZERO,
            submit: Duration::ZERO,
            present: Duration::ZERO,
            total: Duration::ZERO,
            commands: 0,
            vertices: 0,
            uploaded_bytes: 0,
            sprite_commands: 0,
            sprite_vertices: 0,
            sprite_vertex_bytes: 0,
            texture_binds: 0,
            texture_uploads_total: 0,
            buffer_capacity: 0,
            reallocations: 0,
            draw_calls: 0,
            render_passes: 0,
            composite_draws: 0,
            world_vertices: 0,
            overlay_vertices: 0,
            world_batches: 0,
            overlay_batches: 0,
            world_attachment_bytes: 0,
            presented: false,
            skipped: false,
            recoverable_failures: 0,
            #[cfg(feature = "text")]
            text: TextRenderSample::default(),
        }
    }
}

/// Text counters for one prepared redraw. Page, occupancy and entry counts
/// describe renderer lifetime state. Durations measure CPU work.
#[cfg(feature = "text")]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextRenderSample {
    pub requested: u32,
    pub cache_hits: u32,
    pub cache_misses: u32,
    pub raster_attempts: u32,
    pub new_residents: u32,
    pub empty: u32,
    pub deferred: u32,
    pub rejected: u32,
    pub fallback: u32,
    pub missing: u32,
    pub raster_failures: u32,
    pub atlas_pages: usize,
    pub cache_entries: usize,
    pub padded_occupied_area: usize,
    pub accepted_coverage_bytes: usize,
    /// Bytes passed to successful dirty texture writes, including guards.
    pub queue_coverage_bytes: usize,
    pub queue_writes: u32,
    pub pages_created: u32,
    pub vertices: u32,
    pub batches: u32,
    pub raster: Duration,
    pub upload: Duration,
    pub geometry: Duration,
}

/// Measurements for one pass through the CPU-only drawing path.
#[derive(Clone, Copy, Debug)]
pub struct CpuSample {
    pub callback: Duration,
    pub geometry: Duration,
    pub serialization: Duration,
    pub commands: usize,
    pub vertices: usize,
    pub serialized_bytes: usize,
}

/// Reuses the production drawing and serialization code without a window or GPU.
pub struct CpuProfiler {
    viewport: (f32, f32),
    drawing: Draw2d,
    vertices: Vec<Vertex>,
    bytes: VertexBytes,
}

impl CpuProfiler {
    /// Creates a harness for the specified logical viewport.
    pub fn new(viewport: (f32, f32)) -> Self {
        Self {
            viewport,
            drawing: Draw2d::default(),
            vertices: Vec::new(),
            bytes: VertexBytes::default(),
        }
    }

    /// Measures one command submission, expansion, and encoding pass.
    pub fn sample(&mut self, submit: impl FnOnce(&mut Draw2d)) -> CpuSample {
        self.drawing.begin_frame(self.viewport);
        let now = Instant::now();
        submit(black_box(&mut self.drawing));
        let callback = now.elapsed();

        let now = Instant::now();
        self.drawing
            .generate_vertices(self.viewport, &mut self.vertices);
        let geometry = now.elapsed();

        let now = Instant::now();
        self.bytes.encode(&self.vertices);
        let serialization = now.elapsed();
        black_box(self.bytes.as_slice());

        CpuSample {
            callback,
            geometry,
            serialization,
            commands: self.drawing.command_count(),
            vertices: self.vertices.len(),
            serialized_bytes: self.bytes.as_slice().len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CpuProfiler;
    use crate::Color;

    #[test]
    fn uses_real_geometry_and_byte_counts_and_clears_between_samples() {
        let mut cpu = CpuProfiler::new((1280.0, 720.0));
        let sample = cpu.sample(|draw| {
            draw.fill_rectangle(0.0, 0.0, 30.0, 25.0, Color::rgba(1.0, 0.0, 0.0, 1.0));
            draw.draw_line(
                [1.0, 2.0],
                [10.0, 7.0],
                1.0,
                Color::rgba(0.0, 1.0, 0.0, 0.5),
            );
        });
        assert_eq!(
            (sample.commands, sample.vertices, sample.serialized_bytes),
            (2, 12, 288)
        );
        let empty = cpu.sample(|_| {});
        assert_eq!(
            (empty.commands, empty.vertices, empty.serialized_bytes),
            (0, 0, 0)
        );
    }
}
