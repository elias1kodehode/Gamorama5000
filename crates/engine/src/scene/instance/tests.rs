use std::cell::{Cell, RefCell};
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::scene::{
    ComponentKey, ComponentRecord, DecodeError, SceneCodecErrorKind, SceneEntity, SceneLimits,
};

fn id(value: u32) -> SceneEntityId {
    SceneEntityId::new(value).unwrap()
}

fn record<P>(key: &str, payload: P) -> ComponentRecord<P> {
    ComponentRecord {
        key: ComponentKey::new(key).unwrap(),
        version: 1,
        payload,
    }
}

fn row<P>(value: u32, components: Vec<ComponentRecord<P>>) -> SceneEntity<P> {
    SceneEntity {
        id: id(value),
        components,
    }
}

#[test]
fn runtime_lookup_preserves_authored_bindings_and_checks_world_identity() {
    let authored = id(u32::MAX);
    let document = SceneDocument::<()>::from_records(
        1,
        u32::MAX,
        vec![row(u32::MAX, vec![])],
        SceneLimits::default(),
    )
    .unwrap();
    let mut instance = instantiate(&document, &SceneCodecs::new()).unwrap();
    let handle = instance.resolve(authored).unwrap();
    assert_eq!(instance.resolve(id(1)), None);
    assert_eq!(instance.binding_count(), 1);
    assert!(instance.world().is_alive(handle));

    let mut replacement = World::try_new().unwrap();
    let unrelated = replacement.spawn(()).unwrap();
    let old_world = std::mem::replace(instance.world_mut(), replacement);
    assert!(old_world.is_alive(handle));
    assert!(instance.world().is_alive(unrelated));
    assert_eq!(instance.resolve(authored), None);
    assert_eq!(instance.binding_count(), 1);

    *instance.world_mut() = old_world;
    assert_eq!(instance.resolve(authored), Some(handle));
}

#[test]
fn empty_document_reserves_no_bindings_even_with_a_maximum_issued_id() {
    struct Unused;
    let document =
        SceneDocument::<()>::from_records(1, u32::MAX, vec![], SceneLimits::default()).unwrap();
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Unused>(ComponentKey::new("demo.unused").unwrap(), 1, |_, _| {
            panic!("an unused codec must not decode anything");
        })
        .unwrap();
    let instance = instantiate(&document, &codecs).unwrap();
    assert_eq!(instance.binding_count(), 0);
    assert_eq!(instance.bindings.capacity(), 0);
    assert_eq!(instance.world().diagnostics().live_entities, 0);
    assert_eq!(instance.world().diagnostics().registered_components, 1);
    assert_eq!(instance.resolve(id(u32::MAX)), None);
}

#[test]
fn ten_distinct_runtime_types_reconstruct_without_a_bundle() {
    struct Number<const INDEX: u32>(u32);
    struct Name(String);
    struct Marker;
    struct RuntimeOnly(u32);

    let mut document = SceneDocument::new();
    let authored = document.create_entity().unwrap();
    let mut codecs = SceneCodecs::new();
    macro_rules! add {
        ($key:expr, $value:expr, $component:ty, $decode:expr) => {{
            let record = record($key, $value);
            codecs
                .register::<$component>(record.key.clone(), record.version, $decode)
                .unwrap();
            document.add_component(authored, record).unwrap();
        }};
    }
    macro_rules! add_numbers {
        ($($index:literal),+) => {
            $(add!(concat!("demo.number", $index), $index, Number<$index>,
                |value: &u32, _| Ok(Number(*value)));)+
        };
    }
    add_numbers!(0, 1, 2, 3, 4, 5, 6, 7);
    add!("demo.name", 42, Name, |value, _| Ok(Name(format!(
        "player {value}"
    ))));
    add!("demo.marker", 0, Marker, |_, _| Ok(Marker));

    let mut instance = instantiate(&document, &codecs).unwrap();
    let entity = instance.resolve(authored).unwrap();
    macro_rules! check_numbers {
        ($($index:literal),+) => {
            $(assert_eq!(instance.world().get::<Number<$index>>(entity).unwrap().unwrap().0,
                $index);)+
        };
    }
    check_numbers!(0, 1, 2, 3, 4, 5, 6, 7);
    assert_eq!(
        instance.world().get::<Name>(entity).unwrap().unwrap().0,
        "player 42"
    );
    assert_eq!(size_of::<Marker>(), 0);
    assert!(instance.world().get::<Marker>(entity).unwrap().is_some());
    assert_eq!(document.total_components(), 10);
    instance.world_mut().register::<RuntimeOnly>().unwrap();
    instance
        .world_mut()
        .insert(entity, RuntimeOnly(83))
        .unwrap();
    assert_eq!(
        instance
            .world()
            .get::<RuntimeOnly>(entity)
            .unwrap()
            .unwrap()
            .0,
        83
    );
}

