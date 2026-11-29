use super::*;

fn id(n: u32) -> SceneEntityId {
    SceneEntityId::new(n).unwrap()
}

fn record<P>(key: &str, version: u32, payload: P) -> ComponentRecord<P> {
    ComponentRecord {
        key: ComponentKey::new(key).unwrap(),
        version,
        payload,
    }
}

fn row<P>(n: u32, components: Vec<ComponentRecord<P>>) -> SceneEntity<P> {
    SceneEntity {
        id: id(n),
        components,
    }
}

#[test]
fn canonical_order_and_issuance_survive_deletion() {
    let mut document = SceneDocument::from_records(
        1,
        12,
        vec![
            row(10, vec![]),
            row(2, vec![record("demo.z", 2, "z"), record("demo.a", 3, "a")]),
        ],
        SceneLimits::default(),
    )
    .unwrap();
    assert_eq!(
        document
            .entities()
            .iter()
            .map(|row| row.id.get())
            .collect::<Vec<_>>(),
        [2, 10]
    );
    let entity = document.entity(id(2)).unwrap();
    assert_eq!(
        entity
            .components
            .iter()
            .map(|c| c.key.as_str())
            .collect::<Vec<_>>(),
        ["demo.a", "demo.z"]
    );
    assert_eq!(entity.components[0].version, 3);
    assert_eq!(document.remove_entity(id(10)).unwrap().id, id(10));
    assert_eq!(document.last_entity_id(), 12);
    assert_eq!(document.create_entity().unwrap(), id(13));
}

#[test]
fn empty_documents_and_maximum_id_issuance() {
    let mut empty = SceneDocument::<()>::new();
    assert_eq!(empty.format_version(), 1);
    assert_eq!(empty.last_entity_id(), 0);
    assert_eq!(empty.limits(), SceneLimits::default());
    assert!(empty.entities().is_empty());
    assert_eq!(empty.create_entity().unwrap(), id(1));
    assert_eq!(empty.create_entity().unwrap(), id(2));
    let mut loaded =
        SceneDocument::<()>::from_records(1, u32::MAX - 1, vec![], SceneLimits::default()).unwrap();
    assert!(loaded.entities().is_empty());
    assert_eq!(loaded.last_entity_id(), u32::MAX - 1);
    assert_eq!(loaded.create_entity().unwrap(), id(u32::MAX));
    assert!(matches!(
        loaded.create_entity(),
        Err(SceneError::EntityIdExhausted)
    ));
    assert_eq!(loaded.entities().len(), 1);
    loaded.remove_entity(id(u32::MAX)).unwrap();
    assert!(matches!(
        loaded.create_entity(),
        Err(SceneError::EntityIdExhausted)
    ));
    assert_eq!(loaded.last_entity_id(), u32::MAX);
}

#[test]
fn checked_construction_rejects_shape_errors() {
    let limits = SceneLimits::default();
    assert!(matches!(
        SceneDocument::<()>::from_records(2, 0, vec![], limits),
        Err(SceneError::UnsupportedFormatVersion(2))
    ));
    assert!(
        matches!(SceneDocument::<()>::from_records(1, 1, vec![row(2, vec![])], limits),
        Err(SceneError::InvalidHighWaterMark { last_entity_id: 1, greatest }) if greatest == id(2))
    );
    assert!(
        matches!(SceneDocument::<()>::from_records(1, 2, vec![row(2, vec![]),row(2, vec![])], limits),
        Err(SceneError::DuplicateEntity(entity)) if entity == id(2))
    );
    assert!(
        matches!(SceneDocument::from_records(1, 2, vec![row(2, vec![record("demo.a", 0, ())])], limits),
        Err(SceneError::InvalidComponentVersion { entity, key }) if entity == id(2) && key.as_str() == "demo.a")
    );
    assert!(matches!(SceneDocument::from_records(1, 2,
        vec![row(2, vec![record("demo.a", 2, ()), record("demo.a", 1, ())])], limits),
        Err(SceneError::DuplicateComponent { entity, key }) if entity == id(2) && key.as_str() == "demo.a"));
}

