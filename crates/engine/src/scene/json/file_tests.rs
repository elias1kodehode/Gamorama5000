use super::super::tests::GOLDEN;
use super::*;
use crate::ecs::Entity;
use crate::scene::json::{JsonValue, encode_json};
use crate::scene::{
    ComponentKey, DecodeError, SceneCodecErrorKind, SceneCodecs, SceneEntityId,
    SceneInstantiationError, instantiate,
};

const EMPTY: &[u8] = br#"{"format_version":1,"last_entity_id":0,"entities":[]}"#;

pub(in crate::scene::json) struct Scratch(PathBuf);

impl Scratch {
    pub(in crate::scene::json) fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scene-json-tests");
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        loop {
            let nonce = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!("{}-{nonce}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create test directory: {error}"),
            }
        }
    }

    pub(in crate::scene::json) fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn entries(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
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

#[test]
fn file_write_creates_then_replaces_and_reads_the_authored_document() {
    let scratch = Scratch::new();
    let destination = scratch.path("scene.json");
    let limits = JsonSceneLimits::default();
    let mut document = parse_json(EMPTY, limits).unwrap();
    assert!(!destination.exists());
    write_json(&destination, &document, limits).unwrap();
    assert_eq!(
        fs::read(&destination).unwrap(),
        encode_json(&document, limits).unwrap()
    );
    assert!(
        read_json(&destination, limits)
            .unwrap()
            .entities()
            .is_empty()
    );

    let authored = document.create_entity().unwrap();
    write_json(&destination, &document, limits).unwrap();
    assert_eq!(
        fs::read(&destination).unwrap(),
        encode_json(&document, limits).unwrap()
    );
    let reread = read_json(&destination, limits).unwrap();
    assert_eq!(reread.last_entity_id(), authored.get());
    assert!(reread.entity(authored).unwrap().components.is_empty());
    assert_eq!(scratch.entries(), ["scene.json"]);
}

#[test]
fn bounded_output_validation_preserves_the_destination() {
    let scratch = Scratch::new();
    let destination = scratch.path("scene.json");
    fs::write(&destination, EMPTY).unwrap();
    let limits = JsonSceneLimits::default();
    let mut document = parse_json(EMPTY, limits).unwrap();
    document.create_entity().unwrap();
    let length = encode_json(&document, limits).unwrap().len();
    let error = write_json(
        &destination,
        &document,
        JsonSceneLimits {
            max_output_bytes: length - 1,
            ..limits
        },
    )
    .unwrap_err();
    assert!(matches!(error, JsonSceneError::AtPath { path, source }
        if path == destination && matches!(*source, JsonSceneError::OutputLimit { maximum, observed_at_least }
            if maximum + 1 == length && observed_at_least == length)));
    assert_eq!(fs::read(&destination).unwrap(), EMPTY);
    assert_eq!(scratch.entries(), ["scene.json"]);

    let error = write_json(
        &destination,
        &document,
        JsonSceneLimits {
            max_depth: 3,
            ..limits
        },
    )
    .unwrap_err();
    assert!(matches!(error, JsonSceneError::AtPath { path, source }
        if path == destination && matches!(*source, JsonSceneError::OutputDepth { maximum: 3, observed: 4, .. })));
    assert_eq!(fs::read(&destination).unwrap(), EMPTY);
    assert_eq!(scratch.entries(), ["scene.json"]);
}

#[test]
fn exclusive_creation_retries_collision_and_cleans_up_only_its_file() {
    let scratch = Scratch::new();
    let name = TemporaryFile::candidate_name(41);
    let collision = scratch.path(&name);
    fs::write(&collision, b"unrelated data").unwrap();
    let destination = scratch.path("scene.json");
    let mut nonces = [41, 42].into_iter();
    let mut temporary = TemporaryFile::create(&destination, || nonces.next().unwrap()).unwrap();
    assert_eq!(
        temporary.path,
        scratch.path(&TemporaryFile::candidate_name(42))
    );
    temporary
        .file
        .as_mut()
        .unwrap()
        .write_all(b"partial candidate")
        .unwrap();
    drop(temporary);
    assert_eq!(fs::read(&collision).unwrap(), b"unrelated data");
    assert_eq!(scratch.entries(), [name]);

    let exhausted = TemporaryFile::create(&destination, || 41).err().unwrap();
    assert!(matches!(exhausted, JsonSceneError::File {
        operation: JsonFileOperation::CreateTemporary, path, source, ..
    } if path == destination && source.kind() == io::ErrorKind::AlreadyExists));
    assert_eq!(fs::read(&collision).unwrap(), b"unrelated data");
}

#[test]
fn replacement_failure_leaves_existing_destination_and_unrelated_files_alone() {
    let scratch = Scratch::new();
    let destination = scratch.path("existing-directory");
    fs::create_dir(&destination).unwrap();
    let unrelated = scratch.path("other.json");
    fs::write(&unrelated, b"unrelated").unwrap();
    let error = write_json(
        &destination,
        &JsonSceneDocument::new(),
        JsonSceneLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(error, JsonSceneError::File {
        operation: JsonFileOperation::Replace, path, temporary: Some(temporary), ..
    } if path == destination && temporary.parent() == Some(scratch.0.as_path()) && !temporary.exists()));
    assert!(destination.is_dir());
    assert_eq!(fs::read(unrelated).unwrap(), b"unrelated");
    assert_eq!(scratch.entries(), ["existing-directory", "other.json"]);
}

#[cfg(windows)]
#[test]
fn windows_destination_held_without_delete_sharing_preserves_original() {
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = Scratch::new();
    let destination = scratch.path("locked.json");
    fs::write(&destination, EMPTY).unwrap();
    const SHARE_READ_WRITE: u32 = 0x00000001 | 0x00000002;
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ_WRITE)
        .open(&destination)
        .unwrap();
    let limits = JsonSceneLimits::default();
    let mut document = JsonSceneDocument::new();
    document.create_entity().unwrap();
    let error = write_json(&destination, &document, limits).unwrap_err();
    let JsonSceneError::File {
        operation: JsonFileOperation::Replace,
        path,
        temporary: Some(temporary),
        source,
    } = error
    else {
        panic!("wrong failure: {error}");
    };
    println!(
        "locked Windows destination: kind={:?}, raw_os_error={:?}, {}",
        source.kind(),
        source.raw_os_error(),
        source
    );
    assert_eq!(path, destination);
    assert!(!temporary.exists());
    assert_eq!(fs::read(&destination).unwrap(), EMPTY);
    assert_eq!(scratch.entries(), ["locked.json"]);
    drop(lock);

    write_json(&destination, &document, limits).unwrap();
    assert_eq!(read_json(&destination, limits).unwrap().entities().len(), 1);
}