#[test]
fn sparse_reference_graph_is_canonical_and_local_to_each_instantiation() {
    struct Value(u32);
    struct Link(Entity);
    struct OptionalLink(Option<Entity>);

    let near_max = u32::MAX - 1;
    let far = u32::MAX;
    let document = SceneDocument::from_records(
        1,
        u32::MAX,
        vec![
            row(far, vec![]),
            row(8, vec![record("demo.link", Some(far))]),
            row(near_max, vec![record("demo.link", Some(2))]),
            row(4, vec![record("demo.link", Some(4))]),
            row(
                2,
                vec![
                    record("demo.value", Some(50)),
                    record("demo.optional", None),
                    record("demo.link", Some(near_max)),
                ],
            ),
        ],
        SceneLimits::default(),
    )
    .unwrap();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let mut codecs = SceneCodecs::new();
    let calls = Rc::clone(&trace);
    codecs
        .register::<Value>(
            ComponentKey::new("demo.value").unwrap(),
            1,
            move |payload: &Option<u32>, _| {
                calls.borrow_mut().push(("value", *payload));
                Ok(Value(payload.unwrap()))
            },
        )
        .unwrap();
    let calls = Rc::clone(&trace);
    codecs
        .register::<OptionalLink>(
            ComponentKey::new("demo.optional").unwrap(),
            1,
            move |payload, resolver| {
                calls.borrow_mut().push(("optional", *payload));
                Ok(OptionalLink(
                    payload
                        .map(|value| resolver.require(id(value)))
                        .transpose()?,
                ))
            },
        )
        .unwrap();
    let calls = Rc::clone(&trace);
    codecs
        .register::<Link>(
            ComponentKey::new("demo.link").unwrap(),
            1,
            move |payload, resolver| {
                calls.borrow_mut().push(("link", *payload));
                Ok(Link(resolver.require(id(payload.unwrap()))?))
            },
        )
        .unwrap();

    let mut first = instantiate(&document, &codecs).unwrap();
    let second = instantiate(&document, &codecs).unwrap();
    let expected = [
        ("link", Some(near_max)),
        ("optional", None),
        ("value", Some(50)),
        ("link", Some(4)),
        ("link", Some(far)),
        ("link", Some(2)),
    ];
    assert_eq!(*trace.borrow(), expected.repeat(2));

    for instance in [&first, &second] {
        assert_eq!(instance.binding_count(), 5);
        assert_eq!(instance.bindings.capacity(), 5);
        assert_eq!(
            instance
                .bindings
                .iter()
                .map(|(id, _)| id.get())
                .collect::<Vec<_>>(),
            [2, 4, 8, near_max, far],
        );
        for (from, to) in [(2, near_max), (near_max, 2), (4, 4), (8, far)] {
            let from = instance.resolve(id(from)).unwrap();
            let to = instance.resolve(id(to)).unwrap();
            assert_eq!(instance.world().get::<Link>(from).unwrap().unwrap().0, to);
        }
        assert!(
            instance
                .world()
                .get::<Link>(instance.resolve(id(far)).unwrap())
                .unwrap()
                .is_none()
        );
        assert_eq!(
            instance
                .world()
                .get::<OptionalLink>(instance.resolve(id(2)).unwrap())
                .unwrap()
                .unwrap()
                .0,
            None
        );
        assert_eq!(instance.resolve(id(3)), None);
    }
    for authored in [2, 4, 8, near_max, far].map(id) {
        let first_handle = first.resolve(authored).unwrap();
        let second_handle = second.resolve(authored).unwrap();
        assert_ne!(first_handle, second_handle);
        assert!(!second.world().is_alive(first_handle));
        assert!(!first.world().is_alive(second_handle));
    }
    let first_handle = first.resolve(id(2)).unwrap();
    first
        .world_mut()
        .get_mut::<Value>(first_handle)
        .unwrap()
        .unwrap()
        .0 = 31;
    assert_eq!(
        first.world().get::<Value>(first_handle).unwrap().unwrap().0,
        31
    );
    assert_eq!(
        second
            .world()
            .get::<Value>(second.resolve(id(2)).unwrap())
            .unwrap()
            .unwrap()
            .0,
        50
    );
    assert_eq!(
        document
            .component(id(2), &ComponentKey::new("demo.value").unwrap())
            .unwrap()
            .unwrap()
            .payload,
        Some(50)
    );
}

