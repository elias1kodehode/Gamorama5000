use super::*;
use crate::ecs::EntityError;
use std::cell::Cell;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn key(text: &str) -> ComponentKey {
    ComponentKey::new(text).unwrap()
}

fn record<P>(text: &str, version: u32, payload: P) -> ComponentRecord<P> {
    ComponentRecord {
        key: key(text),
        version,
        payload,
    }
}

#[test]
fn strict_schema_preflight_and_typed_dispatch() {
    #[derive(Debug, PartialEq, Eq)]
    struct Health(u32);
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Health>(key("demo.health"), 2, |value: &u32, _| Ok(Health(*value)))
        .unwrap();
    let mut doc = SceneDocument::new();
    let id = doc.create_entity().unwrap();
    doc.add_component(id, record("demo.health", 1, 17)).unwrap();
    let error = codecs.validate_document(&doc).unwrap_err();
    assert_eq!(
        (error.entity, error.key.as_str(), error.version),
        (Some(id), "demo.health", 1)
    );
    assert!(matches!(
        error.kind,
        SceneCodecErrorKind::UnsupportedVersion { expected: 2 }
    ));
    doc.remove_component(id, &key("demo.health")).unwrap();
    doc.add_component(id, record("demo.health", 2, 17)).unwrap();
    codecs.validate_document(&doc).unwrap();
    let mut world = World::try_new().unwrap();
    codecs.register_components(&mut world).unwrap();
    let handle = world.spawn(()).unwrap();
    let resolver = EntityResolver::new(&|_| None);
    codecs
        .reconstruct_component(
            &mut world,
            handle,
            id,
            &doc.entities()[0].components[0],
            &resolver,
        )
        .unwrap();
    assert_eq!(world.get::<Health>(handle).unwrap(), Some(&Health(17)));
}

#[test]
fn registry_rejects_duplicate_keys_types_zero_and_only_the_reserved_namespace() {
    let mut codecs = SceneCodecs::<()>::default();
    assert_eq!(codecs.schemas().len(), 0);
    codecs
        .register::<u32>(key("demo.counter"), 2, |_, _| Ok(18))
        .unwrap();
    assert!(matches!(
        codecs.register::<u8>(key("demo.counter"), 3, |_, _| Ok(1)),
        Err(CodecRegistrationError::DuplicateKey { key }) if key.as_str() == "demo.counter"
    ));
    assert!(matches!(
        codecs.register::<u32>(key("demo.alias"), 3, |_, _| Ok(99)),
        Err(CodecRegistrationError::DuplicateType { key, registered_as })
            if key.as_str() == "demo.alias" && registered_as.as_str() == "demo.counter"
    ));
    assert!(matches!(
        codecs.register::<u8>(key("demo.empty_version"), 0, |_, _| Ok(1)),
        Err(CodecRegistrationError::InvalidVersion { key }) if key.as_str() == "demo.empty_version"
    ));
    assert!(matches!(
        codecs.register::<u8>(key("gamorama5000.demo.counter"), 1, |_, _| Ok(1)),
        Err(CodecRegistrationError::ReservedNamespace { key }) if key.as_str() == "gamorama5000.demo.counter"
    ));
    codecs
        .register::<u8>(key("gamorama5000_custom.health"), 3, |_, _| Ok(21))
        .unwrap();
    codecs
        .register::<bool>(key("demo.gamorama5000"), 1, |_, _| Ok(true))
        .unwrap();
    assert_eq!(codecs.version(&key("demo.counter")), Some(2));
    assert_eq!(codecs.version(&key("demo.alias")), None);
    assert_eq!(
        codecs
            .schemas()
            .map(|(key, version)| (key.as_str(), version))
            .collect::<Vec<_>>(),
        [
            ("demo.counter", 2),
            ("demo.gamorama5000", 1),
            ("gamorama5000_custom.health", 3)
        ]
    );
    let id = SceneEntityId::new(1).unwrap();
    let mut world = World::try_new().unwrap();
    codecs.register_components(&mut world).unwrap();
    let handle = world.spawn(()).unwrap();
    codecs
        .reconstruct_component(
            &mut world,
            handle,
            id,
            &record("demo.counter", 2, ()),
            &EntityResolver::new(&|_| None),
        )
        .unwrap();
    assert_eq!(world.get::<u32>(handle).unwrap(), Some(&18));
}

