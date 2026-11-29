use std::time::Instant;

use super::*;
use crate::scene::{ComponentKey, ComponentRecord};

struct Health(u32);
struct Marker;
struct Position(u32);

#[test]
#[ignore = "bounded release-mode storage and timing observation"]
fn observe_staged_loads() {
    let health = ComponentKey::new("observation.health").unwrap();
    let marker = ComponentKey::new("observation.marker").unwrap();
    let position = ComponentKey::new("observation.position").unwrap();
    let mut codecs = SceneCodecs::new();
    codecs
        .register::<Health>(health.clone(), 1, |value: &u32, _| Ok(Health(*value)))
        .unwrap();
    codecs
        .register::<Marker>(marker.clone(), 1, |_, _| Ok(Marker))
        .unwrap();
    codecs
        .register::<Position>(position.clone(), 1, |value: &u32, _| Ok(Position(*value)))
        .unwrap();

    for count in [1_000, 10_000] {
        for mixed in [false, true] {
            let mut document = SceneDocument::new();
            for value in 1..=count {
                let authored = document.create_entity().unwrap();
                for (key, enabled) in [
                    (&health, !mixed || value % 2 == 0),
                    (&marker, !mixed || value % 3 == 0),
                    (&position, true),
                ] {
                    if enabled {
                        document
                            .add_component(
                                authored,
                                ComponentRecord {
                                    key: key.clone(),
                                    version: 1,
                                    payload: value,
                                },
                            )
                            .unwrap();
                    }
                }
            }

            drop(instantiate(&document, &codecs).unwrap());
            let mut timings_ms = Vec::new();
            let mut diagnostics = None;
            for _ in 0..3 {
                let start = Instant::now();
                let instance = instantiate(&document, &codecs).unwrap();
                let elapsed = start.elapsed();
                timings_ms.push(elapsed.as_secs_f64() * 1_000.0);
                let actual = instance.world().diagnostics();
                assert_eq!(instance.binding_count(), count as usize);
                assert_eq!(actual.live_entities, count as usize);
                let mut reconstructed = 0;
                for value in 1..=count {
                    let entity = instance
                        .resolve(SceneEntityId::new(value).unwrap())
                        .unwrap();
                    let stored_position = instance.world().get::<Position>(entity).unwrap();
                    let stored_health = instance.world().get::<Health>(entity).unwrap();
                    let stored_marker = instance.world().get::<Marker>(entity).unwrap();
                    assert_eq!(stored_position.map(|position| position.0), Some(value));
                    assert_eq!(
                        stored_health.map(|health| health.0),
                        (!mixed || value % 2 == 0).then_some(value)
                    );
                    assert_eq!(stored_marker.is_some(), !mixed || value % 3 == 0);
                    reconstructed += 1
                        + usize::from(stored_health.is_some())
                        + usize::from(stored_marker.is_some());
                }
                assert_eq!(reconstructed, document.total_components());
                if let Some(previous) = diagnostics {
                    assert_eq!(actual, previous);
                }
                diagnostics = Some(actual);
            }
            let actual = diagnostics.unwrap();
            let kind = if mixed { "mixed" } else { "common" };
            println!(
                "{kind}, authored={} entities / {} components, reconstructed={} entities / {} components, ms={timings_ms:.3?}, reserved_total={} bytes",
                document.entities().len(),
                document.total_components(),
                actual.live_entities,
                document.total_components(),
                actual.reserved.total(),
            );
            println!("{actual:?}");
        }
    }
}
