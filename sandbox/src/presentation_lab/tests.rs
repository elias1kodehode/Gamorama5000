use gamorama5000_engine::physics::runtime::TickFailure;
use gamorama5000_engine::physics::{Force2d, PhysicsError};
use gamorama5000_engine::viewport::{PhysicalPoint, PhysicalRect, ViewportMapping, WindowMetrics};

use super::*;

#[test]
fn separate_panel_uses_the_space_between_native_controls_at_two_scales() {
    let a = Layout::new(WindowMetrics::new([1200, 760], 1.0).unwrap());
    let b = Layout::new(WindowMetrics::new([1500, 950], 1.25).unwrap());
    assert_eq!(
        a.world_panel(),
        PhysicalRect {
            origin: [12, 145],
            size: [906, 515]
        }
    );
    assert_eq!(
        b.world_panel(),
        PhysicalRect {
            origin: [15, 182],
            size: [1132, 643]
        }
    );
    assert_eq!(a.button(Action::Panel), b.button(Action::Panel));
    assert_eq!(
        Layout::new(WindowMetrics::new([670, 225], 1.0).unwrap())
            .world_panel()
            .size[1],
        0
    );
}

#[test]
fn laboratory_text_uses_the_approved_layout_repertoire() {
    let mut text = Text::new();
    text.update(
        [
            "Direct / Fit / Camera 0,0 x1.00 / Interpolated alpha 0.875",
            "Client 1190x760 logical / 1190x760 px / DPI 1.00",
            "60 Hz solver / Tick 43 / 0.5x / Bodies 8/48",
            "Tick 24  physics step failed / R then Enter to reset",
            "Circle / physics (0.00, 3.00, 0.00 rad) / shown (0.00, 3.00, 0.00 rad)",
            "Arrows pan / Q/E zoom / C camera / R reset / Space pause / N step",
        ]
        .map(str::to_owned),
    );
}

#[test]
fn launch_rates_and_workload_flags_are_explicit() {
    let parse = |args: &[&str]| Options::parse(args.iter().map(OsString::from));
    for hz in ["30", "60", "120", "240"] {
        assert_eq!(parse(&["--redraw-hz", hz]).unwrap().hz.to_string(), hz);
    }
    assert!(parse(&["--redraw-hz", "90"]).is_none());
    assert!(parse(&["--redraw-hz"]).is_none());
    assert!(parse(&["--dense"]).is_none());
    assert_eq!(
        parse(&["--validate"]).is_some(),
        cfg!(feature = "profiling")
    );
    assert_eq!(
        parse(&["--measure", "--dense", "--fixed", "--latest"]).is_some(),
        cfg!(feature = "profiling")
    );
}

#[test]
fn mapping_applies_once_before_authoritative_selection() {
    let metrics = WindowMetrics::new([1040, 760], 1.25).unwrap();
    let panel = PhysicalRect {
        origin: [50, 60],
        size: [940, 620],
    };
    let camera = Camera2d::new([-40.0, 20.0], 0.0, 1.25).unwrap();
    let mapping = ViewportMapping::new(metrics, panel, FIT, camera).unwrap();
    let mut scene = Scene::new(8).unwrap();
    let circle = scene.actors[4];
    let [x, y] = scene
        .runtime
        .physics()
        .body(circle.id)
        .unwrap()
        .pose
        .position;
    // Scale around the panel center. A 4:3 reference fits the 620 px height.
    let p = PhysicalPoint([
        520.0 + (x * 40.0 + 40.0) * (620.0 / 600.0) * 1.25,
        370.0 + (-y * 40.0 - 20.0) * (620.0 / 600.0) * 1.25,
    ]);
    let Pick2d::Inside { world } = mapping.pick(p) else {
        panic!("expected presentation content");
    };
    assert!(
        world
            .into_iter()
            .zip([x * 40.0, -y * 40.0])
            .all(|(a, b)| (a - b).abs() < 1e-10)
    );
    scene.selected = None;
    scene.pick(world).unwrap();
    assert_eq!(scene.selected, Some(circle.id));
    assert_eq!(mapping.pick(PhysicalPoint([51.0, 75.0])), Pick2d::Bar);
    assert_eq!(
        mapping.pick(PhysicalPoint([49.0, 75.0])),
        Pick2d::OutsidePanel
    );
}