#[test]
fn read_reports_file_paths_and_enforces_actual_byte_counts() {
    let scratch = Scratch::new();
    let path = scratch.path("scene.json");
    let mut limits = JsonSceneLimits {
        max_input_bytes: EMPTY.len(),
        ..JsonSceneLimits::default()
    };
    assert!(
        matches!(read_json(&path, limits), Err(JsonSceneError::File {
        operation: JsonFileOperation::Open, path: failed, source, ..
    }) if failed == path && source.kind() == io::ErrorKind::NotFound)
    );
    fs::write(&path, EMPTY).unwrap();
    assert!(read_json(&path, limits).is_ok());
    limits.max_input_bytes -= 1;
    assert!(
        matches!(read_json(&path, limits), Err(JsonSceneError::AtPath {
        path: failed, source,
    }) if failed == path && matches!(*source, JsonSceneError::InputLimit { maximum, observed_at_least }
        if maximum + 1 == EMPTY.len() && observed_at_least == EMPTY.len()))
    );
    fs::write(&path, b"{").unwrap();
    assert!(
        matches!(read_json(&path, limits), Err(JsonSceneError::AtPath {
        path: failed, source,
    }) if failed == path && matches!(*source, JsonSceneError::Parse { .. }))
    );

    struct BadReader;
    impl Read for BadReader {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("fixture could not read"))
        }
    }
    assert!(
        matches!(read_bounded(BadReader, &path, 8), Err(JsonSceneError::File {
        operation: JsonFileOperation::Read, path: failed, ..
    }) if failed == path)
    );
}