#[test]
fn failed_reservation_preserves_existing_codecs_and_drops_callback_capture() {
    struct Capture(Rc<Cell<usize>>);
    impl Drop for Capture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    let mut codecs = SceneCodecs::<()>::new();
    codecs
        .register::<bool>(key("demo.marker"), 1, |_, _| Ok(true))
        .unwrap();
    let drops = Rc::new(Cell::new(0));
    let capture = Capture(Rc::clone(&drops));
    let error = codecs
        .register_with_reserve::<u32>(
            key("demo.counter"),
            2,
            move |_, _| {
                let _capture = &capture;
                Ok(7)
            },
            usize::MAX,
        )
        .unwrap_err();
    assert!(
        matches!(error, CodecRegistrationError::ReservationFailed { ref key, .. } if key.as_str() == "demo.counter")
    );
    assert!(
        error
            .source()
            .is_some_and(|source| source.is::<std::collections::TryReserveError>())
    );
    assert_eq!(drops.get(), 1);
    assert_eq!(codecs.schemas().len(), 1);
    assert_eq!(codecs.version(&key("demo.marker")), Some(1));
    assert_eq!(codecs.version(&key("demo.counter")), None);
    codecs
        .register::<u32>(key("demo.counter"), 2, |_, _| Ok(19))
        .unwrap();
    assert_eq!(codecs.schemas().len(), 2);
}

#[test]
fn schema_validation_uses_canonical_order_without_calling_decoders() {
    let calls = Rc::new(Cell::new(0));
    let build_registry = |reverse| {
        let mut codecs = SceneCodecs::<()>::new();
        let register_health = |codecs: &mut SceneCodecs<()>| {
            let calls = Rc::clone(&calls);
            codecs
                .register::<u32>(key("demo.health"), 2, move |_, _| {
                    calls.set(calls.get() + 1);
                    Err(DecodeError::invalid_payload("decoder deliberately fails"))
                })
                .unwrap();
        };
        let register_marker = |codecs: &mut SceneCodecs<()>| {
            codecs
                .register::<bool>(key("demo.marker"), 1, |_, _| {
                    panic!("validation called a decoder")
                })
                .unwrap();
        };
        if reverse {
            register_marker(&mut codecs);
            register_health(&mut codecs);
        } else {
            register_health(&mut codecs);
            register_marker(&mut codecs);
        }
        codecs
    };
    let forward = build_registry(false);
    let reverse = build_registry(true);
    assert!(forward.schemas().eq(reverse.schemas()));

    let mut document = SceneDocument::new();
    let first = document.create_entity().unwrap();
    let second = document.create_entity().unwrap();
    document
        .add_component(first, record("demo.marker", 1, ()))
        .unwrap();
    document
        .add_component(first, record("demo.health", 2, ()))
        .unwrap();
    assert!(forward.validate_document(&document).is_ok());
    assert!(reverse.validate_document(&document).is_ok());
    document
        .add_component(second, record("demo.aaa_missing", 4, ()))
        .unwrap();
    document
        .add_component(first, record("demo.zzz_missing", 3, ()))
        .unwrap();
    for codecs in [&forward, &reverse] {
        let error = codecs.validate_document(&document).unwrap_err();
        assert_eq!(
            (error.entity, error.key.as_str(), error.version),
            (Some(first), "demo.zzz_missing", 3)
        );
        assert!(matches!(error.kind, SceneCodecErrorKind::UnknownCodec));
    }
    assert_eq!(calls.get(), 0);
}

