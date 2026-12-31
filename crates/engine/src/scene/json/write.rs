use std::io::{self, Write};

use serde::ser::{Error, Serialize, SerializeMap, SerializeStruct, Serializer};

use super::{
    COMPONENT_DEPTH, COMPONENTS_DEPTH, ENTITIES_DEPTH, ENTITY_DEPTH, JsonSceneDocument,
    JsonSceneError, JsonSceneLimits, JsonValue, ROOT_DEPTH,
};
use crate::scene::{ComponentRecord, SceneEntity, SceneEntityId, SceneError, SceneLimit};

/// Encode the authored document as deterministic, pretty UTF-8 JSON with a newline.
pub fn encode_json(
    document: &JsonSceneDocument,
    limits: JsonSceneLimits,
) -> Result<Vec<u8>, JsonSceneError> {
    validate(document, limits)?;
    let mut bytes = Vec::new();
    emit(&mut bytes, document, limits.max_output_bytes)?;
    Ok(bytes)
}

/// Encode the authored document as deterministic, compact UTF-8 JSON without
/// extra whitespace or a trailing newline.
pub fn encode_json_compact(
    document: &JsonSceneDocument,
    limits: JsonSceneLimits,
) -> Result<Vec<u8>, JsonSceneError> {
    validate(document, limits)?;
    let mut bytes = Vec::new();
    emit_compact(&mut bytes, document, limits.max_output_bytes)?;
    Ok(bytes)
}

pub(super) fn validate(
    document: &JsonSceneDocument,
    limits: JsonSceneLimits,
) -> Result<(), JsonSceneError> {
    limits.validate()?;
    let collection = limits.document;
    check_depth(ROOT_DEPTH, limits.max_depth, None)?;
    check_depth(ENTITIES_DEPTH, limits.max_depth, None)?;
    check_count(
        document.entities().len(),
        collection.entities,
        SceneLimit::Entities,
        None,
    )?;
    check_count(
        document.total_components(),
        collection.total_components,
        SceneLimit::TotalComponents,
        None,
    )?;
    for entity in document.entities() {
        let id = Some(entity.id);
        check_depth(ENTITY_DEPTH, limits.max_depth, id)?;
        check_depth(COMPONENTS_DEPTH, limits.max_depth, id)?;
        check_count(
            entity.components.len(),
            collection.components_per_entity,
            SceneLimit::ComponentsPerEntity,
            id,
        )?;
        for component in &entity.components {
            check_depth(COMPONENT_DEPTH, limits.max_depth, id)?;
            check_payload(&component.payload, COMPONENT_DEPTH, limits.max_depth, id)?;
        }
    }
    Ok(())
}

fn check_count(
    count: usize,
    maximum: usize,
    limit: SceneLimit,
    entity: Option<SceneEntityId>,
) -> Result<(), JsonSceneError> {
    if count > maximum {
        return Err(JsonSceneError::Document(SceneError::LimitExceeded {
            limit,
            maximum,
            entity,
        }));
    }
    Ok(())
}

fn check_depth(
    depth: usize,
    maximum: usize,
    entity: Option<SceneEntityId>,
) -> Result<(), JsonSceneError> {
    if depth > maximum {
        return Err(JsonSceneError::OutputDepth {
            maximum,
            observed: depth,
            entity,
        });
    }
    Ok(())
}

