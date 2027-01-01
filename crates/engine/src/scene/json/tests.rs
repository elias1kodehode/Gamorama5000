use super::*;
use crate::scene::{ComponentKey, ComponentRecord, SceneEntityId, SceneError, SceneLimit};

const EMPTY: &str = r#"{"format_version":1,"last_entity_id":0,"entities":[]}"#;
pub(super) const GOLDEN: &str = include_str!("../../../testdata/scene-v1.json");

fn parse(input: &str) -> Result<JsonSceneDocument, JsonSceneError> {
    parse_json(input.as_bytes(), JsonSceneLimits::default())
}

fn scene_with_payload(data: &str) -> String {
    format!(
        r#"{{"format_version":1,"last_entity_id":1,"entities":[{{"id":1,"components":[{{"key":"demo.value","version":1,"data":{data}}}]}}]}}"#
    )
}

#[test]
fn parses_empty_and_canonicalizes_sparse_authored_records() {
    let empty = parse(EMPTY).unwrap();
    assert_eq!(empty.last_entity_id(), 0);
    assert!(empty.entities().is_empty());
    let document = parse(
        r#"{
            "entities":[
                {"components":[], "id":4294967295},
                {"components":[
                    {"data":null,"version":4294967295,"key":"demo.z"},
                    {"data":true,"version":1,"key":"demo.a"}
                ],"id":7}
            ],
            "last_entity_id":4294967295,
            "format_version":1
        }"#,
    )
    .unwrap();
    let [first, last] = document.entities() else {
        panic!("expected exactly two authored rows");
    };
    assert_eq!(first.id.get(), 7);
    assert_eq!(last.id.get(), u32::MAX);
    assert_eq!(document.last_entity_id(), u32::MAX);
    assert!(last.components.is_empty());
    assert_eq!(first.components[0].key.as_str(), "demo.a");
    assert_eq!(first.components[0].payload, JsonValue::Bool(true));
    assert_eq!(first.components[1].key.as_str(), "demo.z");
    assert_eq!(first.components[1].version, u32::MAX);
    assert_eq!(first.components[1].payload, JsonValue::Null);
    assert_eq!(document.total_components(), 2);
}

