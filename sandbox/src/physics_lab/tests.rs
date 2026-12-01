use std::time::Duration;

use gamorama5000_engine::physics::{
    BodyMode2d, ColliderDesc2d, Force2d, PhysicsError, Pose2d, Shape2d, Velocity2d,
};
use gamorama5000_engine::{Camera2d, physics::runtime::PresentationScale2d};

use super::*;
use model::{LIMIT, RayResult, aim_impulse};

#[test]
fn spawn_is_bound_validated_and_single_press_only() {
    let mut app = App::new(Preset::Empty).unwrap();
    let first = app.lab.runtime.physics().body_count();
    app.pointer(Some([1.0, 2.0]), true, true, false).unwrap();
    app.pointer(Some([1.0, 2.0]), false, true, false).unwrap();
    app.pointer(Some([1.0, 2.0]), false, false, true).unwrap();
    assert_eq!(app.lab.runtime.physics().body_count(), first + 1);
    let circle = app.lab.select([1.0, 2.0]).unwrap().unwrap();
    let entity = app.lab.runtime.entity_for(circle).unwrap();
    assert_eq!(app.lab.runtime.body_for(entity), Some(circle));
    assert_eq!(
        app.lab.live_object(circle).unwrap().1.desc.shape,
        Shape2d::Circle { radius: 0.45 }
    );
    app.lab.spawn.size_next();
    app.lab.spawn.material_next();
    app.lab.spawn.mass_next();
    let b = app.lab.spawn_at([3.0, 2.0], true).unwrap();
    let (body, collider) = app.lab.live_object(b).unwrap();
    assert_eq!(body.mass.unwrap().mass, 0.5);
    assert_eq!(collider.desc.material.restitution, 0.85);
    assert_eq!(
        collider.desc.shape,
        Shape2d::Box {
            half_extents: [0.25, 0.25 * 0.78]
        }
    );
    assert!(app.lab.spawn_at([f64::NAN, 0.0], false).is_err());
    assert!(app.lab.spawn_at([120.0, 0.0], false).is_err());
    assert_eq!(app.lab.runtime.physics().body_count(), first + 2);
}

#[test]
fn point_selection_is_canonical_and_excludes_static_sensor_and_stale_handles() {
    let mut lab = Lab::new(Preset::Empty).unwrap();
    assert_eq!(lab.select([-4.0, -0.7]).unwrap(), None);
    assert_eq!(lab.select([0.0, -6.0]).unwrap(), None);
    let a = lab.spawn_at([1.0, 2.0], false).unwrap();
    let b = lab.spawn_at([1.0, 2.0], true).unwrap();
    assert_eq!(lab.select([1.0, 2.0]).unwrap(), Some(a));
    let collider = lab.live_object(a).unwrap().0.collider.unwrap();
    let mut desc = lab.runtime.physics().collider(collider).unwrap().desc;
    desc.sensor = true;
    lab.runtime.edit_collider(collider, desc).unwrap();
    assert_eq!(lab.select([1.0, 2.0]).unwrap(), Some(b));
    let entity = lab.runtime.entity_for(b).unwrap();
    assert!(lab.destroy_selected().unwrap());
    assert_eq!(lab.selected, None);
    assert!(!lab.runtime.ecs().is_alive(entity));
    assert!(matches!(
        lab.runtime.physics().body(b),
        Err(PhysicsError::StaleIdentity)
    ));
    let c = lab.spawn_at([1.0, 2.0], false).unwrap();
    lab.selected = Some(b);
    lab.prune_selection();
    assert_eq!(lab.selected, None);
    assert_ne!(b, c);
}

