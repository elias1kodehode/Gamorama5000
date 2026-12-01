use std::fs;
use std::time::Duration;

use gamorama5000_engine::physics::PhysicsError;
use gamorama5000_engine::scene::json::encode_json;

use super::*;

const SOURCE: &str = include_str!("../../scenes/physics.json");

fn id(value: u32) -> SceneEntityId {
    SceneEntityId::new(value).unwrap()
}

fn fixture(test: &str) -> (PathBuf, Demo) {
    let path = std::env::temp_dir().join(format!(
        "gamorama-physics-scene-{test}-{}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let source = path.join("scene.json");
    fs::write(&source, SOURCE).unwrap();
    let demo = Demo::open(Options {
        source,
        output: path.join("authored.json"),
    })
    .unwrap();
    (path, demo)
}

#[test]
fn interaction_reset_drops_highlights_and_batches_with_old_authored_identities() {
    let (path, mut demo) = fixture("interaction-reset");
    demo.interaction = Some(Interaction::default());
    demo.restart_interaction();
    let scene = &demo.accepted.active.scene;
    let ball = scene.body_for(id(6)).unwrap();
    for _ in 0..45 {
        demo.accepted
            .active
            .advance(Duration::from_millis(17), false, demo.interaction.as_mut())
            .unwrap();
    }
    let runtime = demo.accepted.active.scene.runtime_mut();
    assert!(
        demo.interaction
            .as_ref()
            .unwrap()
            .highlighted(ball, runtime.physics().completed_ticks())
    );
    runtime.set_paused(true);
    demo.reset().unwrap();
    let runtime = demo.accepted.active.scene.runtime();
    assert!(runtime.is_paused());
    assert_eq!(runtime.physics().completed_ticks(), 0);
    assert_eq!(runtime.contact_batches().count(), 0);
    assert!(!demo.interaction.as_ref().unwrap().highlighted(ball, 0));
    assert!(matches!(
        runtime.physics().body(ball),
        Err(PhysicsError::ForeignWorld)
    ));
    demo.accepted
        .active
        .advance(Duration::ZERO, true, demo.interaction.as_mut())
        .unwrap();
    assert_eq!(
        demo.accepted
            .active
            .scene
            .runtime()
            .contact_batches()
            .next()
            .unwrap()
            .tick,
        1
    );
    fs::remove_file(&demo.paths.source).unwrap();
    fs::remove_dir(&path).unwrap();
}

#[test]
fn staged_reload_retains_live_document_on_both_early_and_late_failures() {
    let (path, mut demo) = fixture("reload");
    let old = demo.accepted.active.scene.body_for(id(5)).unwrap();
    let old_entity = demo.accepted.active.scene.resolve(id(5)).unwrap();
    demo.accepted
        .active
        .advance(Duration::from_millis(50), false, None)
        .unwrap();
    demo.accepted.active.scene.runtime_mut().set_paused(true);
    let world = demo.accepted.active.scene.runtime().physics();
    let before = world.body(old).unwrap();
    let authored = encode_json(&demo.accepted.document, JsonSceneLimits::default()).unwrap();
    for (bad, expected) in [
        (SOURCE.replace("\"target\": 4", "\"target\": 29"), "29"),
        (
            SOURCE.replace("\"sensor\": true", "\"sensor\": true, \"friction\": 5"),
            "entity 20",
        ),
    ] {
        fs::write(&demo.paths.source, bad).unwrap();
        assert!(demo.reload().unwrap_err().to_string().contains(expected));
        let state = &demo.accepted.active.scene;
        assert_eq!(state.body_for(id(5)), Some(old));
        assert_eq!(state.runtime().physics().completed_ticks(), 3);
        assert_eq!(state.runtime().physics().body(old).unwrap(), before);
        assert_eq!(
            encode_json(&demo.accepted.document, JsonSceneLimits::default()).unwrap(),
            authored
        );
    }
    demo.save().unwrap();
    assert!(demo.save().is_err());
    assert_eq!(fs::read(&demo.paths.output).unwrap(), authored);
    demo.reset().unwrap();
    let reset = demo.accepted.active.scene.body_for(id(5)).unwrap();
    let rt = demo.accepted.active.scene.runtime();
    assert!(rt.is_paused());
    assert_eq!(rt.physics().completed_ticks(), 0);
    assert!(!rt.ecs().is_alive(old_entity));
    assert!(matches!(
        rt.physics().body(old),
        Err(PhysicsError::ForeignWorld)
    ));
    fs::write(
        &demo.paths.source,
        SOURCE.replace("\"radius\": 0.56", "\"radius\": 0.92"),
    )
    .unwrap();
    demo.reload().unwrap();
    let active = &demo.accepted.active.scene;
    let rt = active.runtime();
    assert!(rt.is_paused());
    let edited = rt.physics().body(active.body_for(id(5)).unwrap()).unwrap();
    assert_eq!(
        rt.physics()
            .collider(edited.collider.unwrap())
            .unwrap()
            .desc
            .shape,
        Shape2d::Circle { radius: 0.92 }
    );
    assert!(matches!(
        rt.physics().body(reset),
        Err(PhysicsError::ForeignWorld)
    ));
    fs::remove_file(&demo.paths.source).unwrap();
    fs::remove_file(&demo.paths.output).unwrap();
    fs::remove_dir(&path).unwrap();
}

#[test]
fn real_fixture_replay_crosses_sensor_and_tracks_kinematic_motion() {
    let document =
        gamorama5000_engine::scene::json::parse_json(SOURCE.as_bytes(), JsonSceneLimits::default())
            .unwrap();
    let codecs = codecs().unwrap();
    let mut a = Active::build(&document, &codecs).unwrap();
    let mut b = Active::build(&document, &codecs).unwrap();
    let mut minimum_y = 3.0_f64;
    let ball = a.scene.body_for(id(6)).unwrap();
    for i in 0..190 {
        let elapsed = Duration::from_millis(if i % 2 == 0 { 11 } else { 23 });
        a.advance(elapsed, false, None).unwrap();
        b.advance(elapsed, false, None).unwrap();
        let state = a.scene.runtime().physics().body(ball).unwrap();
        minimum_y = minimum_y.min(state.pose.position[1]);
        for row in document.entities() {
            let (Some(body_a), Some(body_b)) = (a.scene.body_for(row.id), b.scene.body_for(row.id))
            else {
                assert_eq!(row.id, id(30));
                continue;
            };
            let state = |instance: &Active, body| {
                let s = instance.scene.runtime().physics().body(body).unwrap();
                (s.pose, s.velocity)
            };
            assert_eq!(state(&a, body_a), state(&b, body_b));
            let presentation = |instance: &Active| {
                instance
                    .scene
                    .runtime()
                    .presentation(instance.scene.resolve(row.id).unwrap())
            };
            assert_eq!(presentation(&a), presentation(&b));
        }
    }
    assert!(minimum_y < -0.7, "falling circle crosses the sensor center");
    let platform = a.scene.body_for(id(4)).unwrap();
    let state = a.scene.runtime().physics().body(platform).unwrap();
    assert!(state.pose.position[0] > -8.0 && state.velocity.linear[0] < 0.0);
}

#[cfg(feature = "profiling")]
#[test]
fn drawing_uses_live_shape_and_sensor_properties_after_edits() {
    let (path, mut demo) = fixture("render");
    let mut gpu_free = gamorama5000_engine::profiling::CpuProfiler::new((1280.0, 720.0));
    let first = gpu_free.sample(|draw| demo.draw(draw));
    let body = demo.accepted.active.scene.body_for(id(5)).unwrap();
    let runtime = demo.accepted.active.scene.runtime_mut();
    let world = runtime.physics();
    let collider = world.body(body).unwrap().collider.unwrap();
    let mut desc = world.collider(collider).unwrap().desc;
    desc.shape = Shape2d::Circle { radius: 1.8 };
    runtime.edit_collider(collider, desc).unwrap();
    let grown = gpu_free.sample(|draw| demo.draw(draw));
    assert_eq!(grown.commands, first.commands);
    assert!(grown.vertices > first.vertices);
    desc.sensor = true;
    demo.accepted
        .active
        .scene
        .runtime_mut()
        .edit_collider(collider, desc)
        .unwrap();
    let sensor = gpu_free.sample(|draw| demo.draw(draw));
    assert!(sensor.commands < grown.commands);
    fs::remove_file(&demo.paths.source).unwrap();
    fs::remove_dir(&path).unwrap();
}