#[test]
fn file_round_trip_rebuilds_original_components_and_preserves_active_instance_on_failure() {
    struct Health(u64);
    struct Name(String);
    struct Marker;
    struct Link(Entity);

    let mut codecs = SceneCodecs::<JsonValue>::new();
    let health_key = ComponentKey::new("demo.health").unwrap();
    codecs
        .register::<Health>(health_key.clone(), 1, |payload, _| {
            payload
                .get("initial")
                .and_then(JsonValue::as_u64)
                .map(Health)
                .ok_or_else(|| DecodeError::invalid_payload("expected integer health"))
        })
        .unwrap();
    codecs
        .register::<Link>(
            ComponentKey::new("demo.link").unwrap(),
            1,
            |payload, resolver| {
                let target = payload
                    .get("target")
                    .and_then(JsonValue::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                    .and_then(|value| SceneEntityId::new(value).ok())
                    .ok_or_else(|| DecodeError::invalid_payload("expected a positive target ID"))?;
                Ok(Link(resolver.require(target)?))
            },
        )
        .unwrap();
    codecs
        .register::<Name>(ComponentKey::new("demo.name").unwrap(), 1, |payload, _| {
            payload
                .as_str()
                .map(|name| Name(name.to_owned()))
                .ok_or_else(|| DecodeError::invalid_payload("expected a name"))
        })
        .unwrap();
    codecs
        .register::<Marker>(
            ComponentKey::new("demo.marker").unwrap(),
            1,
            |payload, _| {
                payload
                    .is_null()
                    .then_some(Marker)
                    .ok_or_else(|| DecodeError::invalid_payload("expected a null marker"))
            },
        )
        .unwrap();

    let limits = JsonSceneLimits::default();
    let document = parse_json(GOLDEN.as_bytes(), limits).unwrap();
    let player = SceneEntityId::new(1).unwrap();
    let target = SceneEntityId::new(3).unwrap();
    let mut active = instantiate(&document, &codecs).unwrap();
    let player_handle = active.resolve(player).unwrap();
    let target_handle = active.resolve(target).unwrap();
    assert_eq!(
        active
            .world()
            .get::<Health>(player_handle)
            .unwrap()
            .unwrap()
            .0,
        100
    );
    assert_eq!(
        active
            .world()
            .get::<Link>(player_handle)
            .unwrap()
            .unwrap()
            .0,
        target_handle
    );
    assert_eq!(
        active
            .world()
            .get::<Link>(target_handle)
            .unwrap()
            .unwrap()
            .0,
        player_handle
    );
    assert!(
        active
            .world()
            .get::<Marker>(player_handle)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        active
            .world()
            .get::<Name>(target_handle)
            .unwrap()
            .unwrap()
            .0,
        "Spiller 🧭"
    );
    active
        .world_mut()
        .get_mut::<Health>(player_handle)
        .unwrap()
        .unwrap()
        .0 = 92;
    active
        .world_mut()
        .get_mut::<Name>(target_handle)
        .unwrap()
        .unwrap()
        .0
        .push('!');

    let bad_payload = GOLDEN.replace("100", "\"unknown health\"");
    let unknown_key = GOLDEN.replace("demo.health", "demo.unknown");
    let bad_schema = GOLDEN.replace("\"version\": 1", "\"version\": 2");
    for (case, input) in [
        ("payload", bad_payload),
        ("key", unknown_key),
        ("version", bad_schema),
    ] {
        let candidate = parse_json(input.as_bytes(), limits).unwrap();
        let error = instantiate(&candidate, &codecs).unwrap_err();
        match (case, error) {
            ("payload", SceneInstantiationError::ComponentReconstruction(context)) => {
                assert!(matches!(context.kind, SceneCodecErrorKind::Decode(_)));
                assert_eq!(context.entity, Some(player));
            }
            ("key", SceneInstantiationError::SchemaPreflight(context)) => {
                assert!(matches!(context.kind, SceneCodecErrorKind::UnknownCodec));
            }
            ("version", SceneInstantiationError::SchemaPreflight(context)) => {
                assert!(matches!(
                    context.kind,
                    SceneCodecErrorKind::UnsupportedVersion { expected: 1 }
                ));
            }
            (_, unexpected) => panic!("unexpected error: {unexpected}"),
        }
        assert_eq!(active.resolve(player), Some(player_handle));
        assert_eq!(active.resolve(target), Some(target_handle));
        assert_eq!(
            active
                .world()
                .get::<Health>(player_handle)
                .unwrap()
                .unwrap()
                .0,
            92
        );
        assert_eq!(
            active
                .world()
                .get::<Name>(target_handle)
                .unwrap()
                .unwrap()
                .0,
            "Spiller 🧭!"
        );
        assert_eq!(
            active
                .world()
                .get::<Link>(target_handle)
                .unwrap()
                .unwrap()
                .0,
            player_handle
        );
        assert_eq!(active.world().diagnostics().live_entities, 2);
    }

    let scratch = Scratch::new();
    let saved = scratch.path("authored.json");
    write_json(&saved, &document, limits).unwrap();
    assert_eq!(
        fs::read(&saved).unwrap(),
        GOLDEN.replace("\r\n", "\n").as_bytes()
    );
    let reloaded = read_json(&saved, limits).unwrap();
    let restored = instantiate(&reloaded, &codecs).unwrap();
    let new_player = restored.resolve(player).unwrap();
    let new_target = restored.resolve(target).unwrap();
    assert_ne!(new_player, player_handle);
    assert_eq!(
        restored
            .world()
            .get::<Health>(new_player)
            .unwrap()
            .unwrap()
            .0,
        100
    );
    assert_eq!(
        restored.world().get::<Name>(new_target).unwrap().unwrap().0,
        "Spiller 🧭"
    );
    assert_eq!(
        restored.world().get::<Link>(new_player).unwrap().unwrap().0,
        new_target
    );
    assert_eq!(
        restored.world().get::<Link>(new_target).unwrap().unwrap().0,
        new_player
    );
    assert!(
        restored
            .world()
            .get::<Marker>(new_player)
            .unwrap()
            .is_some()
    );
}