#[test]
fn component_edits_preserve_other_records_and_return_owned_values() {
    let mut doc = SceneDocument::new();
    let a = doc.create_entity().unwrap();
    let b = doc.create_entity().unwrap();
    let key = ComponentKey::new("demo.health").unwrap();
    assert!(doc.entity(id(3)).is_none());
    assert!(doc.remove_entity(id(3)).is_none());
    assert!(doc.component(a, &key).unwrap().is_none());
    assert!(doc.payload_mut(a, &key).unwrap().is_none());
    assert!(doc.remove_component(a, &key).unwrap().is_none());
    assert!(matches!(
        doc.component(id(3), &key),
        Err(SceneError::MissingEntity(_))
    ));
    assert!(matches!(
        doc.payload_mut(id(3), &key),
        Err(SceneError::MissingEntity(_))
    ));
    assert!(matches!(
        doc.remove_component(id(3), &key),
        Err(SceneError::MissingEntity(_))
    ));
    assert!(matches!(
        doc.add_component(id(3), record("demo.health", 1, 1)),
        Err(SceneError::MissingEntity(_))
    ));
    doc.add_component(a, record("demo.health", 3, 10)).unwrap();
    doc.add_component(b, record("demo.health", 2, 30)).unwrap();
    assert!(matches!(
        doc.add_component(a, record("demo.health", 4, 2)),
        Err(SceneError::DuplicateComponent { .. })
    ));
    assert!(matches!(
        doc.add_component(a, record("demo.armor", 0, 5)),
        Err(SceneError::InvalidComponentVersion { .. })
    ));
    *doc.payload_mut(a, &key).unwrap().unwrap() = 20;
    let edited = doc.component(a, &key).unwrap().unwrap();
    assert_eq!((edited.version, edited.payload), (3, 20));
    let removed = doc.remove_component(a, &key).unwrap().unwrap();
    assert_eq!((removed.version, removed.payload), (3, 20));
    assert_eq!(doc.component(b, &key).unwrap().unwrap().payload, 30);
    assert_eq!(doc.total_components(), 1);
    assert_eq!(doc.remove_entity(b).unwrap().components[0].payload, 30);
    assert_eq!(doc.total_components(), 0);
}

#[test]
fn limit_boundaries_apply_to_construction_and_every_edit() {
    let limits = SceneLimits {
        entities: 2,
        components_per_entity: 2,
        total_components: 3,
    };
    let keys = || vec![record("demo.a", 1, ()), record("demo.b", 1, ())];
    let mut doc = SceneDocument::from_records(
        1,
        2,
        vec![row(1, keys()), row(2, vec![record("demo.a", 1, ())])],
        limits,
    )
    .unwrap();
    assert_eq!(doc.total_components(), 3);
    assert!(matches!(
        doc.create_entity(),
        Err(SceneError::LimitExceeded {
            limit: SceneLimit::Entities,
            ..
        })
    ));
    assert!(matches!(doc.add_component(id(1), record("demo.c", 1, ())),
        Err(SceneError::LimitExceeded { limit: SceneLimit::ComponentsPerEntity, entity: Some(entity), .. }) if entity == id(1)));
    assert!(matches!(
        doc.add_component(id(2), record("demo.c", 1, ())),
        Err(SceneError::LimitExceeded {
            limit: SceneLimit::TotalComponents,
            ..
        })
    ));
    assert_eq!(doc.total_components(), 3);
    assert_eq!(doc.last_entity_id(), 2);
    doc.remove_entity(id(1)).unwrap();
    assert_eq!(doc.create_entity().unwrap(), id(3));
    doc.add_component(id(3), record("demo.a", 1, ())).unwrap();
    assert_eq!(doc.total_components(), 2);

    assert!(matches!(
        SceneDocument::<()>::from_records(
            1,
            3,
            vec![row(1, vec![]), row(2, vec![]), row(3, vec![])],
            limits
        ),
        Err(SceneError::LimitExceeded {
            limit: SceneLimit::Entities,
            ..
        })
    ));
    let mut over = keys();
    over.push(record("demo.c", 1, ()));
    assert!(matches!(
        SceneDocument::from_records(1, 1, vec![row(1, over)], limits),
        Err(SceneError::LimitExceeded {
            limit: SceneLimit::ComponentsPerEntity,
            ..
        })
    ));
    assert!(matches!(
        SceneDocument::from_records(1, 2, vec![row(1, keys()), row(2, keys())], limits),
        Err(SceneError::LimitExceeded {
            limit: SceneLimit::TotalComponents,
            ..
        })
    ));
    assert!(matches!(
        check_total(usize::MAX, 1, limits),
        Err(SceneError::ComponentCountOverflow)
    ));
}

