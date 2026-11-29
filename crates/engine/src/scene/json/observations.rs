use std::time::Instant;

use super::*;
use crate::scene::{
    ComponentKey, ComponentRecord, DecodeError, SceneCodecs, SceneEntity, SceneEntityId,
    SceneInstance, instantiate,
};

struct Health(u64);
struct Label(String);
struct Marker;

#[test]
#[ignore = "bounded release-mode scene parsing and saving observation"]
fn observe_json_scenes() {
    let limits = JsonSceneLimits::default();
    let health = ComponentKey::new("observation.health").unwrap();
    let label = ComponentKey::new("observation.label").unwrap();
    let marker = ComponentKey::new("observation.marker").unwrap();
    let mut codecs = SceneCodecs::<JsonValue>::new();
    codecs
        .register::<Health>(health.clone(), 1, |value, _| {
            value
                .as_u64()
                .map(Health)
                .ok_or_else(|| DecodeError::invalid_payload("expected health"))
        })
        .unwrap();
    codecs
        .register::<Label>(label.clone(), 1, |value, _| {
            value
                .as_str()
                .map(|label| Label(label.to_owned()))
                .ok_or_else(|| DecodeError::invalid_payload("expected label"))
        })
        .unwrap();
    codecs
        .register::<Marker>(marker.clone(), 1, |value, _| {
            value
                .is_null()
                .then_some(Marker)
                .ok_or_else(|| DecodeError::invalid_payload("expected a marker"))
        })
        .unwrap();

    for count in [1_000, 10_000] {
        let mut document = JsonSceneDocument::new();
        for index in 1..=count {
            let entity = document.create_entity().unwrap();
            for (key, payload) in [
                (&health, Some(JsonValue::from(index))),
                (
                    &label,
                    (index % 3 == 0).then(|| JsonValue::from(format!("entity {index}"))),
                ),
                (&marker, (index % 7 == 0).then_some(JsonValue::Null)),
            ] {
                if let Some(payload) = payload {
                    document
                        .add_component(
                            entity,
                            ComponentRecord {
                                key: key.clone(),
                                version: 1,
                                payload,
                            },
                        )
                        .unwrap();
                }
            }
        }
        let fixture = encode_json(&document, limits).unwrap();
        let mut trials = Vec::new();
        let mut document_storage = None;
        for run in 0..4 {
            let start = Instant::now();
            let parsed = parse_json(&fixture, limits).unwrap();
            let parse_time = start.elapsed();

            let start = Instant::now();
            let encoded = encode_json(&parsed, limits).unwrap();
            let encode_time = start.elapsed();

            let start = Instant::now();
            let loaded = instantiate(&parsed, &codecs).unwrap();
            let instantiate_time = start.elapsed();

            let start = Instant::now();
            let combined_doc = parse_json(&fixture, limits).unwrap();
            let combined_load = instantiate(&combined_doc, &codecs).unwrap();
            let combined_time = start.elapsed();

            if run != 0 {
                trials.push(
                    [parse_time, encode_time, instantiate_time, combined_time]
                        .map(|duration| duration.as_secs_f64() * 1000.0),
                );
            }
            assert_eq!(encoded, fixture);
            assert_eq!(parsed.last_entity_id(), count);
            assert_eq!(parsed.total_components(), document.total_components());
            for instance in [&loaded, &combined_load] {
                verify(instance, count);
            }
            let observed = (
                size_of_val(parsed.entities()),
                parsed
                    .entities()
                    .iter()
                    .map(|entity| {
                        entity.components.capacity() * size_of::<ComponentRecord<JsonValue>>()
                    })
                    .sum::<usize>(),
                parsed
                    .entities()
                    .iter()
                    .flat_map(|entity| &entity.components)
                    .filter_map(|record| match &record.payload {
                        JsonValue::String(value) => Some(value.capacity()),
                        _ => None,
                    })
                    .sum::<usize>(),
            );
            if let Some(previous) = document_storage {
                assert_eq!(previous, observed);
            }
            document_storage = Some(observed);
        }
        let (entity_records, reserved_components, reserved_strings) = document_storage.unwrap();
        assert_eq!(
            entity_records,
            count as usize * size_of::<SceneEntity<JsonValue>>()
        );
        println!(
            "{count} entities, {} records, {} encoded bytes; trial ms [parse, encode, instantiate, parse+instantiate]: {trials:.3?}",
            document.total_components(),
            fixture.len(),
        );
        println!(
            "document storage subset (bytes): live entity records={entity_records}, reserved component vectors={reserved_components}, reserved payload string bytes={reserved_strings}"
        );
    }
}

fn verify(instance: &SceneInstance, count: u32) {
    assert_eq!(instance.binding_count(), count as usize);
    assert_eq!(instance.world().diagnostics().live_entities, count as usize);
    for index in 1..=count {
        let entity = instance
            .resolve(SceneEntityId::new(index).unwrap())
            .unwrap();
        assert_eq!(
            instance.world().get::<Health>(entity).unwrap().unwrap().0,
            u64::from(index)
        );
        let label = instance.world().get::<Label>(entity).unwrap();
        assert_eq!(
            label.map(|label| label.0.as_str()),
            (index % 3 == 0)
                .then(|| format!("entity {index}"))
                .as_deref()
        );
        assert_eq!(
            instance.world().get::<Marker>(entity).unwrap().is_some(),
            index % 7 == 0
        );
    }
}
