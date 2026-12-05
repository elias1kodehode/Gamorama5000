//! Opt-in native evidence. Output is bounded by the validation run duration.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gamorama5000_engine::physics::Force2d;
use gamorama5000_engine::physics::runtime::UpdateTimings;
use gamorama5000_engine::profiling::{
    ProfileControl, ProfileEvent, run_profiled_presented_with_redraw,
};
use gamorama5000_engine::{ApplicationError, DrawObservation};

use super::*;

impl Lab {
    pub(super) fn inject_validation(&mut self, input: &InputState, frame: &PresentationFrame) {
        if self.options.mode != RunMode::Validate {
            return;
        }
        if input.is_key_pressed(Key::F7)
            && self.view.raster != Raster::Direct
            && frame
                .world_render_report()
                .is_some_and(|r| matches!(r.mode(), WorldRenderMode::Fixed(_)))
        {
            self.view.visibility = if self.view.visibility == FIT {
                Visibility2d::LegacyLogical
            } else {
                FIT
            };
        }
        if input.is_key_pressed(Key::F9) {
            let invalid = FixedWorldTarget::new(
                [400, 300],
                CompositeSampling::Linear,
                CompositePlacement::IntegerFit,
                arena(),
            );
            println!(
                "typed|{}|{:?}",
                self.diagnostics.updates,
                invalid.unwrap_err()
            );
        }
        if input.is_key_pressed(Key::F8)
            && self.scene.failure.is_none()
            && let Some(actor) = self
                .scene
                .selected_actor()
                .or_else(|| self.scene.actors.get(4).copied())
        {
            let current = self.scene.runtime.physics().completed_ticks();
            self.scene
                .runtime
                .inputs()
                .set_force(
                    actor.id,
                    Force2d {
                        linear: [1_000_000.0, 0.0],
                        torque: 0.0,
                    },
                )
                .unwrap();
            println!("injected|{}|{current}", self.diagnostics.updates);
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    tick: u64,
    completed: u8,
    bodies: usize,
    live: usize,
    history_bytes: usize,
    binding_bytes: usize,
    timing: UpdateTimings,
}

fn observe_update(lab: &Lab, input: &InputState, frame: &PresentationFrame) {
    let d = &lab.diagnostics;
    let history = lab.scene.runtime.pose_history_stats();
    let active = lab.scene.selected_actor().map(|actor| {
        let body = lab.scene.runtime.physics().body(actor.id).unwrap();
        let pose = lab
            .scene
            .runtime
            .presentation_sampler(lab.view.poses)
            .pose(actor.entity)
            .unwrap();
        [
            body.pose.position[0],
            body.pose.position[1],
            body.pose.angle,
            pose.position()[0],
            pose.position()[1],
            pose.angle(),
        ]
    });
    let actual = active.map_or_else(|| "none".to_owned(), |p| format!("{p:?}"));
    let report = frame.world_render_report();
    let published = frame.last_presented();
    let snapshot = published.map_or(0, |p| p.identity.frame_id.0);
    let geometry = published.map_or([0.0; 4], |p| {
        let [x, y] = p.mapping.content().min().0;
        let [w, h] = p.mapping.content().size();
        [x, y, w, h]
    });
    let [cx, cy] = lab.center();
    let cursor = frame
        .pointer()
        .map_or_else(|| "none".to_owned(), |p| format!("{:?}", p.physical().0));
    println!(
        "lab|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{snapshot}|{geometry:?}|{:?}|{cx}|{cy}|{}|{actual}|{}|{}|{}|{}|{:?}|{cursor}",
        d.updates,
        lab.scene.runtime.physics().completed_ticks(),
        d.completed,
        lab.modal,
        lab.scene.runtime.is_paused(),
        lab.slow,
        input.is_focused(),
        lab.view.raster,
        lab.view.poses,
        lab.view.placement,
        lab.view.view_name(),
        lab.scene.dynamic_count(),
        lab.scene.failure.is_some(),
        d.resets,
        d.activations,
        d.world_presses,
        d.ui_consumed_presses,
        d.dropped,
        history.remainder,
        history.reseeds,
        report.map(|r| r.outcome()),
        lab.view.zoom,
        history.live_rows,
        history.reserved_payload_bytes,
        report.map_or(0, |r| r.attachments().active_bytes),
        lab.scene.collision_begins,
        lab.view.filter,
    );
    let stats = report.map_or_else(Default::default, |r| r.attachments());
    let generation = published.map_or(0, |p| p.identity.metrics_generation.0);
    let rectangle = published.map_or([0; 4], |p| {
        let panel = p.mapping.panel();
        [
            panel.origin[0],
            panel.origin[1],
            panel.size[0],
            panel.size[1],
        ]
    });
    let (size, dpi) = frame
        .metrics()
        .map_or(([0; 2], 0.0), |m| (m.physical_size(), m.scale_factor()));
    println!(
        "panel|{}|{}|{snapshot}|{generation}|{size:?}|{dpi}|{rectangle:?}|{}|{}|{}|{}|{}",
        d.updates,
        lab.view.separate,
        stats.active_bytes,
        stats.retired_bytes,
        stats.peak_reserved_bytes,
        stats.allocations,
        stats.reuses
    );
    for event in frame.pointer_button_events() {
        let id = event.presentation().map_or(0, |p| p.identity.frame_id.0);
        println!(
            "panel_pointer|{}|{}|{id}|{}|{:?}",
            d.updates,
            event.pressed,
            event.metrics_generation.0,
            event.pick()
        );
        if let Some(pos) = event.position() {
            println!(
                "pointer|{}|{}|{:?}|{:?}",
                d.updates,
                event.pressed,
                pos.physical().0,
                event.pick()
            );
        } else {
            println!(
                "pointer|{}|{}|none|{:?}",
                d.updates,
                event.pressed,
                event.pick()
            );
        }
    }
}

fn observe_draw(
    lab: &Lab,
    obs: DrawObservation,
    frame: &PresentationDraw2d<'_>,
    error: Option<WorldRenderSettingsError>,
) {
    let sample = lab.scene.runtime.presentation_sampler(lab.view.poses);
    let platform = sample.pose(lab.scene.actors[3].entity).unwrap().position()[0];
    let snapshot = frame.last_presented().map_or(0, |p| p.identity.frame_id.0);
    let tick = lab.scene.runtime.physics().completed_ticks();
    let alpha = sample.alpha().unwrap_or(-1.0);
    let s = frame.metrics().map_or([0; 2], |m| m.physical_size());
    println!(
        "draw|{}|{tick}|{alpha}|{platform}|{snapshot}|{:?}|{s:?}|{error:?}",
        obs.update_id, lab.view.raster
    );
}

pub(super) fn run(
    window: WindowConfig,
    presentation: PresentationConfig,
    rate: RedrawRate,
    options: Options,
    scene: Scene,
) -> Result<(), ApplicationError> {
    let started = Rc::new(Cell::new(Instant::now()));
    let update_clock = started.clone();
    let stamp = Rc::new(Cell::new(None::<Sample>));
    let update_stamp = stamp.clone();
    let validate = options.mode == RunMode::Validate;
    let limit = Duration::from_secs(if validate { 100 } else { 7 });
    let mut seen_failure = false;
    run_profiled_presented_with_redraw(
        window,
        presentation,
        rate,
        move |registry| Lab::new(options, scene, registry),
        move |lab, delta, input, frame| {
            if update_clock.get().elapsed() > limit
                || (input.is_key_pressed(Key::Escape) && !lab.modal)
            {
                return ProfileControl::Exit;
            }
            lab.scene.timings = None;
            lab.update(delta, input, frame);
            let history = lab.scene.runtime.pose_history_stats();
            update_stamp.set(Some(Sample {
                tick: lab.scene.runtime.physics().completed_ticks(),
                completed: lab.diagnostics.completed,
                bodies: lab.scene.dynamic_count(),
                live: history.live_rows,
                history_bytes: history.reserved_payload_bytes,
                binding_bytes: lab.scene.runtime.binding_storage().reserved_payload_bytes,
                timing: lab.scene.timings.unwrap_or_default(),
            }));
            if validate {
                observe_update(lab, input, frame);
                if !seen_failure && let Some(error) = &lab.scene.failure {
                    println!("failure|{}|{error:?}", lab.diagnostics.updates);
                }
                seen_failure = lab.scene.failure.is_some();
            }
            ProfileControl::Continue
        },
        move |lab, obs, frame| {
            let error = lab.draw(frame).err();
            if validate {
                observe_draw(lab, obs, frame, error);
            }
        },
        move |event| match event {
            ProfileEvent::Started(s) => {
                started.set(s.at);
                println!(
                    "start|{}|{}|{}|{}|{:?}|{:?}|{}|{:?}|{}",
                    options.hz,
                    options.population,
                    s.adapter,
                    s.backend,
                    s.logical,
                    s.physical,
                    s.scale_factor,
                    s.present_mode,
                    s.textures_created
                );
            }
            ProfileEvent::Update(s) if !validate => {
                if let Some(a) = stamp.get() {
                    println!(
                        "update|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                        s.at.duration_since(started.get()).as_nanos(),
                        s.callback.as_nanos(),
                        a.tick,
                        a.completed,
                        a.bodies,
                        a.live,
                        a.history_bytes,
                        a.binding_bytes,
                        a.timing.physics.as_nanos(),
                        a.timing.pose_history.as_nanos(),
                        a.timing.total.as_nanos()
                    );
                }
            }
            ProfileEvent::Render(s) => {
                println!(
                    "render|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    s.at.duration_since(started.get()).as_nanos(),
                    s.presented,
                    s.draw_callback.as_nanos(),
                    s.world_preparation.as_nanos(),
                    s.geometry.as_nanos(),
                    s.text.raster.as_nanos(),
                    s.encoding.as_nanos(),
                    s.present.as_nanos(),
                    s.total.as_nanos(),
                    s.commands,
                    s.world_batches,
                    s.overlay_batches,
                    s.draw_calls,
                    s.composite_draws,
                    s.world_attachment_bytes,
                    s.text.atlas_pages,
                    s.text.cache_entries,
                    s.texture_uploads_total,
                    s.buffer_capacity,
                    s.world_resources.as_nanos(),
                    s.text.queue_coverage_bytes
                );
            }
            ProfileEvent::Interrupted => println!("interrupted"),
            _ => {}
        },
    )
}
