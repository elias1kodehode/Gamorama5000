use gamorama5000_engine::physics::Force2d;
use gamorama5000_engine::profiling::{
    ProfileControl, ProfileEvent, run_profiled_presented_with_redraw,
};

use super::*;

pub(super) fn run(
    window: WindowConfig,
    presentation: PresentationConfig,
    mode: ValidationMode,
) -> Result<(), ApplicationError> {
    let started = Instant::now();
    let mut hud = Hud::new();
    let mut updates = 0_u64;
    let mut last = None;
    let mut draws = 0_u64;
    let mut renders = 0_u64;
    let lifecycle = matches!(mode, ValidationMode::Lifecycle);
    let config = if lifecycle {
        SceneConfig {
            restitution: 0.9,
            ..SceneConfig::default()
        }
    } else {
        SceneConfig::default()
    };
    let time_limit = Duration::from_secs(if lifecycle { 220 } else { 40 });
    run_profiled_presented_with_redraw(
        window,
        presentation,
        RedrawRate::new(REQUEST_CEILING).unwrap(),
        |_| Ok(Demo::new(config, !lifecycle)),
        move |demo, elapsed, input, frame| {
            if input.is_key_pressed(Key::Escape) || started.elapsed() > time_limit {
                return ProfileControl::Exit;
            }
            if lifecycle
                && input.is_key_pressed(Key::F8)
                && demo.failure.is_none()
                && let Some(shape) = demo.scene.rectangles.iter().flatten().next()
            {
                demo.scene
                    .runtime
                    .inputs()
                    .set_force(
                        shape.body,
                        Force2d {
                            linear: [1_000_000.0, 0.0],
                            torque: 0.0,
                        },
                    )
                    .unwrap();
                println!(
                    "injected,{},{}",
                    updates + 1,
                    demo.scene.runtime.physics().completed_ticks()
                );
            }
            demo.update(elapsed, input, frame);
            updates += 1;
            let runtime = &demo.scene.runtime;
            if lifecycle {
                let boxes = demo.scene.rectangles.iter().flatten().count();
                let observed = (
                    boxes,
                    demo.escaped,
                    demo.scene.extra_present(),
                    demo.scene_resets,
                    demo.simulation_status(),
                    input.is_focused(),
                    demo.raster,
                    demo.mode,
                    demo.follow,
                    demo.reset_reason,
                );
                if last != Some(observed) || updates.is_multiple_of(30) {
                    println!(
                        "life,{updates},{},{},{},{boxes},{},{},{},{},{},{:?},{:?},{},{},{},{}",
                        runtime.physics().completed_ticks(),
                        demo.admitted.as_nanos(),
                        demo.ticks_this_update,
                        demo.escaped,
                        demo.scene.extra_present(),
                        demo.scene_resets,
                        demo.simulation_status(),
                        input.is_focused(),
                        demo.raster,
                        demo.mode,
                        demo.follow,
                        runtime.pose_history_stats().remainder,
                        demo.reset_reason,
                        demo.collision_begins,
                    );
                }
                if last.is_none_or(|row| row.4 != observed.4)
                    && let Some(error) = &demo.failure
                {
                    println!("latched,{updates},{error:?}");
                }
                last = Some(observed);
                return ProfileControl::Continue;
            }
            println!(
                "update,{updates},{},{},{},{},{},{},{},{},{},{},{},{}",
                demo.elapsed.as_nanos(),
                demo.admitted.as_nanos(),
                demo.ticks_this_update,
                runtime.physics().completed_ticks(),
                runtime.pose_history_stats().remainder,
                runtime.is_paused(),
                demo.slow,
                demo.reset_count,
                demo.reset_reason,
                demo.collision_begins,
                demo.clicks,
                demo.scene.extra_present(),
            );
            ProfileControl::Continue
        },
        move |demo, obs, frame| {
            let displayed = hud.draw(demo, obs, frame);
            if lifecycle {
                draws += 1;
                if !draws.is_multiple_of(120) {
                    return;
                }
            }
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
                "start,{},{REQUEST_CEILING},{},{},{},{}",
                config.hz,
                sample.adapter,
                sample.backend,
                sample.present_mode.as_deref().unwrap_or("unknown"),
                sample.scale_factor,
            ),
            ProfileEvent::Render(sample) => {
                if lifecycle {
                    if sample.presented {
                        renders += 1;
                        if renders.is_multiple_of(60) {
                            println!(
                                "present,{renders},{},{}",
                                sample.at.duration_since(started).as_nanos(),
                                sample.composite_draws
                            );
                        }
                    }
                } else {
                    println!(
                        "render,{},{},{},{},{}",
                        sample.at.duration_since(started).as_nanos(),
                        sample.presented,
                        sample.composite_draws,
                        sample.draw_callback.as_nanos(),
                        sample.total.as_nanos(),
                    );
                }
            }
            _ => {}
        },
    )
}