fn check_payload(
    value: &JsonValue,
    parent_depth: usize,
    maximum: usize,
    entity: Option<SceneEntityId>,
) -> Result<(), JsonSceneError> {
    let depth = parent_depth + 1;
    match value {
        JsonValue::Array(values) => {
            check_depth(depth, maximum, entity)?;
            for item in values {
                check_payload(item, depth, maximum, entity)?;
            }
        }
        JsonValue::Object(values) => {
            check_depth(depth, maximum, entity)?;
            for item in values.values() {
                check_payload(item, depth, maximum, entity)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn emit(
    writer: impl Write,
    document: &JsonSceneDocument,
    maximum: usize,
) -> Result<(), JsonSceneError> {
    emit_with(writer, document, maximum, true)
}

fn emit_compact(
    writer: impl Write,
    document: &JsonSceneDocument,
    maximum: usize,
) -> Result<(), JsonSceneError> {
    emit_with(writer, document, maximum, false)
}

fn emit_with(
    writer: impl Write,
    document: &JsonSceneDocument,
    maximum: usize,
    pretty: bool,
) -> Result<(), JsonSceneError> {
    let mut writer = BoundedWriter {
        inner: writer,
        written: 0,
        maximum,
        exceeded: None,
    };
    let result = if pretty {
        serde_json::to_writer_pretty(&mut writer, &WireDocument(document))
            .and_then(|()| writer.write_all(b"\n").map_err(serde_json::Error::io))
    } else {
        serde_json::to_writer(&mut writer, &WireDocument(document))
    };
    if let Some(observed_at_least) = writer.exceeded {
        return Err(JsonSceneError::OutputLimit {
            maximum,
            observed_at_least,
        });
    }
    result.map_err(JsonSceneError::Serialization)
}

struct BoundedWriter<W> {
    inner: W,
    written: usize,
    maximum: usize,
    exceeded: Option<usize>,
}

impl<W: Write> Write for BoundedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.maximum - self.written {
            self.exceeded = Some(self.written.saturating_add(bytes.len()));
            return Err(io::Error::other("scene JSON output limit exceeded"));
        }
        let count = self.inner.write(bytes)?;
        self.written += count;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct WireDocument<'a>(&'a JsonSceneDocument);

impl Serialize for WireDocument<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut root = serializer.serialize_struct("SceneDocument", 3)?;
        root.serialize_field("format_version", &self.0.format_version())?;
        root.serialize_field("last_entity_id", &self.0.last_entity_id())?;
        root.serialize_field("entities", &WireEntities(self.0.entities()))?;
        root.end()
    }
}

struct WireEntities<'a>(&'a [SceneEntity<JsonValue>]);

impl Serialize for WireEntities<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(WireEntity))
    }
}

struct WireEntity<'a>(&'a SceneEntity<JsonValue>);

impl Serialize for WireEntity<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut entity = serializer.serialize_struct("SceneEntity", 2)?;
        entity.serialize_field("id", &self.0.id.get())?;
        entity.serialize_field("components", &WireComponents(&self.0.components))?;
        entity.end()
    }
}

struct WireComponents<'a>(&'a [ComponentRecord<JsonValue>]);

impl Serialize for WireComponents<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(WireComponent))
    }
}

struct WireComponent<'a>(&'a ComponentRecord<JsonValue>);

impl Serialize for WireComponent<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut component = serializer.serialize_struct("ComponentRecord", 3)?;
        component.serialize_field("key", self.0.key.as_str())?;
        component.serialize_field("version", &self.0.version)?;
        component.serialize_field("data", &WirePayload(&self.0.payload))?;
        component.end()
    }
}

struct WirePayload<'a>(&'a JsonValue);

impl Serialize for WirePayload<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            JsonValue::Array(values) => serializer.collect_seq(values.iter().map(WirePayload)),
            JsonValue::Object(values) => {
                let mut object = serializer.serialize_map(Some(values.len()))?;
                if values.keys().is_sorted() {
                    for (key, value) in values {
                        object.serialize_entry(key, &WirePayload(value))?;
                    }
                } else {
                    // Downstream Cargo feature unification can make this
                    // map preserve insertion order. Sort references only.
                    let mut entries = Vec::new();
                    entries
                        .try_reserve_exact(values.len())
                        .map_err(S::Error::custom)?;
                    entries.extend(values);
                    entries.sort_unstable_by_key(|&(key, _)| key);
                    for (key, value) in entries {
                        object.serialize_entry(key, &WirePayload(value))?;
                    }
                }
                object.end()
            }
            scalar => scalar.serialize(serializer),
        }
    }
}
