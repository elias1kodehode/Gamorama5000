use super::*;
use crate::viewport::{PhysicalPoint, Pick2d};
use crate::{
    Camera2d, MouseButton,
    presentation::{PresentationConfig, PresentationFrame},
};

const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};

fn frame() -> PresentationFrame {
    PresentationFrame::new(PresentationConfig {
        visibility: FIT,
        camera: Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap(),
        ..Default::default()
    })
}

fn target(size: [u32; 2], placement: CompositePlacement) -> WorldRenderMode {
    WorldRenderMode::Fixed(
        FixedWorldTarget::new(size, CompositeSampling::Nearest, placement, Color::WHITE).unwrap(),
    )
}

#[test]
fn settings_reject_invalid_dimensions_clear_and_policy_atomically() {
    use WorldRenderSettingsError as Error;
    let make =
        |size, sampling, placement, clear| FixedWorldTarget::new(size, sampling, placement, clear);
    for size in [[0, 400], [400, 0], [4097, 4096], [u32::MAX; 2]] {
        assert_eq!(
            make(
                size,
                CompositeSampling::Nearest,
                CompositePlacement::IntegerFit,
                Color::WHITE
            ),
            Err(Error::TargetDimensions)
        );
    }
    assert_eq!(
        make(
            [400, 300],
            CompositeSampling::Linear,
            CompositePlacement::IntegerFit,
            Color::WHITE
        ),
        Err(Error::IntegerNeedsNearest)
    );
    assert_eq!(
        make(
            [400, 300],
            CompositeSampling::Linear,
            CompositePlacement::ContinuousFit,
            Color::rgba(1.0, 1.0, 1.0, 0.5)
        ),
        Err(Error::TransparentClear)
    );
    let mut frame = frame();
    let supported = target([400, 300], CompositePlacement::ContinuousFit);
    assert!(frame.set_world_rendering(supported).is_ok());
    assert_eq!(
        frame.set_world_rendering(target([400, 301], CompositePlacement::ContinuousFit)),
        Err(Error::IncompatibleAspect)
    );
    assert_eq!(frame.world_rendering(), supported);
    for policy in [
        Visibility2d::LegacyLogical,
        Visibility2d::FixedHeight { height: 600.0 },
    ] {
        frame.set_view(policy, Camera2d::new([0.0; 2], 0.0, 1.0).unwrap());
        assert_eq!(
            frame.set_world_rendering(supported),
            Err(Error::IncompatibleVisibility)
        );
    }
}

#[test]
fn continuous_fit_matches_direct_mapping_and_uses_internal_world_raster() {
    let mut frame = frame();
    frame.begin_frame(None);
    frame.observe([1281, 720], 1.25, true);
    frame.set_view(FIT, Camera2d::new([210.0, -34.0], 0.7, 1.4).unwrap());
    let direct = frame.prepare().unwrap();
    frame
        .set_world_rendering(target([400, 300], CompositePlacement::ContinuousFit))
        .unwrap();
    let fixed = frame.prepare().unwrap();
    assert_eq!(fixed.mapping, direct.mapping);
    assert_eq!(fixed.viewport.origin, [160.5, 0.0]);
    assert_eq!(
        fixed.viewport.scissor,
        PhysicalRect {
            origin: [160, 0],
            size: [960, 720]
        }
    );
    assert_eq!(fixed.world_viewport.origin, [0.0, 0.0]);
    assert_eq!(fixed.world_viewport.size, [400.0, 300.0]);
    assert_eq!(fixed.world_viewport.scissor.size, [400, 300]);
    let pixel = PhysicalPoint([198.3, 180.1]);
    assert_eq!(direct.mapping.pick(pixel), fixed.mapping.pick(pixel));
    assert_eq!(
        fixed.mapping.pick(PhysicalPoint([160.49, 10.0])),
        Pick2d::Bar
    );
    assert_eq!(fixed.mapping.metrics().logical_size(), [1024.8, 576.0]);
}