#[test]
fn capacity_failures_leave_id_counter_and_records_unchanged() {
    let mut doc = SceneDocument::new();
    let first = doc.create_entity().unwrap();
    doc.add_component(first, record("demo.a", 2, 11)).unwrap();
    let error = doc.create_entity_with_reserve(usize::MAX).unwrap_err();
    assert!(matches!(error, SceneError::ReservationFailed(_)));
    assert!(std::error::Error::source(&error).is_some());
    assert_eq!(doc.last_entity_id(), 1);
    assert_eq!(doc.entities().len(), 1);
    assert!(matches!(
        doc.add_component_with_reserve(first, record("demo.b", 1, 22), usize::MAX),
        Err(SceneError::ReservationFailed(_))
    ));
    assert_eq!(doc.total_components(), 1);
    assert_eq!(doc.entity(first).unwrap().components[0].payload, 11);
    assert_eq!(doc.create_entity().unwrap(), id(2));
}

#[test]
fn owning_payloads_drop_once_and_rejected_payloads_are_consumed() {
    use std::cell::Cell;
    struct Owned<'a> {
        count: &'a Cell<usize>,
        text: String,
    }
    impl Drop for Owned<'_> {
        fn drop(&mut self) {
            self.count.set(self.count.get() + 1);
        }
    }
    let drops = Cell::new(0);
    let owned = |text: &str| Owned {
        count: &drops,
        text: text.into(),
    };
    let mut doc = SceneDocument::from_records(
        1,
        3,
        vec![row(
            3,
            vec![
                record("demo.z", 2, owned("z")),
                record("demo.a", 3, owned("a")),
            ],
        )],
        SceneLimits::default(),
    )
    .unwrap();
    let a = ComponentKey::new("demo.a").unwrap();
    assert!(matches!(
        doc.add_component(id(3), record("demo.a", 1, owned("reject"))),
        Err(SceneError::DuplicateComponent { .. })
    ));
    assert_eq!(drops.get(), 1);
    let removed = doc.remove_component(id(3), &a).unwrap().unwrap();
    assert_eq!((removed.version, removed.payload.text.as_str()), (3, "a"));
    assert_eq!(drops.get(), 1);
    drop(removed);
    let remaining = doc.remove_entity(id(3)).unwrap();
    assert_eq!(remaining.components[0].payload.text, "z");
    assert_eq!(drops.get(), 2);
    drop(remaining);
    assert_eq!(drops.get(), 3);
    let rejected = SceneDocument::from_records(
        1,
        1,
        vec![row(
            1,
            vec![
                record("demo.a", 0, owned("bad version")),
                record("demo.b", 1, owned("other")),
            ],
        )],
        SceneLimits::default(),
    );
    assert!(matches!(
        rejected,
        Err(SceneError::InvalidComponentVersion { .. })
    ));
    assert_eq!(drops.get(), 5);
}

#[test]
fn ten_plus_components_are_canonical_across_input_orders() {
    let build = |reverse: bool| {
        let mut components: Vec<_> = (0..12)
            .map(|i| record(&format!("demo.k{i:02}"), i + 1, i * 10))
            .collect();
        if reverse {
            components.reverse();
        }
        let mut entities = vec![
            row(2, vec![record("demo.k00", 20, 100)]),
            row(9, components),
        ];
        if reverse {
            entities.reverse();
        }
        SceneDocument::from_records(1, 16, entities, SceneLimits::default()).unwrap()
    };
    let first = build(false);
    let second = build(true);
    assert_eq!(first.total_components(), 13);
    assert_eq!(second.last_entity_id(), 16);
    assert_eq!(first.entities()[1].components.len(), 12);
    for (a, b) in first.entities().iter().zip(second.entities()) {
        assert_eq!(a.id, b.id);
        for (a, b) in a.components.iter().zip(&b.components) {
            assert_eq!(
                (&a.key, a.version, a.payload),
                (&b.key, b.version, b.payload)
            );
        }
    }
}