#[test]
fn despawning_and_reusing_a_slot_keeps_the_original_binding_invalid() {
    let mut document = SceneDocument::<()>::new();
    let removed = document.create_entity().unwrap();
    let retained = document.create_entity().unwrap();
    let mut instance = instantiate(&document, &SceneCodecs::new()).unwrap();
    let old = instance.resolve(removed).unwrap();
    let other = instance.resolve(retained).unwrap();
    let before = instance.world().diagnostics();

    instance.world_mut().despawn(old).unwrap();
    assert_eq!(instance.resolve(removed), None);
    assert_eq!(
        instance.world().diagnostics().vacant_slots,
        before.vacant_slots + 1
    );
    let runtime_only = instance.world_mut().spawn(()).unwrap();
    let after = instance.world().diagnostics();
    assert_eq!(after.allocated_slots, before.allocated_slots);
    assert_eq!(after.vacant_slots, before.vacant_slots);
    assert_ne!(old, runtime_only);
    assert!(instance.world().is_alive(runtime_only));
    assert_eq!(instance.resolve(removed), None);
    assert_eq!(instance.resolve(retained), Some(other));
    assert_eq!(instance.resolve(id(3)), None);
    assert_eq!(instance.binding_count(), 2);
    instance.world_mut().spawn(()).unwrap();
    assert_eq!(instance.world().diagnostics().live_entities, 3);
    assert_eq!(instance.binding_count(), 2);
}

#[test]
fn a_completed_instance_owns_components_decoded_from_borrowed_payloads() {
    struct Name(String);

    let (instance, authored) = {
        let local_name = String::from("locally borrowed");
        let mut document = SceneDocument::new();
        let mut codecs = SceneCodecs::new();
        let authored = document.create_entity().unwrap();
        let record = record("demo.name", local_name.as_str());
        codecs
            .register::<Name>(record.key.clone(), 1, |value: &&str, _| {
                Ok(Name((*value).to_owned()))
            })
            .unwrap();
        document.add_component(authored, record).unwrap();
        (instantiate(&document, &codecs).unwrap(), authored)
    };
    let handle = instance.resolve(authored).unwrap();
    assert_eq!(
        instance.world().get::<Name>(handle).unwrap().unwrap().0,
        "locally borrowed"
    );
}