#[test]
fn fresh_draws_publish_only_the_rendered_sampled_camera() {
    use crate::physics::runtime::{PhysicsRuntime2d, PoseSampling2d, PresentationScale2d};
    use crate::physics::{BodyDesc2d, BodyMode2d, Pose2d, StepConfig2d, Velocity2d};
    use std::time::Duration;

    let mut runtime =
        PhysicsRuntime2d::new(StepConfig2d::default(), PresentationScale2d::default(), 4).unwrap();
    let (entity, _) = runtime
        .spawn_bound(
            BodyDesc2d {
                pose: Pose2d::default(),
                mode: BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [60.0, 0.0],
                        angular: 0.0,
                    },
                },
            },
            None,
        )
        .unwrap();
    runtime.set_pose_history_enabled(true).unwrap();
    runtime
        .update(Duration::from_millis(25), false, |_| Ok(()))
        .unwrap();
    let pose = |r: &PhysicsRuntime2d| {
        r.presentation_sampler(PoseSampling2d::Interpolated)
            .pose(entity)
            .unwrap()
    };
    let logical_pose = pose(&runtime);
    let camera_for = |p: crate::physics::runtime::PresentationPose2d| {
        Camera2d::new(p.position(), p.angle(), 1.0).unwrap()
    };
    let camera = camera_for(logical_pose);
    let mut frame = frame();
    frame.observe([399, 300], 1.0, true);
    frame.begin_update();
    let mut shown = None;
    for mode in [
        WorldRenderMode::Direct,
        target([400, 300], CompositePlacement::ContinuousFit),
    ] {
        let mut draw = frame.start_redraw(None);
        assert_eq!(draw.last_presented(), shown);
        draw.set_view(FIT, camera);
        draw.set_world_rendering(mode).unwrap();
        draw.world().set_transform(logical_pose.transform());
        draw.overlay()
            .fill_rectangle(10.0, 12.0, 15.0, 15.0, Color::WHITE);
        let ready = frame.prepare().unwrap();
        assert_eq!(ready.mapping.camera(), camera);
        assert_eq!(ready.mapping.metrics().logical_size(), [399.0, 300.0]);
        assert_eq!(frame.overlay.command_count(), 1);
        if let Some(previous) = shown {
            assert_eq!(ready.mapping, previous.mapping);
        }
        frame.did_present(ready);
        shown = frame.last_presented();
    }
    let tick = runtime.physics().completed_ticks();
    runtime
        .update(Duration::from_millis(5), false, |_| Ok(()))
        .unwrap();
    assert_eq!(tick, runtime.physics().completed_ticks());
    let updated_camera = camera_for(pose(&runtime));
    assert_ne!(camera, updated_camera);
    let mut draw = frame.start_redraw(None);
    draw.set_view(FIT, updated_camera);
    draw.set_world_rendering(target([400, 300], CompositePlacement::IntegerFit))
        .unwrap();
    assert_eq!(
        frame.prepare_world().err().unwrap().0,
        WorldRenderIssue::TooSmall
    );
    assert_eq!(frame.last_presented(), shown);
    let mut draw = frame.start_redraw(None);
    draw.set_world_rendering(WorldRenderMode::Direct).unwrap();
    frame.did_present(frame.prepare().unwrap());
    assert_eq!(
        frame.last_presented().unwrap().mapping.camera(),
        updated_camera
    );
}

#[test]
fn integer_fit_centers_exactly_preserves_bars_and_keeps_continuous_picking() {
    let mut frame = frame();
    frame.begin_frame(None);
    frame.observe([1281, 721], 1.5, true);
    frame
        .set_world_rendering(target([400, 300], CompositePlacement::IntegerFit))
        .unwrap();
    let ready = frame.prepare().unwrap();
    assert_eq!(ready.mapping.panel().size, [1281, 721]);
    assert_eq!(
        ready.mapping.raster_coverage(),
        PhysicalRect {
            origin: [240, 60],
            size: [800, 600]
        }
    );
    assert_eq!(ready.mapping.content().max().0, [1040.0, 660.0]);
    assert_eq!(
        ready.mapping.pick(PhysicalPoint([239.9, 300.0])),
        Pick2d::Bar
    );
    assert_eq!(
        ready.mapping.pick(PhysicalPoint([1040.0, 300.0])),
        Pick2d::Bar
    );
    assert_eq!(
        ready.mapping.pick(PhysicalPoint([1281.0, 300.0])),
        Pick2d::OutsidePanel
    );
    assert_eq!(
        ready.mapping.pick(PhysicalPoint([240.25, 60.75])),
        Pick2d::Inside {
            world: [0.25, 0.75]
        }
    );
    let offset = PhysicalRect {
        origin: [14, 9],
        size: [1281, 721],
    };
    assert_eq!(
        integer_destination(offset, [400, 300]),
        Ok(PhysicalRect {
            origin: [254, 69],
            size: [800, 600]
        })
    );
}

#[test]
fn skipped_attempts_preserve_real_snapshots_and_recover_by_explicit_mode_change() {
    let mut frame = frame();
    frame.begin_frame(None);
    frame.observe([399, 300], 1.0, true);
    let direct = frame.prepare().unwrap();
    frame.did_present(direct);
    frame.observe_pointer(PhysicalPoint([250.0, 140.0]), true);
    frame.record_pointer_button(MouseButton::Left, true);
    let event = frame.pointer_button_events()[0];
    let shown = frame.last_presented().unwrap();
    let strict = target([400, 300], CompositePlacement::IntegerFit);
    frame.set_world_rendering(strict).unwrap();
    assert_eq!(
        frame.prepare_world().err().unwrap().0,
        WorldRenderIssue::TooSmall
    );
    assert_eq!(frame.last_presented(), Some(shown));
    frame.set_view(
        Visibility2d::FixedHeight { height: 600.0 },
        direct.mapping.camera(),
    );
    assert_eq!(
        frame.prepare_world().err().unwrap().0,
        WorldRenderIssue::IncompatibleSettings
    );
    assert_eq!(frame.last_presented(), Some(shown));

    frame.set_world_rendering(WorldRenderMode::Direct).unwrap();
    let recovered = frame.prepare().unwrap();
    frame.did_present(recovered);
    assert_ne!(frame.last_presented(), Some(shown));
    frame.set_view(FIT, direct.mapping.camera());
    let continuous = target([400, 300], CompositePlacement::ContinuousFit);
    frame.set_world_rendering(continuous).unwrap();
    assert!(frame.prepare().is_some());

    frame.observe([803, 603], 1.25, true);
    assert!(frame.last_presented().is_none());
    frame.set_world_rendering(strict).unwrap();
    let recovered = frame.prepare().unwrap();
    frame.did_present(recovered);
    assert_eq!(
        frame
            .last_presented()
            .unwrap()
            .mapping
            .raster_coverage()
            .size,
        [800, 600]
    );
    assert_eq!(event.presentation(), Some(&shown));
    assert_eq!(
        event.pick(),
        shown.mapping.pick(PhysicalPoint([250.0, 140.0]))
    );
}
