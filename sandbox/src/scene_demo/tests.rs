use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use gamorama5000_engine::ecs::Entity;
use gamorama5000_engine::scene::json::{
    JsonSceneError, JsonSceneLimits, JsonValue, parse_json, write_json,
};
use gamorama5000_engine::scene::{
    ComponentKey, SceneCodecErrorKind, SceneEntityId, SceneInstantiationError,
};

use super::components::{Enemy, MoveSpeed, Name, Player, Position, Target, Visual};
use super::state::VisualKind;
use super::*;

const ARENA: &str = include_str!("../../scenes/arena.json");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = authored_output().parent().unwrap().join("tests");
        fs::create_dir_all(&root).unwrap();
        loop {
            let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
            let child = root.join(format!("{}-{nonce}", std::process::id()));
            match fs::create_dir(&child) {
                Ok(()) => return Self(child),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("could not create isolated test directory: {error}"),
            }
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn source(&self) -> PathBuf {
        let path = self.path("input.json");
        fs::write(&path, ARENA).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Ok(entries) = fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    let _ = fs::remove_dir(entry.path());
                } else {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn authored(value: u32) -> SceneEntityId {
    SceneEntityId::new(value).unwrap()
}

fn key(value: &str) -> ComponentKey {
    ComponentKey::new(value).unwrap()
}

fn handle(demo: &SceneDemo, id: u32) -> Entity {
    demo.accepted.active.instance.resolve(authored(id)).unwrap()
}

fn position(demo: &SceneDemo, id: u32) -> [f32; 2] {
    demo.accepted
        .active
        .instance
        .world()
        .get::<Position>(handle(demo, id))
        .unwrap()
        .unwrap()
        .0
}

fn set_position(demo: &mut SceneDemo, id: u32, position: [f32; 2]) {
    let handle = handle(demo, id);
    demo.accepted
        .active
        .instance
        .world_mut()
        .get_mut::<Position>(handle)
        .unwrap()
        .unwrap()
        .0 = position;
}

fn authored_x(demo: &SceneDemo) -> f64 {
    demo.accepted
        .document
        .component(authored(31), &key("sandbox.position2d"))
        .unwrap()
        .unwrap()
        .payload["x"]
        .as_f64()
        .unwrap()
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.001,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn command_line_recognizes_the_default_and_explicit_source() {
    assert!(default_source().is_absolute());
    assert!(default_source().ends_with("scenes/arena.json"));
    assert_eq!(
        source_argument(std::iter::empty()).unwrap(),
        default_source()
    );
    let args = |flags: &[&str]| {
        flags
            .iter()
            .map(OsString::from)
            .collect::<Vec<_>>()
            .into_iter()
    };
    assert_eq!(
        source_argument(args(&["--scene-file", "custom scene.json"])).unwrap(),
        Path::new("custom scene.json")
    );
    for flags in [
        vec!["--other"],
        vec!["--scene-file"],
        vec!["--scene-file", ""],
        vec!["--scene-file", "ok", "extra"],
    ] {
        assert!(source_argument(args(&flags)).is_err(), "{flags:?}");
    }
}

#[test]
fn tracked_arena_reconstructs_exact_entities_visuals_and_forward_links() {
    let demo = SceneDemo::open(&default_source()).unwrap();
    let instance = &demo.accepted.active.instance;
    let world = instance.world();
    assert_eq!(instance.binding_count(), 14);
    assert_eq!(world.diagnostics().live_entities, 14);
    assert_eq!(demo.accepted.document.last_entity_id(), 105);
    for entity in demo.accepted.document.entities() {
        let runtime = instance.resolve(entity.id).unwrap();
        let visual = world.get::<Visual>(runtime).unwrap().unwrap();
        assert!(VisualKind::lookup(visual).is_some());
    }
    let player = handle(&demo, 31);
    assert_eq!(demo.accepted.active.player, player);
    assert_eq!(position(&demo, 31), [120.0, 70.0]);
    assert_eq!(world.get::<Name>(player).unwrap().unwrap().0, "Blue Rover");
    assert_eq!(world.get::<MoveSpeed>(player).unwrap().unwrap().0, 225.0);
    assert!(world.get::<Player>(player).unwrap().is_some());
    for (id, initial, speed) in [
        (4, [-385.0, -178.0], 65.0),
        (9, [-275.0, 183.0], 45.0),
        (13, [312.0, -195.0], 58.0),
        (19, [385.0, 138.0], 51.0),
        (38, [-95.0, -208.0], 35.0),
    ] {
        let enemy = handle(&demo, id);
        assert_eq!(position(&demo, id), initial);
        assert!(world.get::<Enemy>(enemy).unwrap().is_some());
        assert_eq!(world.get::<MoveSpeed>(enemy).unwrap().unwrap().0, speed);
        assert_eq!(world.get::<Target>(enemy).unwrap().unwrap().0, player);
        assert!(matches!(
            VisualKind::lookup(world.get::<Visual>(enemy).unwrap().unwrap()),
            Some(VisualKind::Enemy)
        ));
    }
    assert!(matches!(
        VisualKind::lookup(world.get::<Visual>(handle(&demo, 53)).unwrap().unwrap()),
        Some(VisualKind::Beacon)
    ));
}

#[test]
fn valid_reload_publishes_a_fresh_world_and_reset_uses_the_accepted_document() {
    let scratch = Scratch::new();
    let source = scratch.source();
    let mut demo = SceneDemo::open(&source).unwrap();
    let old = handle(&demo, 31);
    demo.paused = true;
    set_position(&mut demo, 31, [172.0, 95.0]);
    let edited = ARENA
        .replace("\"x\": 120", "\"x\": 240")
        .replace("Blue Rover", "Edited Rover");
    assert_ne!(edited, ARENA);
    fs::write(&source, &edited).unwrap();
    demo.reset().unwrap();
    let reset = handle(&demo, 31);
    assert_ne!(reset, old);
    assert_eq!(position(&demo, 31), [120.0, 70.0]);
    assert_eq!(authored_x(&demo), 120.0);
    assert_eq!(demo.name(), Some("Blue Rover"));
    assert!(demo.paused);

    demo.reload().unwrap();
    let new = handle(&demo, 31);
    assert_ne!(new, reset);
    let world = demo.accepted.active.instance.world();
    assert!(!world.is_alive(old));
    assert!(!world.is_alive(reset));
    assert_eq!(demo.accepted.active.player, new);
    assert_eq!(
        world.get::<Target>(handle(&demo, 4)).unwrap().unwrap().0,
        new
    );
    assert_eq!(position(&demo, 31), [240.0, 70.0]);
    assert_eq!(authored_x(&demo), 240.0);
    assert_eq!(demo.name(), Some("Edited Rover"));
    assert!(demo.paused);
    fs::remove_file(&source).unwrap();
    set_position(&mut demo, 31, [3.0, 4.0]);
    demo.reset().unwrap();
    assert_eq!(position(&demo, 31), [240.0, 70.0]);
    assert_eq!(demo.name(), Some("Edited Rover"));
}

fn assert_held(demo: &SceneDemo, player: Entity, enemy: Entity) {
    let instance = &demo.accepted.active.instance;
    let world = instance.world();
    assert!(demo.paused);
    assert_eq!(demo.accepted.active.player, player);
    assert_eq!(handle(demo, 31), player);
    assert_eq!(handle(demo, 4), enemy);
    assert!(world.is_alive(player) && world.is_alive(enemy));
    assert_eq!(world.get::<Target>(enemy).unwrap().unwrap().0, player);
    assert_eq!(
        world.get::<Name>(player).unwrap().unwrap().0,
        "Runtime name"
    );
    assert_eq!(
        demo.accepted
            .document
            .component(authored(31), &key("sandbox.name"))
            .unwrap()
            .unwrap()
            .payload
            .as_str(),
        Some("Blue Rover")
    );
    assert_eq!(position(demo, 31), [24.0, -42.0]);
    assert_eq!(authored_x(demo), 120.0);
}

#[test]
fn failed_reloads_preserve_document_runtime_values_and_cached_handles() {
    let scratch = Scratch::new();
    let source = scratch.source();
    let mut demo = SceneDemo::open(&source).unwrap();
    demo.paused = true;
    let player = handle(&demo, 31);
    let enemy = handle(&demo, 4);
    set_position(&mut demo, 31, [24.0, -42.0]);
    demo.accepted
        .active
        .instance
        .world_mut()
        .get_mut::<Name>(player)
        .unwrap()
        .unwrap()
        .0 = "Runtime name".to_owned();
    for (input, message) in [
        ("{".to_owned(), "malformed JSON"),
        (
            ARENA.replace(
                "\"format_version\": 1",
                "\"format_version\": 1, \"format_version\": 1",
            ),
            "duplicate JSON property",
        ),
        (
            ARENA.replace("sandbox.name", "sandbox.other"),
            "no component codec",
        ),
        (
            ARENA.replacen("\"version\": 1", "\"version\": 2", 1),
            "unsupported schema version",
        ),
        (
            ARENA.replace("\"x\": 120", "\"x\": \"bad\""),
            "x must be a finite number",
        ),
        (
            ARENA.replace("\"id\": 31}", "\"id\": 106}"),
            "missing scene reference target 106",
        ),
        (
            ARENA.replace("arena.pillar", "arena.unknown"),
            "unknown visual key arena.unknown",
        ),
    ] {
        fs::write(&source, input).unwrap();
        let error = demo.reload().unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        if message == "malformed JSON" || message == "duplicate JSON property" {
            assert!(error.is::<JsonSceneError>());
        }
        assert_held(&demo, player, enemy);
    }
    fs::write(&source, ARENA.replace("Blue Rover", "Recovered")).unwrap();
    demo.reload().unwrap();
    assert_eq!(demo.name(), Some("Recovered"));
}

#[test]
fn application_validation_requires_complete_and_exclusive_roles() {
    let scratch = Scratch::new();
    let source = scratch.source();
    for (id, remove, message) in [
        (31, "sandbox.player", "exactly one player marker"),
        (
            31,
            "sandbox.position2d",
            "target must have sandbox.position2d",
        ),
        (
            31,
            "sandbox.move_speed",
            "missing required component sandbox.move_speed",
        ),
        (
            31,
            "sandbox.name",
            "missing required component sandbox.name",
        ),
        (
            4,
            "sandbox.target",
            "missing required component sandbox.target",
        ),
        (
            4,
            "sandbox.visual",
            "missing required component sandbox.visual",
        ),
        (
            45,
            "sandbox.position2d",
            "missing required component sandbox.position2d",
        ),
    ] {
        let mut doc = parse_json(ARENA.as_bytes(), JsonSceneLimits::default()).unwrap();
        doc.remove_component(authored(id), &key(remove))
            .unwrap()
            .unwrap();
        write_json(&source, &doc, JsonSceneLimits::default()).unwrap();
        let error = SceneDemo::open(&source).err().unwrap();
        assert!(error.to_string().contains(message), "{error}");
    }

    for (id, marker, message) in [
        (31, "sandbox.enemy", "markers cannot share an entity"),
        (38, "sandbox.player", "markers cannot share an entity"),
    ] {
        let mut doc = parse_json(ARENA.as_bytes(), JsonSceneLimits::default()).unwrap();
        doc.add_component(
            authored(id),
            gamorama5000_engine::scene::ComponentRecord {
                key: key(marker),
                version: 1,
                payload: JsonValue::Null,
            },
        )
        .unwrap();
        write_json(&source, &doc, JsonSceneLimits::default()).unwrap();
        assert!(
            SceneDemo::open(&source)
                .err()
                .unwrap()
                .to_string()
                .contains(message)
        );
    }
    let mut doc = parse_json(ARENA.as_bytes(), JsonSceneLimits::default()).unwrap();
    let added = doc.create_entity().unwrap();
    let player_records = doc
        .entity(authored(31))
        .unwrap()
        .components
        .iter()
        .map(|record| gamorama5000_engine::scene::ComponentRecord {
            key: record.key.clone(),
            version: record.version,
            payload: record.payload.clone(),
        })
        .collect::<Vec<_>>();
    for record in player_records {
        doc.add_component(added, record).unwrap();
    }
    write_json(&source, &doc, JsonSceneLimits::default()).unwrap();
    assert!(
        SceneDemo::open(&source)
            .err()
            .unwrap()
            .to_string()
            .contains("exactly one player marker")
    );
}

#[test]
fn invalid_payloads_report_the_schema_field_and_type() {
    let scratch = Scratch::new();
    let source = scratch.source();
    for (needle, replacement, message) in [
        (
            "\"x\": 120",
            "\"extra\": 1, \"x\": 120",
            "unknown field \"extra\"",
        ),
        ("\"x\": 120, ", "", "missing field \"x\""),
        ("\"x\": 120", "\"x\": 521", "x must be a finite number"),
        ("\"y\": 70", "\"y\": -281", "y must be a finite number"),
        (
            "\"data\": 225",
            "\"data\": 0",
            "speed must be a finite number",
        ),
        (
            "\"data\": 225",
            "\"data\": 501",
            "speed must be a finite number",
        ),
        (
            "\"data\": 225",
            "\"data\": \"225\"",
            "speed must be a finite number",
        ),
        (
            "\"id\": 31}",
            "\"id\": 31.0}",
            "id must be a positive u32 integer",
        ),
        (
            "\"id\": 31}",
            "\"id\": -1}",
            "id must be a positive u32 integer",
        ),
        (
            "\"id\": 31}",
            "\"id\": 4294967296}",
            "id must be a positive u32 integer",
        ),
        (
            "\"data\": \"Blue Rover\"",
            "\"data\": \" \"",
            "name must be a non-blank string",
        ),
        ("\"arena.player\"", "\"ARENA.PLAYER\"", "invalid visual key"),
        (
            "\"sandbox.player\", \"version\": 1, \"data\": null",
            "\"sandbox.player\", \"version\": 1, \"data\": false",
            "marker data must be null",
        ),
    ] {
        let candidate = ARENA.replacen(needle, replacement, 1);
        assert_ne!(candidate, ARENA, "{needle}");
        fs::write(&source, candidate).unwrap();
        let error = SceneDemo::open(&source)
            .err()
            .unwrap()
            .downcast::<SceneInstantiationError>()
            .unwrap();
        assert!(error.to_string().contains(message), "{error}");
        assert!(
            matches!(*error, SceneInstantiationError::ComponentReconstruction(context)
            if matches!(context.kind, SceneCodecErrorKind::Decode(_)))
        );
    }
}

#[test]
fn player_movement_normalizes_diagonals_and_pause_preserves_positions() {
    let mut demo = SceneDemo::open(&default_source()).unwrap();
    let delta = Duration::from_millis(100);
    advance(&mut demo, [1.0, 0.0], delta).unwrap();
    assert_eq!(position(&demo, 31), [142.5, 70.0]);
    demo.reset().unwrap();
    advance(&mut demo, [1.0, -1.0], delta).unwrap();
    let diagonal = position(&demo, 31);
    near((diagonal[0] - 120.0).hypot(diagonal[1] - 70.0), 22.5);
    assert!(diagonal[0] > 120.0 && diagonal[1] < 70.0);
    demo.paused = true;
    let enemy = position(&demo, 4);
    advance(&mut demo, [1.0, 0.0], delta).unwrap();
    assert_eq!(position(&demo, 31), diagonal);
    assert_eq!(position(&demo, 4), enemy);
    demo.reset().unwrap();
    assert_eq!(position(&demo, 31), [120.0, 70.0]);
    assert_eq!(position(&demo, 4), [-385.0, -178.0]);
    assert!(demo.paused);
}

#[test]
fn enemies_move_toward_live_targets_and_ignore_zero_or_stale_directions() {
    let mut demo = SceneDemo::open(&default_source()).unwrap();
    set_position(&mut demo, 31, [100.0, 0.0]);
    set_position(&mut demo, 4, [0.0, 0.0]);
    set_position(&mut demo, 9, [100.0, 0.0]);
    advance(&mut demo, [0.0, 0.0], Duration::from_millis(100)).unwrap();
    near(position(&demo, 4)[0], 6.5);
    assert_eq!(position(&demo, 4)[1], 0.0);
    assert_eq!(position(&demo, 9), [100.0, 0.0]);
    set_position(&mut demo, 4, [99.0, 0.0]);
    advance(&mut demo, [0.0, 0.0], Duration::from_millis(100)).unwrap();
    assert_eq!(position(&demo, 4), [100.0, 0.0]);
    set_position(&mut demo, 4, [10.0, 0.0]);
    let player = handle(&demo, 31);
    demo.accepted
        .active
        .instance
        .world_mut()
        .despawn(player)
        .unwrap();
    advance(&mut demo, [1.0, 0.0], Duration::from_millis(100)).unwrap();
    assert_eq!(position(&demo, 4), [10.0, 0.0]);
}

#[test]
fn save_uses_authored_values_and_failed_save_preserves_active_state() {
    let scratch = Scratch::new();
    let source = scratch.source();
    let mut demo = SceneDemo::open(&source).unwrap();
    demo.paused = true;
    let player = handle(&demo, 31);
    let enemy = handle(&demo, 4);
    set_position(&mut demo, 31, [24.0, -42.0]);
    set_position(&mut demo, 4, [3.0, 9.0]);
    demo.accepted
        .active
        .instance
        .world_mut()
        .get_mut::<Name>(player)
        .unwrap()
        .unwrap()
        .0 = "Runtime name".to_owned();
    let output = scratch.path("authored.json");
    demo.save(&output).unwrap();
    let saved = fs::read(&output).unwrap();
    demo.save(&output).unwrap();
    assert_eq!(fs::read(&output).unwrap(), saved);
    assert_eq!(fs::read(&source).unwrap(), ARENA.as_bytes());
    let mut restored = SceneDemo::open(&output).unwrap();
    restored.reload().unwrap();
    assert_eq!(position(&restored, 31), [120.0, 70.0]);
    assert_eq!(position(&restored, 4), [-385.0, -178.0]);
    assert_eq!(restored.name(), Some("Blue Rover"));

    assert!(
        demo.save(&source)
            .unwrap_err()
            .to_string()
            .contains("overwrite the configured source")
    );
    let blocked = scratch.path("occupied-directory.json");
    fs::create_dir(&blocked).unwrap();
    assert!(demo.save(&blocked).is_err());
    assert_held(&demo, player, enemy);
    assert_eq!(position(&demo, 4), [3.0, 9.0]);
    assert_eq!(fs::read(&source).unwrap(), ARENA.as_bytes());
}