#[test]
fn paused_drag_publishes_without_ticks_and_lost_pointer_cancels_aim() {
    let mut app = App::new(Preset::Empty).unwrap();
    let id = app.lab.spawn_at([1.0, 2.0], false).unwrap();
    let velocity = Velocity2d {
        linear: [0.6, 0.2],
        angular: 1.3,
    };
    app.lab.runtime.inputs().set_velocity(id, velocity).unwrap();
    app.lab.runtime.set_paused(true);
    app.lab.tool = Tool::Move;
    app.pointer(Some([1.125, 2.0]), true, true, false).unwrap();
    app.pointer(Some([3.125, 4.0]), false, true, false).unwrap();
    app.pointer(Some([3.125, 4.0]), false, false, true).unwrap();
    app.lab.tick(Duration::from_secs(5), false).unwrap();
    let entity = app.lab.runtime.entity_for(id).unwrap();
    assert_eq!(
        app.lab.runtime.presentation(entity).unwrap().position(),
        [144.0, -192.0]
    );
    assert_eq!(app.lab.runtime.physics().completed_ticks(), 0);
    assert_eq!(app.lab.live_object(id).unwrap().0.velocity, velocity);
    app.lab.tool = Tool::Impulse;
    app.pointer(Some([3.0, 4.0]), true, true, false).unwrap();
    app.pointer(None, false, false, true).unwrap();
    app.pointer(Some([4.0, 4.0]), false, false, true).unwrap();
    assert_eq!(app.lab.live_object(id).unwrap().0.velocity, velocity);
    app.lab.tick(Duration::from_secs(5), true).unwrap();
    assert_eq!(app.lab.runtime.physics().completed_ticks(), 1);
    app.lab.runtime.set_paused(false);
    app.lab.tick(Duration::ZERO, false).unwrap();
    assert_eq!(app.lab.runtime.physics().completed_ticks(), 1);
}

#[test]
fn camera_mapping_handles_pan_rotation_zoom_and_invalid_client_position() {
    let scale = PresentationScale2d::new(48.0).unwrap();
    let camera = Camera2d::new([27.0, -12.0], 0.73, 1.8).unwrap();
    let screen = camera
        .world_to_screen([96.0, -144.0], (1280.0, 720.0))
        .unwrap();
    let p = mouse_world(camera, (1280.0, 720.0), (screen[0], screen[1]), scale).unwrap();
    assert!((p[0] - 2.0).abs() < 1e-12 && (p[1] - 3.0).abs() < 1e-12);
    assert!(mouse_world(camera, (1280.0, 720.0), (1280.0, 2.0), scale).is_none());
    assert!(mouse_world(camera, (1280.0, 720.0), (2.0, f64::NAN), scale).is_none());
}

#[test]
fn impulse_is_mass_dependent_bounded_and_leaves_rotation_and_force_intact() {
    let mut lab = Lab::new(Preset::Empty).unwrap();
    let a = lab.spawn_at([0.0, 0.0], false).unwrap();
    let b = lab.spawn_at([2.0, 0.0], false).unwrap();
    lab.runtime
        .set_mass(
            b,
            gamorama5000_engine::physics::MassProperties2d {
                mass: 2.0,
                bare_inertia: 1.0,
            },
        )
        .unwrap();
    for (body, aim, want) in [(a, [2.0, 0.0], 5.0), (b, [4.0, 0.0], 2.5)] {
        lab.runtime
            .inputs()
            .set_velocity(
                body,
                Velocity2d {
                    linear: [0.0; 2],
                    angular: 0.7,
                },
            )
            .unwrap();
        assert_eq!(lab.impulse(body, aim).unwrap(), [5.0, 0.0]);
        let state = lab.live_object(body).unwrap().0;
        assert_eq!(
            state.velocity,
            Velocity2d {
                linear: [want, 0.0],
                angular: 0.7
            }
        );
        assert_eq!(state.force, Force2d::default());
        assert!(lab.impulse(body, [f64::NAN, 0.0]).is_err());
        assert_eq!(lab.live_object(body).unwrap().0, state);
    }
    assert_eq!(aim_impulse([0.0; 2], [120.0, 0.0]).unwrap(), [20.0, 0.0]);
    let (wall, _) = lab.runtime.physics().bodies().next().unwrap();
    assert!(lab.impulse(wall, [1.0; 2]).is_err());
    lab.runtime.destroy_body(a).unwrap();
    assert!(lab.impulse(a, [1.0; 2]).is_err());
}