#[test]
fn reconstructs_owned_marker_and_reference_components_in_independent_worlds() {
    enum Payload<'a> {
        Number(u32),
        Text(&'a str, Rc<u32>),
        Marker,
        Reference(SceneEntityId),
    }
    struct Health(u32);
    struct Name(String);
    struct Marker;
    struct Target(Entity);
    struct RuntimeOnly(u8);

    let text = String::from("guard");
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Health>(key("demo.health"), 1, |payload, _| match payload {
            Payload::Number(value) => Ok(Health(*value)),
            _ => Err(DecodeError::invalid_payload("health expects a number")),
        })
        .unwrap();
    codecs
        .register::<Marker>(key("demo.marker"), 1, |payload, _| match payload {
            Payload::Marker => Ok(Marker),
            _ => Err(DecodeError::invalid_payload(
                "marker expects a unit payload",
            )),
        })
        .unwrap();
    let prefix = String::from("NPC ");
    codecs
        .register::<Name>(key("demo.name"), 1, move |payload, _| match payload {
            Payload::Text(text, suffix) => Ok(Name(format!("{prefix}{text} {suffix}"))),
            _ => Err(DecodeError::invalid_payload("name expects a label")),
        })
        .unwrap();
    codecs
        .register::<Target>(key("demo.target"), 1, |payload, resolver| match payload {
            Payload::Reference(id) => Ok(Target(resolver.require(*id)?)),
            _ => Err(DecodeError::invalid_payload(
                "target expects an authored ID",
            )),
        })
        .unwrap();

    let mut document = SceneDocument::new();
    let id = document.create_entity().unwrap();
    let player = document.create_entity().unwrap();
    let suffix = Rc::new(3);
    document
        .add_component(
            id,
            record("demo.name", 1, Payload::Text(&text, Rc::clone(&suffix))),
        )
        .unwrap();
    document
        .add_component(id, record("demo.health", 1, Payload::Number(42)))
        .unwrap();
    document
        .add_component(id, record("demo.target", 1, Payload::Reference(player)))
        .unwrap();
    document
        .add_component(id, record("demo.marker", 1, Payload::Marker))
        .unwrap();
    codecs.validate_document(&document).unwrap();

    let reconstruct = || {
        let mut world = World::try_new().unwrap();
        codecs.register_components(&mut world).unwrap();
        world.register::<RuntimeOnly>().unwrap();
        let npc = world.spawn((RuntimeOnly(9),)).unwrap();
        let handle = world.spawn(()).unwrap();
        let lookup = |target| (target == player).then_some(handle);
        let resolver = EntityResolver::new(&lookup);
        for record in &document.entity(id).unwrap().components {
            codecs
                .reconstruct_component(&mut world, npc, id, record, &resolver)
                .unwrap();
        }
        assert_eq!(world.get::<Health>(npc).unwrap().unwrap().0, 42);
        assert_eq!(world.get::<Name>(npc).unwrap().unwrap().0, "NPC guard 3");
        assert!(world.get::<Marker>(npc).unwrap().is_some());
        assert_eq!(world.get::<RuntimeOnly>(npc).unwrap().unwrap().0, 9);
        assert_eq!(world.get::<Target>(npc).unwrap().unwrap().0, handle);
        (world, handle)
    };
    let (a, first) = reconstruct();
    let (b, second) = reconstruct();
    assert_ne!(first, second);
    assert!(!a.is_alive(second));
    assert!(!b.is_alive(first));
    let name = document.component(id, &key("demo.name")).unwrap().unwrap();
    assert!(
        matches!(&name.payload, Payload::Text("guard", original) if Rc::ptr_eq(original, &suffix))
    );
}

#[test]
fn optional_references_only_accept_explicit_absence_and_resolver_is_read_only() {
    struct OptionalTarget(Option<Entity>);
    struct RequiredTarget(Entity);
    let mut codecs = SceneCodecs::<Option<SceneEntityId>>::new();
    codecs
        .register::<OptionalTarget>(key("demo.optional"), 1, |payload, resolver| {
            Ok(OptionalTarget(
                payload.map(|id| resolver.require(id)).transpose()?,
            ))
        })
        .unwrap();
    codecs
        .register::<RequiredTarget>(key("demo.required"), 1, |payload, resolver| {
            let id =
                payload.ok_or_else(|| DecodeError::invalid_payload("missing required field"))?;
            Ok(RequiredTarget(resolver.require(id)?))
        })
        .unwrap();
    let mut world = World::try_new().unwrap();
    codecs.register_components(&mut world).unwrap();
    let owner = world.spawn(()).unwrap();
    let relation = world.spawn(()).unwrap();
    let id = SceneEntityId::new(1).unwrap();
    let target = SceneEntityId::new(2).unwrap();
    let dangling = SceneEntityId::new(3).unwrap();
    let lookup = |id| (id == target).then_some(relation);
    let resolver = EntityResolver::new(&lookup);
    assert_eq!(resolver.lookup(target), Some(relation));
    assert_eq!(resolver.lookup(dangling), None);
    for schema in ["demo.optional", "demo.required"] {
        let error = codecs
            .reconstruct_component(
                &mut world,
                owner,
                id,
                &record(schema, 1, Some(dangling)),
                &resolver,
            )
            .unwrap_err();
        assert_eq!(error.entity, Some(id));
        assert_eq!(error.key.as_str(), schema);
        assert!(matches!(
            error.kind,
            SceneCodecErrorKind::Decode(DecodeError::MissingReference(error))
                if error.target == dangling
        ));
    }
    assert!(world.get::<OptionalTarget>(owner).unwrap().is_none());
    assert!(world.get::<RequiredTarget>(owner).unwrap().is_none());
    codecs
        .reconstruct_component(
            &mut world,
            owner,
            id,
            &record("demo.optional", 1, None),
            &resolver,
        )
        .unwrap();
    codecs
        .reconstruct_component(
            &mut world,
            owner,
            id,
            &record("demo.required", 1, Some(target)),
            &resolver,
        )
        .unwrap();
    assert_eq!(world.get::<OptionalTarget>(owner).unwrap().unwrap().0, None);
    assert_eq!(
        world.get::<RequiredTarget>(owner).unwrap().unwrap().0,
        relation
    );
}