#[test]
fn rejects_duplicate_properties_at_each_layer_including_escaped_names() {
    let candidates = [
        (
            EMPTY.replace(
                r#""format_version":1"#,
                r#""format_version":1,"format_versio\u006e":1"#,
            ),
            "format_version",
        ),
        (
            scene_with_payload("null").replace(r#""id":1"#, r#""id":1,"id":1"#),
            "id",
        ),
        (
            scene_with_payload("null").replace(r#""data":null"#, r#""data":null,"data":null"#),
            "data",
        ),
        (scene_with_payload(r#"{"x":0,"x":1}"#), "x"),
        (
            scene_with_payload(r#"[{"outer":[{"x":0,"\u0078":false}]}]"#),
            "x",
        ),
    ];
    for (input, expected) in candidates {
        match parse(&input).unwrap_err() {
            JsonSceneError::Parse {
                issue: JsonParseIssue::DuplicateProperty(key),
                source,
                ..
            } => {
                assert_eq!(key, expected);
                assert!(source.line() > 0);
                assert!(source.column() > 0);
            }
            error => panic!("wrong failure: {error}"),
        }
    }
}

#[test]
fn structural_unsigned_integers_reject_signed_fractional_exponent_and_oversized_tokens() {
    for (field, original) in [
        ("format_version", "1"),
        ("last_entity_id", "1"),
        ("id", "1"),
        ("version", "1"),
    ] {
        for token in [
            "-0",
            "-1",
            "1.0",
            "0.0",
            "1e0",
            "1E+0",
            "4294967296",
            "18446744073709551616",
            "\"1\"",
            "true",
            "null",
        ] {
            let input = scene_with_payload("null").replace(
                &format!("\"{field}\":{original}"),
                &format!("\"{field}\":{token}"),
            );
            let error = parse(&input).unwrap_err();
            assert!(
                matches!(
                    error,
                    JsonSceneError::Parse {
                        issue: JsonParseIssue::InvalidStructure,
                        location,
                        ..
                    } if location.field == Some(field)
                ),
                "{field} accepted or misclassified {token}"
            );
        }
    }
}

#[test]
fn count_limits_fail_at_the_excess_element_before_reading_its_value() {
    let first = r#"{"id":1,"components":[{"key":"demo.a","version":1,"data":null}]}"#;
    // The second entity and the second component start with valid tokens.
    // Each contains malformed JSON that would win if the seed decoded it.
    let malformed_row = format!(
        r#"{{"format_version":1,"last_entity_id":2,"entities":[{first},{{"id":2,"components":[{{"data":?}} )
    "#
    );
    let malformed_component =
        scene_with_payload("null").replace(r#""data":null}]"#, r#""data":null},{"data":?}]"#);
    let exact = SceneLimits {
        entities: 1,
        components_per_entity: 1,
        total_components: 1,
    };
    let chosen = |document| JsonSceneLimits {
        document,
        ..JsonSceneLimits::default()
    };
    assert!(parse_json(scene_with_payload("null").as_bytes(), chosen(exact)).is_ok());
    for (input, document, expected, entity_index, component_index) in [
        (malformed_row.as_str(), exact, SceneLimit::Entities, 1, None),
        (
            malformed_component.as_str(),
            exact,
            SceneLimit::ComponentsPerEntity,
            0,
            Some(1),
        ),
        (
            malformed_row.as_str(),
            SceneLimits {
                entities: 2,
                ..exact
            },
            SceneLimit::TotalComponents,
            1,
            Some(0),
        ),
    ] {
        let error = parse_json(input.as_bytes(), chosen(document)).unwrap_err();
        assert!(
            matches!(error,
                JsonSceneError::Parse {
                    issue: JsonParseIssue::CollectionLimit { limit, maximum: 1 },
                    location,
                    ..
                } if limit == expected && location.entity_index == Some(entity_index)
                    && location.component_index == component_index
            ),
            "{error:?}"
        );
    }
}

#[test]
fn parser_enforces_input_and_shared_container_depth() {
    let input = scene_with_payload(r#"[{"nested":[]},null]"#);
    let mut limits = JsonSceneLimits {
        max_input_bytes: input.len(),
        max_depth: 8,
        ..JsonSceneLimits::default()
    };
    assert!(parse_json(input.as_bytes(), limits).is_ok());
    limits.max_input_bytes -= 1;
    assert!(
        matches!(parse_json(input.as_bytes(), limits), Err(JsonSceneError::InputLimit {
        maximum, observed_at_least,
    }) if maximum + 1 == input.len() && observed_at_least == input.len())
    );
    limits.max_input_bytes += 1;
    limits.max_depth = 7;
    assert!(matches!(
        parse_json(input.as_bytes(), limits),
        Err(JsonSceneError::Parse {
            issue: JsonParseIssue::DepthLimit {
                maximum: 7,
                observed: 8
            },
            ..
        })
    ));
    limits.max_depth = JsonSceneLimits::MAX_DEPTH + 1;
    assert!(matches!(
        parse_json(input.as_bytes(), limits),
        Err(JsonSceneError::DepthConfiguration { .. })
    ));
}

#[test]
fn checked_document_remains_authoritative_for_authored_invariants() {
    let invalid_keys = scene_with_payload("null").replace("demo.value", "demo.NOT_VALID");
    assert!(matches!(
        parse(&invalid_keys),
        Err(JsonSceneError::Parse {
            issue: JsonParseIssue::InvalidComponentKey(_),
            ..
        })
    ));
    let unknown_version = EMPTY.replace(r#""format_version":1"#, r#""format_version":2"#);
    assert!(matches!(
        parse(&unknown_version),
        Err(JsonSceneError::Document(
            SceneError::UnsupportedFormatVersion(2)
        ))
    ));
    let invalid_version = scene_with_payload("null").replace(r#""version":1"#, r#""version":0"#);
    assert!(matches!(
        parse(&invalid_version),
        Err(JsonSceneError::Document(
            SceneError::InvalidComponentVersion { .. }
        ))
    ));
}

#[test]
fn rejects_malformed_utf8_trailing_content_and_wrong_structure() {
    for input in [
        "{",
        &format!("{EMPTY}null"),
        r#"{"format_version":1,"last_entity_id":0,"entities":[,]}"#,
        &scene_with_payload(r#""\uD800""#),
        &scene_with_payload("1e400"),
        &scene_with_payload("NaN"),
        &scene_with_payload("Infinity"),
    ] {
        assert!(
            matches!(
                parse(input),
                Err(JsonSceneError::Parse {
                    issue: JsonParseIssue::Malformed,
                    ..
                })
            ),
            "expected malformed JSON for {input:?}"
        );
    }
    let bad_utf8 = scene_with_payload("\"badX\"").replace('X', "§");
    let mut bytes = bad_utf8.into_bytes();
    let offset = bytes.iter().position(|&byte| byte == 0xc2).unwrap();
    bytes[offset] = 0xff;
    assert!(matches!(parse_json(&bytes, JsonSceneLimits::default()),
        Err(JsonSceneError::InvalidUtf8(error)) if error.valid_up_to() == offset));
    assert!(parse(&format!("{EMPTY} \t\r\n")).is_ok());

    for input in [
        "{}".to_owned(),
        "[]".to_owned(),
        EMPTY.replace(r#","entities":[]"#, ""),
        EMPTY.replace(r#""entities":[]"#, r#""extra":null,"entities":[]"#),
        scene_with_payload("null").replace(r#""id":1,"#, ""),
        scene_with_payload("null").replace(r#""components":"#, r#""extra":null,"components":"#),
        scene_with_payload("null").replace(r#","data":null"#, ""),
        scene_with_payload("null").replace(r#""data":"#, r#""extra":null,"data":"#),
        scene_with_payload("null").replace(r#""key":"demo.value","#, ""),
        scene_with_payload("null").replace(r#""version":1,"#, ""),
    ] {
        assert!(
            matches!(
                parse(&input),
                Err(JsonSceneError::Parse {
                    issue: JsonParseIssue::InvalidStructure,
                    ..
                })
            ),
            "expected invalid structure for {input:?}"
        );
    }
    assert!(single_payload(&parse(&scene_with_payload("null")).unwrap()).is_null());
}

#[test]
fn rejects_duplicate_records_and_invalid_high_water_mark_after_parsing() {
    let duplicate_entities = r#"{"format_version":1,"last_entity_id":1,"entities":[
        {"id":1,"components":[]},{"id":1,"components":[]}]}"#;
    assert!(matches!(
        parse(duplicate_entities),
        Err(JsonSceneError::Document(SceneError::DuplicateEntity(_)))
    ));
    let duplicate_components = scene_with_payload("null").replace(
        r#""data":null}]"#,
        r#""data":null},{"data":5,"key":"demo.value","version":1}]"#,
    );
    assert!(matches!(
        parse(&duplicate_components),
        Err(JsonSceneError::Document(
            SceneError::DuplicateComponent { .. }
        ))
    ));
    let too_low =
        scene_with_payload("null").replace(r#""last_entity_id":1"#, r#""last_entity_id":0"#);
    assert!(
        matches!(parse(&too_low), Err(JsonSceneError::Document(SceneError::InvalidHighWaterMark {
        last_entity_id: 0, greatest,
    })) if greatest.get() == 1)
    );
    let zero = scene_with_payload("null").replace(r#""id":1"#, r#""id":0"#);
    assert!(matches!(
        parse(&zero),
        Err(JsonSceneError::Parse {
            issue: JsonParseIssue::InvalidEntityId(_),
            ..
        })
    ));
}

fn single_payload(document: &JsonSceneDocument) -> &JsonValue {
    &document.entities()[0].components[0].payload
}

#[test]
fn supported_payload_integers_and_fractional_tokens_keep_their_representation() {
    let document = parse(&scene_with_payload(
        "[-9223372036854775808,9223372036854775807,18446744073709551615,18446744073709551616,1.25,1e0,-0]",
    )).unwrap();
    let encoded = encode_json(&document, JsonSceneLimits::default()).unwrap();
    let decoded = parse_json(&encoded, JsonSceneLimits::default()).unwrap();
    for instance in [&document, &decoded] {
        let values = single_payload(instance).as_array().unwrap();
        assert_eq!(values[0].as_i64(), Some(i64::MIN));
        assert_eq!(values[1].as_i64(), Some(i64::MAX));
        assert_eq!(values[2].as_u64(), Some(u64::MAX));
        assert_eq!(values[3].as_u64(), None);
        assert_eq!(
            values[3].as_f64().unwrap().to_bits(),
            (2.0_f64.powi(64)).to_bits()
        );
        assert_eq!(values[4].as_f64().unwrap().to_bits(), 1.25_f64.to_bits());
        assert_eq!(values[5].as_u64(), None);
        assert_eq!(values[5].as_f64().unwrap().to_bits(), 1.0_f64.to_bits());
        assert_eq!(values[6].as_f64().unwrap().to_bits(), (-0.0_f64).to_bits());
    }
}

#[test]
fn supported_f64_values_round_trip_bitwise_including_subnormals() {
    let floats = [
        1.5777777777770001_f64,
        f64::from_bits(0x3ff0_0000_0000_0001),
        f64::from_bits(0x0010_0000_0000_0001),
        f64::from_bits(0x000f_ffff_ffff_ffff),
        f64::from_bits(1),
        f64::from_bits(0x8000_0000_0000_0001),
        f64::MIN_POSITIVE,
        f64::MAX,
        -f64::MAX,
        0.0,
        -0.0,
    ];
    let mut document = JsonSceneDocument::new();
    let entity = document.create_entity().unwrap();
    document
        .add_component(
            entity,
            ComponentRecord {
                key: ComponentKey::new("demo.floats").unwrap(),
                version: 1,
                payload: JsonValue::Array(
                    floats
                        .into_iter()
                        .map(|value| JsonValue::Number(JsonNumber::from_f64(value).unwrap()))
                        .collect(),
                ),
            },
        )
        .unwrap();
    let limits = JsonSceneLimits::default();
    let bytes = encode_json(&document, limits).unwrap();
    let reloaded = parse_json(&bytes, limits).unwrap();
    let actual = single_payload(&reloaded).as_array().unwrap();
    assert_eq!(actual.len(), floats.len());
    for (value, expected) in actual.iter().zip(floats) {
        assert_eq!(
            value.as_f64().unwrap().to_bits(),
            expected.to_bits(),
            "{expected}"
        );
    }
    assert_eq!(encode_json(&reloaded, limits).unwrap(), bytes);
    assert!(JsonNumber::from_f64(f64::NAN).is_none());
    assert!(JsonNumber::from_f64(f64::INFINITY).is_none());
}

#[test]
fn maximum_depth_is_shared_by_parser_and_writer_for_programmatic_payloads() {
    // Five structural containers precede the payload.
    let count = JsonSceneLimits::MAX_DEPTH - COMPONENT_DEPTH;
    let limits = JsonSceneLimits {
        max_depth: JsonSceneLimits::MAX_DEPTH,
        ..JsonSceneLimits::default()
    };
    let mut document = JsonSceneDocument::new();
    let entity = document.create_entity().unwrap();
    let key = ComponentKey::new("demo.deep").unwrap();
    let nested = |levels| {
        (0..levels).fold(JsonValue::Null, |value, level| {
            if level % 2 == 0 {
                JsonValue::Array(vec![value])
            } else {
                JsonValue::Object([("child".to_owned(), value)].into_iter().collect())
            }
        })
    };
    document
        .add_component(
            entity,
            ComponentRecord {
                key: key.clone(),
                version: 1,
                payload: nested(count),
            },
        )
        .unwrap();
    let accepted = encode_json(&document, limits).unwrap();
    assert_eq!(parse_json(&accepted, limits).unwrap().total_components(), 1);
    let smaller = JsonSceneLimits {
        max_depth: limits.max_depth - 1,
        ..limits
    };
    assert!(
        matches!(parse_json(&accepted, smaller), Err(JsonSceneError::Parse {
        issue: JsonParseIssue::DepthLimit { maximum, observed }, ..
    }) if maximum == smaller.max_depth && observed == limits.max_depth)
    );
    *document.payload_mut(entity, &key).unwrap().unwrap() = nested(count + 1);
    assert!(
        matches!(encode_json(&document, limits), Err(JsonSceneError::OutputDepth {
        maximum, observed, entity: Some(reported),
    }) if maximum == limits.max_depth && observed == maximum + 1 && reported == entity)
    );

    let deep_malformed = scene_with_payload(&format!("{}?", "[".repeat(512)));
    assert!(
        matches!(parse_json(deep_malformed.as_bytes(), limits), Err(JsonSceneError::Parse {
        issue: JsonParseIssue::DepthLimit { maximum, observed }, ..
    }) if maximum == limits.max_depth && observed == maximum + 1)
    );
}

#[test]
fn large_bounded_payloads_decode_and_output_limit_includes_newline() {
    let input = scene_with_payload(&format!(
        "[\"{}\",{}null]",
        "é".repeat(32_768),
        "true,".repeat(8_192)
    ));
    let document = parse(&input).unwrap();
    let data = single_payload(&document).as_array().unwrap();
    assert_eq!(data[0].as_str().unwrap().len(), 65_536);
    assert_eq!(data.len(), 8_194);
    assert_eq!(data.last(), Some(&JsonValue::Null));
    let limits = JsonSceneLimits::default();
    let encoded = encode_json(&document, limits).unwrap();
    assert_eq!(encoded.last(), Some(&b'\n'));
    let exact = JsonSceneLimits {
        max_output_bytes: encoded.len(),
        ..limits
    };
    assert_eq!(encode_json(&document, exact).unwrap(), encoded);
    assert!(
        matches!(encode_json(&document, JsonSceneLimits { max_output_bytes: encoded.len() - 1, ..limits }),
        Err(JsonSceneError::OutputLimit { observed_at_least, .. }) if observed_at_least == encoded.len())
    );
}

#[test]
fn golden_bytes_are_stable_for_equivalent_input_and_programmatic_object_order() {
    // Checkouts may translate the tracked fixture's line endings.
    let expected = GOLDEN.replace("\r\n", "\n");
    let limits = JsonSceneLimits::default();
    let document = parse(GOLDEN).unwrap();
    let player = document.entity(SceneEntityId::new(1).unwrap()).unwrap();
    assert_eq!(player.components[0].key.as_str(), "demo.health");
    assert_eq!(player.components[0].payload["initial"].as_u64(), Some(100));
    assert_eq!(player.components[1].payload["target"].as_u64(), Some(3));
    assert!(player.components[2].payload.is_null());
    let name = document.entity(SceneEntityId::new(3).unwrap()).unwrap();
    assert_eq!(name.components[1].payload.as_str(), Some("Spiller 🧭"));
    assert_eq!(document.last_entity_id(), 9);
    assert_eq!(encode_json(&document, limits).unwrap(), expected.as_bytes());
    assert_eq!(
        encode_json(&parse(&expected).unwrap(), limits).unwrap(),
        expected.as_bytes()
    );

    let shuffled = parse(
        r#"{"entities":[
        {"components":[{"data":"Spiller 🧭","version":1,"key":"demo.name"},
                       {"version":1,"key":"demo.link","data":{"target":1}}],"id":3},
        {"components":[{"key":"demo.marker","data":null,"version":1},
                       {"data":{"target":3},"key":"demo.link","version":1},
                       {"version":1,"key":"demo.health","data":{"initial":100}}],"id":1}
    ],"last_entity_id":9,"format_version":1}"#,
    )
    .unwrap();
    assert_eq!(encode_json(&shuffled, limits).unwrap(), expected.as_bytes());

    let payload_before = r#"{"z":[2,1,0,{"z":true,"a":"ø"}],"a":{"y":null,"b":4}}"#;
    let payload_after = r#"{"a":{"b":4,"y":null},"z":[2,1,0,{"a":"\u00f8","z":true}]}"#;
    let mut altered = parse(&scene_with_payload(payload_before)).unwrap();
    let expected =
        encode_json(&parse(&scene_with_payload(payload_after)).unwrap(), limits).unwrap();
    assert_eq!(encode_json(&altered, limits).unwrap(), expected);
    let mut nested = serde_json::Map::new();
    nested.insert("z".to_owned(), JsonValue::Bool(true));
    nested.insert("a".to_owned(), JsonValue::from("ø"));
    println!(
        "programmatic payload key order: {:?}",
        nested.keys().collect::<Vec<_>>()
    );
    *altered
        .payload_mut(
            SceneEntityId::new(1).unwrap(),
            &ComponentKey::new("demo.value").unwrap(),
        )
        .unwrap()
        .unwrap()
        .get_mut("z")
        .unwrap() = JsonValue::Array(vec![
        2.into(),
        1.into(),
        0.into(),
        JsonValue::Object(nested),
    ]);
    assert_eq!(encode_json(&altered, limits).unwrap(), expected);
    let round_trip = parse_json(&expected, limits).unwrap();
    let array = single_payload(&round_trip)["z"].as_array().unwrap();
    assert_eq!(
        array[..3],
        [JsonValue::from(2), JsonValue::from(1), JsonValue::from(0)]
    );
}

#[test]
fn maximum_ids_survive_byte_round_trip() {
    let input = r#"{"format_version":1,"last_entity_id":4294967295,"entities":[
        {"id":4294967295,"components":[{"key":"demo.marker","version":1,"data":null}]}]}"#;
    let document = parse(input).unwrap();
    let bytes = encode_json(&document, JsonSceneLimits::default()).unwrap();
    let decoded = parse_json(&bytes, JsonSceneLimits::default()).unwrap();
    assert_eq!(decoded.last_entity_id(), u32::MAX);
    assert_eq!(decoded.entities()[0].id.get(), u32::MAX);
    assert_eq!(single_payload(&decoded), &JsonValue::Null);
}

#[test]
fn unified_arbitrary_precision_is_rejected_before_payload_deserialization() {
    let limits = JsonSceneLimits::default();
    let candidate =
        scene_with_payload(r#"{"$serde_json::private::Number":"ordinary object","x":1}"#);
    let parsed = parse(&candidate);
    if JsonNumber::from_u128(u128::MAX).is_some() {
        println!("arbitrary_precision enabled: rejected before reading or writing a scene");
        assert!(matches!(
            parsed,
            Err(JsonSceneError::UnsupportedNumberConfiguration)
        ));
        assert!(matches!(
            encode_json(&JsonSceneDocument::new(), limits),
            Err(JsonSceneError::UnsupportedNumberConfiguration)
        ));
        let scratch = super::file::tests::Scratch::new();
        let path = scratch.path("feature-unification.json");
        assert!(
            matches!(read_json(&path, limits), Err(JsonSceneError::AtPath { source, .. })
            if matches!(*source, JsonSceneError::UnsupportedNumberConfiguration))
        );
        assert!(
            matches!(write_json(&path, &JsonSceneDocument::new(), limits),
            Err(JsonSceneError::AtPath { source, .. }) if matches!(*source, JsonSceneError::UnsupportedNumberConfiguration))
        );
        assert!(!path.exists());
    } else {
        let document = parsed.unwrap();
        assert_eq!(
            single_payload(&document)["$serde_json::private::Number"].as_str(),
            Some("ordinary object")
        );
        assert_eq!(single_payload(&document)["x"].as_u64(), Some(1));
    }
}

#[test]
fn compact_encoding_is_deterministic_bounded_and_round_trips() {
    use super::encode_json_compact;

    let limits = JsonSceneLimits::default();
    let input = r#"{
        "format_version": 1,
        "last_entity_id": 2,
        "entities": [
            {"id": 2, "components": [{"key": "demo.tag", "version": 1, "data": {"b": 2, "a": 1}}]},
            {"id": 1, "components": [{"key": "demo.tag", "version": 1, "data": {"z": true, "m": "ok"}}]}
        ]
    }"#;
    let doc = parse(input).unwrap();
    let compact1 = encode_json_compact(&doc, limits).unwrap();
    assert!(!compact1.contains(&b'\n'));
    let reparsed = parse_json(&compact1, limits).unwrap();
    let compact2 = encode_json_compact(&reparsed, limits).unwrap();
    assert_eq!(compact1, compact2);
    assert_eq!(
        std::str::from_utf8(&compact1).unwrap(),
        r#"{"format_version":1,"last_entity_id":2,"entities":[{"id":1,"components":[{"key":"demo.tag","version":1,"data":{"m":"ok","z":true}}]},{"id":2,"components":[{"key":"demo.tag","version":1,"data":{"a":1,"b":2}}]}]}"#
    );

    assert!(matches!(
        encode_json_compact(
            &doc,
            JsonSceneLimits {
                max_output_bytes: compact1.len() - 1,
                ..limits
            }
        ),
        Err(JsonSceneError::OutputLimit { .. })
    ));
}

#[test]
fn bidirectional_scene_codecs_round_trip_entities_and_references() {
    use crate::ecs::Entity;
    use crate::scene::{
        DecodeError, EncodeError, SceneCodecErrorKind, SceneCodecs, SceneEncodeError, SceneLimits,
        instantiate,
    };

    #[derive(Debug, PartialEq, Eq)]
    struct Score(u64);
    #[derive(Debug, PartialEq, Eq)]
    struct Link(Entity);

    let mut codecs = SceneCodecs::<JsonValue>::new();
    codecs
        .register_bidirectional::<Score>(
            ComponentKey::new("demo.score").unwrap(),
            1,
            |v, _| {
                v.as_u64()
                    .map(Score)
                    .ok_or_else(|| DecodeError::invalid_payload("expected u64"))
            },
            |s, _| Ok(JsonValue::from(s.0)),
        )
        .unwrap();
    codecs
        .register_bidirectional::<Link>(
            ComponentKey::new("demo.link").unwrap(),
            1,
            |v, resolver| {
                let raw = v
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .and_then(|n| SceneEntityId::new(n).ok())
                    .ok_or_else(|| DecodeError::invalid_payload("expected scene entity id"))?;
                Ok(Link(resolver.require(raw)?))
            },
            |link, encoder| Ok(JsonValue::from(encoder.require(link.0)?.get())),
        )
        .unwrap();

    let source = br#"{
        "format_version": 1,
        "last_entity_id": 4,
        "entities": [
            {"id": 1, "components": [
                {"key": "demo.link", "version": 1, "data": 3},
                {"key": "demo.score", "version": 1, "data": 10}
            ]},
            {"id": 3, "components": [
                {"key": "demo.score", "version": 1, "data": 25}
            ]}
        ]
    }"#;
    let limits = JsonSceneLimits::default();
    let doc = parse_json(source, limits).unwrap();
    let mut inst = instantiate(&doc, &codecs).unwrap();
    let e1 = inst.resolve(SceneEntityId::new(1).unwrap()).unwrap();
    inst.world_mut().get_mut::<Score>(e1).unwrap().unwrap().0 = 99;

    let captured = codecs
        .encode_instance(&inst, SceneLimits::default())
        .unwrap();
    assert_eq!(captured.last_entity_id(), 4);
    let bytes1 = encode_json(&captured, limits).unwrap();
    let reparsed = parse_json(&bytes1, limits).unwrap();
    assert_eq!(encode_json(&reparsed, limits).unwrap(), bytes1);

    let reinst = instantiate(&reparsed, &codecs).unwrap();
    let r1 = reinst.resolve(SceneEntityId::new(1).unwrap()).unwrap();
    let r3 = reinst.resolve(SceneEntityId::new(3).unwrap()).unwrap();
    assert_eq!(reinst.world().get::<Score>(r1).unwrap(), Some(&Score(99)));
    assert_eq!(reinst.world().get::<Link>(r1).unwrap(), Some(&Link(r3)));

    // Despawning target makes Link point to an unmapped runtime entity and fails encoding cleanly.
    let e3 = inst.resolve(SceneEntityId::new(3).unwrap()).unwrap();
    inst.world_mut().despawn(e3).unwrap();
    assert!(matches!(
        codecs.encode_instance(&inst, SceneLimits::default()),
        Err(SceneEncodeError::Codec(err))
            if matches!(
                err.kind,
                SceneCodecErrorKind::Encode(EncodeError::UnmappedReference(_))
            )
    ));
}

#[test]
fn json_map_reexport_constructs_bidirectional_object_payloads() {
    use super::JsonMap;

    let mut map = JsonMap::new();
    map.insert("kind".into(), JsonValue::String("bumper".into()));
    map.insert("score".into(), JsonValue::from(100_u64));
    let payload = JsonValue::Object(map);

    let mut doc = JsonSceneDocument::new();
    let entity = doc.create_entity().unwrap();
    doc.add_component(
        entity,
        ComponentRecord {
            key: ComponentKey::new("demo.visual").unwrap(),
            version: 1,
            payload,
        },
    )
    .unwrap();
    let bytes = encode_json(&doc, JsonSceneLimits::default()).unwrap();
    let parsed = parse_json(&bytes, JsonSceneLimits::default()).unwrap();
    assert_eq!(single_payload(&parsed)["kind"].as_str(), Some("bumper"));
    assert_eq!(single_payload(&parsed)["score"].as_u64(), Some(100));
}
