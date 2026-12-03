use super::*;
use gamorama5000_engine::profiling::{
    ProfileControl, ProfileEvent, run_profiled_presented_with_textures,
};
use std::{cell::Cell, rc::Rc, time::Instant};

const WARM: usize = 16;
const SAMPLES: usize = 48;
const PHASE: usize = WARM + SAMPLES;
const MODES: [Mode; 5] = [
    Mode::DIRECT,
    Mode::fixed([800, 600], CompositeSampling::Nearest),
    Mode::fixed([400, 300], CompositeSampling::Nearest),
    Mode::fixed([400, 300], CompositeSampling::Linear),
    Mode::fixed([200, 150], CompositeSampling::Nearest),
];

pub(super) fn run(
    config: WindowConfig,
    settings: PresentationConfig,
) -> Result<(), ApplicationError> {
    let demo = Demo::new(false);
    let origin = Instant::now();
    let mut tick = 0;
    let stamp = Rc::new(Cell::new((0usize, 0u64)));
    let update = Rc::clone(&stamp);
    println!(
        "sample,tick,phase,mode,extra,ms,world_ns,prepare_ns,resources_ns,encode_ns,submit_ns,total_ns,world_vertices,overlay_vertices,world_batches,overlay_batches,passes,composites,target_bytes,allocations,requested,hits,rasters,coverage_bytes"
    );
    run_profiled_presented_with_textures(
        config,
        settings,
        checker,
        move |texture, _, _, frame| {
            let phase = tick / PHASE;
            if phase >= 10 {
                return ProfileControl::Exit;
            }
            let mode = MODES[phase % MODES.len()];
            frame.set_world_rendering(mode.selection()).unwrap();
            demo.draw_world(frame, *texture, if phase < 5 { 0 } else { 3200 });
            demo.draw_hud(frame, false);
            let allocations = frame
                .world_render_report()
                .map_or(0, |r| r.attachments().allocations);
            update.set((tick, allocations));
            tick += 1;
            ProfileControl::Continue
        },
        move |event| match event {
            ProfileEvent::Started(window) => println!("window,{window:?}"),
            ProfileEvent::Render(r) if r.presented => {
                let (tick, alloc) = stamp.get();
                let phase = tick / PHASE;
                let extra = if phase < 5 { 0 } else { 3200 };
                let t = r.text;
                println!(
                    "sample,{tick},{phase},{},{extra},{:.6},{},{},{},{},{},{},{},{},{},{},{},{},{},{alloc},{},{},{},{}",
                    phase % MODES.len(),
                    r.at.duration_since(origin).as_secs_f64() * 1000.0,
                    r.world_preparation.as_nanos(),
                    r.geometry.as_nanos(),
                    r.world_resources.as_nanos(),
                    r.encoding.as_nanos(),
                    r.submit.as_nanos(),
                    r.total.as_nanos(),
                    r.world_vertices,
                    r.overlay_vertices,
                    r.world_batches,
                    r.overlay_batches,
                    r.render_passes,
                    r.composite_draws,
                    r.world_attachment_bytes,
                    t.requested,
                    t.cache_hits,
                    t.raster_attempts,
                    t.queue_coverage_bytes
                );
            }
            _ => {}
        },
    )
}