#[test]
fn decoder_failure_does_not_insert_and_preserves_the_application_error() {
    let mut codecs = SceneCodecs::<&str>::new();
    codecs
        .register::<u32>(key("demo.health"), 1, |text, _| {
            text.parse()
                .map_err(|err| DecodeError::invalid_payload_with_source("expected health", err))
        })
        .unwrap();
    let mut world = World::try_new().unwrap();
    codecs.register_components(&mut world).unwrap();
    let handle = world.spawn(()).unwrap();
    let id = SceneEntityId::new(9).unwrap();
    let invalid = record("demo.health", 1, "malformed");
    let error = codecs
        .reconstruct_component(
            &mut world,
            handle,
            id,
            &invalid,
            &EntityResolver::new(&|_| None),
        )
        .unwrap_err();
    assert_eq!(
        (error.entity, error.key.as_str(), error.version),
        (Some(id), "demo.health", 1)
    );
    assert!(matches!(
        error.kind,
        SceneCodecErrorKind::Decode(DecodeError::InvalidPayload { .. })
    ));
    assert!(
        error
            .source()
            .unwrap()
            .source()
            .unwrap()
            .is::<std::num::ParseIntError>()
    );
    assert_eq!(invalid.payload, "malformed");
    assert_eq!(world.get::<u32>(handle).unwrap(), None);
}

#[test]
fn rejected_reconstruction_drops_the_decoded_value_and_preserves_existing_components() {
    struct Owned {
        text: String,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    let drops = Arc::new(AtomicUsize::new(0));
    let mut codecs = SceneCodecs::<&str>::new();
    let captured = Arc::clone(&drops);
    codecs
        .register::<Owned>(key("demo.name"), 1, move |text, _| {
            Ok(Owned {
                text: (*text).to_owned(),
                drops: Arc::clone(&captured),
            })
        })
        .unwrap();
    let mut world = World::try_new().unwrap();
    codecs.register_components(&mut world).unwrap();
    let kept = world.spawn(()).unwrap();
    let stale = world.spawn(()).unwrap();
    world.despawn(stale).unwrap();
    let replacement = world.spawn(()).unwrap();
    let mut unregistered_world = World::try_new().unwrap();
    let foreign = unregistered_world.spawn(()).unwrap();
    let id = SceneEntityId::new(5).unwrap();
    let resolver = EntityResolver::new(&|_| None);

    let apply = |world: &mut World, target, value| {
        codecs.reconstruct_component(world, target, id, &record("demo.name", 1, value), &resolver)
    };
    apply(&mut world, kept, "keep").unwrap();
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    let conflict = apply(&mut world, kept, "replace").unwrap_err();
    assert!(matches!(
        conflict.kind,
        SceneCodecErrorKind::ReconstructionConflict
    ));
    assert_eq!(world.get::<Owned>(kept).unwrap().unwrap().text, "keep");
    assert!(matches!(
        apply(&mut world, stale, "stale").unwrap_err().kind,
        SceneCodecErrorKind::TargetAccess(EntityError::StaleOrNotLive)
    ));
    assert!(matches!(
        apply(&mut world, foreign, "foreign").unwrap_err().kind,
        SceneCodecErrorKind::TargetAccess(EntityError::ForeignWorld)
    ));
    let error = apply(&mut unregistered_world, foreign, "unregistered").unwrap_err();
    assert!(matches!(
        error.kind,
        SceneCodecErrorKind::TargetAccess(EntityError::UnregisteredComponent(_))
    ));
    assert!(
        error
            .source()
            .is_some_and(|source| source.is::<EntityError>())
    );
    assert!(world.get::<Owned>(replacement).unwrap().is_none());
    assert_eq!(drops.load(Ordering::Relaxed), 4);
    drop(world);
    assert_eq!(drops.load(Ordering::Relaxed), 5);
}