#[test]
fn late_failures_drop_staged_components_and_leave_the_active_scene_intact() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Payload {
        Number(u32),
        Reference(Option<SceneEntityId>),
    }
    struct Owned {
        value: u32,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }
    struct RequiredLink(Entity);
    struct OptionalLink(Option<Entity>);

    let owned_key = ComponentKey::new("demo.owned").unwrap();
    let required_key = ComponentKey::new("demo.required").unwrap();
    let optional_key = ComponentKey::new("demo.optional").unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let decoded = Rc::new(Cell::new(0));
    let owned_drops = Arc::clone(&drops);
    let owned_decodes = Rc::clone(&decoded);
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Owned>(owned_key.clone(), 1, move |payload, _| {
            let Payload::Number(value) = payload else {
                return Err(DecodeError::invalid_payload("expected an owned number"));
            };
            owned_decodes.set(owned_decodes.get() + 1);
            Ok(Owned {
                value: *value,
                drops: Arc::clone(&owned_drops),
            })
        })
        .unwrap();
    codecs
        .register::<RequiredLink>(required_key, 1, |payload, resolver| {
            let Payload::Reference(Some(target)) = payload else {
                return Err(DecodeError::invalid_payload(
                    "expected a required reference",
                ));
            };
            Ok(RequiredLink(resolver.require(*target)?))
        })
        .unwrap();
    codecs
        .register::<OptionalLink>(optional_key, 1, |payload, resolver| {
            let Payload::Reference(target) = payload else {
                return Err(DecodeError::invalid_payload(
                    "expected an optional reference",
                ));
            };
            Ok(OptionalLink(
                target.map(|id| resolver.require(id)).transpose()?,
            ))
        })
        .unwrap();

    let mut document = SceneDocument::new();
    let player = document.create_entity().unwrap();
    let target = document.create_entity().unwrap();
    document
        .add_component(player, record("demo.owned", Payload::Number(70)))
        .unwrap();
    document
        .add_component(
            player,
            record("demo.required", Payload::Reference(Some(target))),
        )
        .unwrap();
    let active = instantiate(&document, &codecs).unwrap();
    let player_handle = active.resolve(player).unwrap();
    let target_handle = active.resolve(target).unwrap();
    let active_diagnostics = active.world().diagnostics();

    let missing = id(u32::MAX);
    for (failure_number, (key, payload)) in [
        ("demo.owned", Payload::Reference(None)),
        ("demo.required", Payload::Reference(Some(missing))),
        ("demo.optional", Payload::Reference(Some(missing))),
    ]
    .into_iter()
    .enumerate()
    {
        let mut candidate = SceneDocument::new();
        let first = candidate.create_entity().unwrap();
        let late = candidate.create_entity().unwrap();
        candidate
            .add_component(first, record("demo.owned", Payload::Number(25)))
            .unwrap();
        candidate.add_component(late, record(key, payload)).unwrap();

        let error = instantiate(&candidate, &codecs).unwrap_err();
        let SceneInstantiationError::ComponentReconstruction(context) = &error else {
            panic!("unexpected stage: {error}");
        };
        assert_eq!(context.entity, Some(late));
        assert_eq!(context.key.as_str(), key);
        assert_eq!(context.version, 1);
        let source = error.source().unwrap().source().unwrap();
        if key == "demo.owned" {
            assert!(matches!(
                source.downcast_ref::<DecodeError>(),
                Some(DecodeError::InvalidPayload { .. }),
            ));
        } else {
            assert!(matches!(
                source.downcast_ref::<DecodeError>(),
                Some(DecodeError::MissingReference(reference)) if reference.target == missing
            ));
        }
        assert_eq!(decoded.get(), failure_number + 2);
        assert_eq!(drops.load(Ordering::Relaxed), failure_number + 1);
        assert_eq!(active.resolve(player), Some(player_handle));
        assert_eq!(active.resolve(target), Some(target_handle));
        assert_eq!(active.world().diagnostics(), active_diagnostics);
        assert_eq!(
            active
                .world()
                .get::<Owned>(player_handle)
                .unwrap()
                .unwrap()
                .value,
            70
        );
        assert_eq!(
            active
                .world()
                .get::<RequiredLink>(player_handle)
                .unwrap()
                .unwrap()
                .0,
            target_handle
        );
        assert_eq!(candidate.total_components(), 2);
        assert_eq!(
            candidate
                .component(first, &owned_key)
                .unwrap()
                .unwrap()
                .payload,
            Payload::Number(25)
        );
        let key = ComponentKey::new(key).unwrap();
        let late_record = candidate.component(late, &key).unwrap().unwrap();
        assert_eq!(late_record.payload, payload);

        if key.as_str() == "demo.optional" {
            *candidate.payload_mut(late, &key).unwrap().unwrap() = Payload::Reference(Some(first));
            let repaired = instantiate(&candidate, &codecs).unwrap();
            let first = repaired.resolve(first).unwrap();
            let late = repaired.resolve(late).unwrap();
            assert_eq!(
                repaired.world().get::<Owned>(first).unwrap().unwrap().value,
                25
            );
            assert_eq!(
                repaired
                    .world()
                    .get::<OptionalLink>(late)
                    .unwrap()
                    .unwrap()
                    .0,
                Some(first)
            );
            assert_eq!(drops.load(Ordering::Relaxed), 3);
            drop(repaired);
            assert_eq!(drops.load(Ordering::Relaxed), 4);
        }
    }
    assert_eq!(
        document
            .component(player, &owned_key)
            .unwrap()
            .unwrap()
            .payload,
        Payload::Number(70)
    );
    assert_eq!(decoded.get(), 5);
    drop(active);
    assert_eq!(drops.load(Ordering::Relaxed), 5);
}

