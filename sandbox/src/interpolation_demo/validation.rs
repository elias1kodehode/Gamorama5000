use gamorama5000_engine::profiling::{
    ProfileControl, ProfileEvent, run_profiled_presented_with_redraw,
};

use super::*;

pub(super) fn run(
    window: WindowConfig,
    presentation: PresentationConfig,
) -> Result<(), ApplicationError> {
    let started = Instant::now();
    let mut hud = Hud::new();
    let mut updates = 0;
    run_profiled_presented_with_redraw(
        window,
        presentation,
        RedrawRate::new(REQUEST_CEILING).unwrap(),
        |_| Ok(Demo::new(true)),
        move |demo, elapsed, input, frame| {
            if input.is_key_pressed(Key::Escape) || started.elapsed() > Duration::from_secs(40) {
                return ProfileControl::Exit;
            }
            demo.update(elapsed, input, frame);
            updates += 1;
            println!(
                "update,{updates},{},{},{},{},{},{},{},{},{},{},{},{}",
                demo.elapsed.as_nanos(),
                demo.admitted.as_nanos(),
                demo.ticks_this_update,
                demo.runtime.physics().completed_ticks(),
                demo.runtime.pose_history_stats().remainder,
                demo.runtime.is_paused(),
                demo.slow,
                demo.reset_count,
                demo.reset_reason,
                demo.collision_begins,
                demo.clicks,
                demo.extra.is_some(),
            );
            ProfileControl::Continue
        },
        move |demo, obs, frame| {
            let displayed = hud.draw(demo, obs, frame);
            let alpha = displayed.alpha.unwrap_or(-1.0);
            let [width, height] = frame.metrics().map_or([0; 2], |m| m.physical_size());
            let (presented, published_camera) = frame.last_presented().map_or((0, 0.0), |shown| {
                (
                    shown.identity.frame_id.0,
                    shown
                        .mapping
                        .camera()
                        .screen_to_world([400.0, 300.0], (800.0, 600.0))
                        .unwrap()[0],
                )
            });
            let report_issue = frame.world_render_report().and_then(|report| {
                use gamorama5000_engine::presentation::WorldRenderOutcome;
                match report.outcome() {
                    WorldRenderOutcome::Skipped(issue) => Some(issue),
                    _ => None,
                }
            });
            println!(
                "draw,{},{},{},{:?},{:?},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{report_issue:?}",
                obs.started_at.duration_since(started).as_nanos(),
                obs.update_id,
                obs.update_observed_at.duration_since(started).as_nanos(),
                demo.mode,
                demo.raster,
                width,
                height,
                alpha,
                demo.previous.position[0],
                demo.previous.position[1],
                demo.previous.angle,
                displayed.current.position[0],
                displayed.current.position[1],
                displayed.current.angle,
                displayed.position[0],
                displayed.position[1],
                displayed.angle,
                displayed.camera_x,
                presented,
                published_camera,
            );
        },
        move |event| match event {
            ProfileEvent::Started(sample) => println!(
                "start,{HZ},{REQUEST_CEILING},{},{},{},{}",
                sample.adapter,
                sample.backend,
                sample.present_mode.as_deref().unwrap_or("unknown"),
                sample.scale_factor,
            ),
            ProfileEvent::Render(sample) => println!(
                "render,{},{},{},{},{}",
                sample.at.duration_since(started).as_nanos(),
                sample.presented,
                sample.composite_draws,
                sample.draw_callback.as_nanos(),
                sample.total.as_nanos(),
            ),
            _ => {}
        },
    )
}