#[test]
fn pose_reads_preserve_ticks_contacts_and_queries() {
    let mut latest = Scene::new(8).unwrap();
    let mut interpolated = Scene::new(8).unwrap();
    interpolated.runtime.set_pose_history_enabled(true).unwrap();
    latest.runtime.set_pose_history_enabled(false).unwrap();
    let mut saw_difference = false;
    for millisecond in [5, 27, 4, 24, 16, 37].into_iter().cycle().take(96) {
        let elapsed = Duration::from_millis(millisecond);
        assert_eq!(
            latest.advance(elapsed, false, false),
            interpolated.advance(elapsed, false, false)
        );
        assert_eq!(latest.collision_begins, interpolated.collision_begins);
        assert_eq!(latest.last_points, interpolated.last_points);
        for (a, b) in latest.actors.iter().zip(&interpolated.actors) {
            let left = latest.runtime.physics().body(a.id).unwrap();
            let right = interpolated.runtime.physics().body(b.id).unwrap();
            assert_eq!((left.pose, left.velocity), (right.pose, right.velocity));
            let sample = interpolated
                .runtime
                .presentation_sampler(PoseSampling2d::Interpolated);
            let first = sample.pose(b.entity);
            for _ in 0..5 {
                assert_eq!(sample.pose(b.entity), first);
            }
            saw_difference |= first != interpolated.runtime.presentation(b.entity);
        }
        latest.pick([-280.0, 160.0]).unwrap();
        interpolated.pick([-280.0, 160.0]).unwrap();
        assert_eq!(
            latest.selected_actor().map(|a| a.shape),
            interpolated.selected_actor().map(|a| a.shape)
        );
    }
    assert!(saw_difference);
}

#[test]
fn lifecycle_keeps_bounded_history_and_paused_edits_visible() {
    let mut scene = Scene::new(8).unwrap();
    scene.runtime.set_paused(true);
    for _ in 0..(MAX_DYNAMIC + 4) {
        scene.spawn(Shape::Circle).unwrap();
    }
    assert_eq!(scene.dynamic_count(), MAX_DYNAMIC);
    assert_eq!(scene.runtime.binding_storage().live, scene.actors.len());
    let actor = scene.selected_actor().unwrap();
    scene.teleport().unwrap();
    let latest = scene
        .runtime
        .presentation_sampler(PoseSampling2d::Latest)
        .pose(actor.entity);
    let same = scene
        .runtime
        .presentation_sampler(PoseSampling2d::Interpolated)
        .pose(actor.entity);
    assert_eq!(latest, same);
    assert_eq!(scene.advance(Duration::from_secs(1), false, false), 0);
    scene.remove_selected().unwrap();
    assert!(scene.runtime.body_for(actor.entity).is_none());
    assert!(
        scene
            .runtime
            .presentation_sampler(PoseSampling2d::Interpolated)
            .pose(actor.entity)
            .is_none()
    );
    assert_eq!(
        scene.runtime.pose_history_stats().live_rows,
        scene.actors.len()
    );
    assert_eq!(scene.advance(Duration::from_secs(1), true, false), 1);
    scene.runtime.set_paused(false);
    assert_eq!(scene.advance(Duration::from_millis(5), false, false), 0);
    let mut scene = Scene::new(8).unwrap();
    let actor = scene.selected_actor().unwrap();
    scene
        .runtime
        .teleport(
            actor.id,
            gamorama5000_engine::physics::Pose2d {
                position: [0.0, -10.1],
                angle: 0.0,
            },
        )
        .unwrap();
    scene.advance(Duration::ZERO, false, false);
    assert_eq!(scene.escaped, 1);
    assert_eq!(scene.runtime.binding_storage().live, 11);
    assert!(scene.runtime.physics().body(actor.id).is_err());
}

#[test]
fn typed_failure_holds_authoritative_state_until_explicit_reset() {
    let mut scene = Scene::new(8).unwrap();
    let actor = scene.selected_actor().unwrap();
    scene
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
    let state = scene.runtime.physics().body(actor.id).unwrap();
    assert_eq!(scene.advance(Duration::from_millis(20), false, false), 0);
    assert!(matches!(
        scene.failure,
        Some(scene::Failure::Tick {
            attempted: 1,
            error: TickFailure::Step(PhysicsError::SimulationNumerical(
                "velocity outside the admitted domain"
            ))
        })
    ));
    let frozen = scene.runtime.pose_history_stats().remainder;
    for _ in 0..6 {
        assert_eq!(scene.advance(Duration::from_secs(1), true, false), 0);
        assert_eq!(scene.runtime.physics().body(actor.id).unwrap(), state);
        assert_eq!(scene.runtime.pose_history_stats().remainder, frozen);
    }
    let mut fresh = Scene::new(8).unwrap();
    assert_eq!(fresh.runtime.physics().completed_ticks(), 0);
    assert_eq!(fresh.advance(Duration::from_millis(17), false, false), 1);
}

#[test]
fn fixed_modes_preserve_constructor_error_and_overlay_geometry() {
    let options = Options::parse(std::iter::empty()).unwrap();
    let mut view = View::new(options);
    view.raster = Raster::Low;
    view.filter = CompositeSampling::Linear;
    view.placement = CompositePlacement::IntegerFit;
    assert_eq!(
        view.mode(),
        Err(WorldRenderSettingsError::IntegerNeedsNearest)
    );
    view.filter = CompositeSampling::Nearest;
    assert!(
        matches!(view.mode().unwrap(), WorldRenderMode::Fixed(target) if target.size() == [400, 300])
    );
    let a = Layout::new(WindowMetrics::new([1200, 760], 1.0).unwrap());
    let b = Layout::new(WindowMetrics::new([1500, 950], 1.25).unwrap());
    for action in Action::NORMAL {
        assert_eq!(a.button(action), b.button(action));
    }
}