#[test]
fn schemas_fail_before_reservation_or_decoding_and_valid_input_can_retry() {
    struct Value(u32);
    struct Later;
    let count = Rc::new(Cell::new(0));
    let calls = Rc::clone(&count);
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Value>(
            ComponentKey::new("demo.value").unwrap(),
            1,
            move |value: &u32, _| {
                calls.set(calls.get() + 1);
                Ok(Value(*value))
            },
        )
        .unwrap();
    let later_key = ComponentKey::new("demo.later").unwrap();
    let mut document = SceneDocument::new();
    let first = document.create_entity().unwrap();
    let late = document.create_entity().unwrap();
    document
        .add_component(first, record("demo.value", 17))
        .unwrap();
    let mut later = record("demo.later", 0);
    later.version = 2;
    document.add_component(late, later).unwrap();

    let error = instantiate_with_binding_capacity(&document, &codecs, usize::MAX).unwrap_err();
    let SceneInstantiationError::SchemaPreflight(context) = error else {
        panic!("expected unknown schema before reservation");
    };
    assert_eq!(context.entity, Some(late));
    assert_eq!(context.key, later_key);
    assert_eq!(context.version, 2);
    assert!(matches!(context.kind, SceneCodecErrorKind::UnknownCodec));
    assert_eq!(count.get(), 0);

    codecs
        .register::<Later>(later_key, 1, |_, _| Ok(Later))
        .unwrap();
    let error = instantiate_with_binding_capacity(&document, &codecs, usize::MAX).unwrap_err();
    let SceneInstantiationError::SchemaPreflight(context) = error else {
        panic!("expected unsupported version before reservation");
    };
    assert_eq!(context.entity, Some(late));
    assert!(matches!(
        context.kind,
        SceneCodecErrorKind::UnsupportedVersion { expected: 1 }
    ));
    assert_eq!(count.get(), 0);

    let key = ComponentKey::new("demo.later").unwrap();
    let mut later = document.remove_component(late, &key).unwrap().unwrap();
    later.version = 1;
    document.add_component(late, later).unwrap();
    let error = instantiate_with_binding_capacity(&document, &codecs, usize::MAX).unwrap_err();
    assert!(matches!(
        &error,
        SceneInstantiationError::BindingReservation(_)
    ));
    assert!(
        error
            .source()
            .unwrap()
            .is::<std::collections::TryReserveError>()
    );
    assert_eq!(count.get(), 0);

    let instance = instantiate(&document, &codecs).unwrap();
    assert_eq!(count.get(), 1);
    assert_eq!(
        instance
            .world()
            .get::<Value>(instance.resolve(first).unwrap())
            .unwrap()
            .unwrap()
            .0,
        17
    );
    assert!(
        instance
            .world()
            .get::<Later>(instance.resolve(late).unwrap())
            .unwrap()
            .is_some()
    );
}

#[test]
fn instantiation_spawns_empty_authored_rows_and_reconstructs_a_numeric_component() {
    struct Health(u32);
    let health = ComponentKey::new("demo.health").unwrap();
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Health>(health.clone(), 1, |value: &u32, _| Ok(Health(*value)))
        .unwrap();
    let mut document = SceneDocument::new();
    let player = document.create_entity().unwrap();
    let empty = document.create_entity().unwrap();
    document
        .add_component(
            player,
            ComponentRecord {
                key: health,
                version: 1,
                payload: 100,
            },
        )
        .unwrap();

    let instance = instantiate(&document, &codecs).unwrap();
    let handle = instance.resolve(player).unwrap();
    let empty_handle = instance.resolve(empty).unwrap();
    assert_ne!(handle, empty_handle);
    assert_eq!(instance.binding_count(), 2);
    assert_eq!(instance.world().diagnostics().live_entities, 2);
    assert_eq!(
        instance.world().get::<Health>(handle).unwrap().unwrap().0,
        100
    );
    assert!(
        instance
            .world()
            .get::<Health>(empty_handle)
            .unwrap()
            .is_none()
    );
}