#[test]
fn presets_are_deterministic_and_batch_and_reset_respect_boundaries() {
    for (preset, count) in [
        (Preset::Mixed, 9),
        (Preset::Empty, 5),
        (Preset::Stacks, 20),
        (Preset::Contacts100, 105),
        (Preset::Separated100, 105),
        (Preset::Separated1000, 1005),
    ] {
        let a = Lab::new(preset).unwrap();
        let b = Lab::new(preset).unwrap();
        let snapshot = |lab: &Lab| {
            lab.runtime
                .physics()
                .bodies()
                .map(|(_, s)| (s.pose, s.kind))
                .collect::<Vec<_>>()
        };
        assert_eq!(a.runtime.physics().body_count(), count);
        assert_eq!(snapshot(&a), snapshot(&b));
    }
    let mut lab = Lab::new(Preset::Separated1000).unwrap();
    assert_eq!(lab.batch_at([0.0, 4.0]).unwrap(), 10);
    assert!(lab.batch_at([0.0, 4.0]).is_err());
    assert_eq!(lab.runtime.physics().body_count(), 1015);
    for i in 0..LIMIT - 1015 {
        lab.spawn_at([20.0, 8.0 + i as f64 * 0.1], false).unwrap();
    }
    assert!(lab.spawn_at([1.0, 2.0], false).is_err());
    let old = lab.select([20.0, 8.0]).unwrap().unwrap();
    lab.runtime.set_paused(true);
    lab.reset(Preset::Empty).unwrap();
    assert!(lab.runtime.is_paused());
    assert!(lab.selected.is_none());
    assert!(matches!(
        lab.runtime.physics().body(old),
        Err(PhysicsError::ForeignWorld)
    ));
    assert_eq!(lab.runtime.physics().completed_ticks(), 0);
    assert_eq!(lab.stats.events, [0; 4]);
}

#[test]
fn tick_error_pauses_and_recovery_preserves_committed_sensor_events() {
    let mut lab = Lab::new(Preset::Empty).unwrap();
    lab.runtime.set_gravity([0.0; 2]).unwrap();
    assert!(lab.runtime.set_gravity([f64::NAN, 0.0]).is_err());
    lab.runtime.set_solver_iterations(4, 1).unwrap();
    assert_eq!(lab.runtime.physics().step_config().frequency_hz, 60);
    assert!(lab.runtime.set_solver_iterations(0, 1).is_err());
    let b = lab.spawn_at([-4.0, -0.7], false).unwrap();
    lab.tick(Duration::from_millis(17), false).unwrap();
    assert_eq!(lab.stats.events[2], 1);
    lab.tick(Duration::ZERO, false).unwrap();
    assert_eq!(lab.stats.events[2], 1);
    lab.runtime
        .inputs()
        .set_force(
            b,
            Force2d {
                linear: [1_000_000.0, 0.0],
                torque: 0.0,
            },
        )
        .unwrap();
    let error = lab.tick(Duration::from_millis(17), false).unwrap_err();
    lab.fault(error.to_string());
    assert!(lab.runtime.is_paused());
    assert_eq!(lab.stats.failed, 1);
    assert_eq!(lab.stats.events[2], 1);
    assert_eq!(lab.runtime.physics().completed_ticks(), 1);
    lab.runtime
        .inputs()
        .set_force(b, Force2d::default())
        .unwrap();
    lab.reposition(b, [1.0, 0.0]).unwrap();
    lab.tick(Duration::ZERO, true).unwrap();
    assert_eq!(lab.stats.events[3], 1);
    assert_eq!(lab.runtime.physics().completed_ticks(), 2);
}

#[test]
fn ray_marks_a_rejection_separately_from_miss_and_reads_current_geometry() {
    let mut lab = Lab::new(Preset::Empty).unwrap();
    assert_eq!(lab.ray_to([-7.0, 4.0]).unwrap().result, RayResult::Miss);
    assert!(lab.ray_to([-9.5, 5.0]).is_err());
    assert_eq!(lab.ray.unwrap().result, RayResult::Rejected);
    assert!(matches!(
        lab.ray_to([0.0, -7.0]).unwrap().result,
        RayResult::Hit(_)
    ));
    let orphan = lab
        .runtime
        .create_body(gamorama5000_engine::physics::BodyDesc2d {
            pose: Pose2d::default(),
            mode: BodyMode2d::Static,
        })
        .unwrap();
    let c = lab
        .runtime
        .attach_collider(
            orphan,
            ColliderDesc2d::new(Shape2d::Box {
                half_extents: [0.5; 2],
            }),
        )
        .unwrap();
    let bounds = lab.runtime.physics().collider_bounds(c).unwrap();
    assert!(bounds.min[0] <= -0.5 && bounds.max[1] >= 0.5);
}
