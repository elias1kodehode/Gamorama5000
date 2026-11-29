use std::fmt;

use serde::de::{self, Deserialize, DeserializeSeed, MapAccess, SeqAccess, Visitor};

use super::{
    COMPONENT_DEPTH, COMPONENTS_DEPTH, ENTITIES_DEPTH, ENTITY_DEPTH, JsonParseIssue,
    JsonRecordLocation, JsonSceneDocument, JsonSceneError, JsonSceneLimits, JsonValue, ROOT_DEPTH,
};
use crate::scene::{
    ComponentKey, ComponentRecord, SceneEntity, SceneEntityId, SceneError, SceneLimit,
};

/// Parse one UTF-8 authored scene, accepting only trailing JSON whitespace.
///
/// This checks the version-1 envelope and document invariants. Component
/// schemas and the meaning of payloads are checked separately by codecs.
pub fn parse_json(
    input: &[u8],
    limits: JsonSceneLimits,
) -> Result<JsonSceneDocument, JsonSceneError> {
    limits.validate()?;
    if input.len() > limits.max_input_bytes {
        return Err(JsonSceneError::InputLimit {
            maximum: limits.max_input_bytes,
            observed_at_least: input.len(),
        });
    }
    let input = std::str::from_utf8(input).map_err(JsonSceneError::InvalidUtf8)?;
    let mut deserializer = serde_json::Deserializer::from_str(input);
    let mut state = ParseState {
        limits,
        location: JsonRecordLocation::default(),
        issue: None,
        total_components: 0,
    };
    let root = Root(&mut state)
        .deserialize(&mut deserializer)
        .map_err(|source| state.error(source))?;
    state.location = JsonRecordLocation::default();
    deserializer.end().map_err(|source| state.error(source))?;
    JsonSceneDocument::from_records(root.version, root.last_id, root.entities, limits.document)
        .map_err(JsonSceneError::Document)
}

struct ParseState {
    limits: JsonSceneLimits,
    location: JsonRecordLocation,
    issue: Option<JsonParseIssue>,
    total_components: usize,
}

impl ParseState {
    fn reject<E: de::Error>(&mut self, issue: JsonParseIssue) -> E {
        let source = E::custom(&issue);
        self.issue = Some(issue);
        source
    }

    fn error(&mut self, source: serde_json::Error) -> JsonSceneError {
        let issue = self.issue.take().unwrap_or_else(|| {
            if source.is_data() {
                JsonParseIssue::InvalidStructure
            } else {
                JsonParseIssue::Malformed
            }
        });
        JsonSceneError::Parse {
            issue,
            location: self.location,
            source,
        }
    }

    fn check_depth<E: de::Error>(&mut self, depth: usize) -> Result<(), E> {
        let maximum = self.limits.max_depth;
        if depth > maximum {
            return Err(self.reject(JsonParseIssue::DepthLimit {
                maximum,
                observed: depth,
            }));
        }
        Ok(())
    }

    fn check_count<E: de::Error>(
        &mut self,
        count: usize,
        maximum: usize,
        limit: SceneLimit,
    ) -> Result<(), E> {
        if count >= maximum {
            return Err(self.reject(JsonParseIssue::CollectionLimit { limit, maximum }));
        }
        Ok(())
    }

    fn push<T, E: de::Error>(&mut self, values: &mut Vec<T>, value: T) -> Result<(), E> {
        values.try_reserve(1).map_err(|source| {
            self.reject(JsonParseIssue::RecordAllocation(
                SceneError::ReservationFailed(source),
            ))
        })?;
        values.push(value);
        Ok(())
    }

    fn field<E: de::Error, T>(&mut self, name: &'static str, slot: &Option<T>) -> Result<(), E> {
        self.location.field = Some(name);
        if slot.is_some() {
            return Err(self.reject(JsonParseIssue::DuplicateProperty(name.to_owned())));
        }
        Ok(())
    }
}

struct RootValue {
    version: u32,
    last_id: u32,
    entities: Vec<SceneEntity<JsonValue>>,
}

struct Root<'a>(&'a mut ParseState);
struct Entities<'a>(&'a mut ParseState);
struct EntityRow<'a>(&'a mut ParseState, usize);
struct Components<'a>(&'a mut ParseState);
struct Component<'a>(&'a mut ParseState, usize);
struct Payload<'a>(&'a mut ParseState, usize);

// The seed supplies mutable parser state and any per-value position to the
// visitor. The visitor receives the decoded map, sequence or scalar.
macro_rules! seed {
    ($reader:ident, $value:ty, $method:ident) => {
        impl<'de> DeserializeSeed<'de> for $reader<'_> {
            type Value = $value;

            fn deserialize<D: de::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> Result<Self::Value, D::Error> {
                deserializer.$method(self)
            }
        }
    };
}

seed!(Root, RootValue, deserialize_map);
seed!(Entities, Vec<SceneEntity<JsonValue>>, deserialize_seq);
seed!(Components, Vec<ComponentRecord<JsonValue>>, deserialize_seq);
seed!(Payload, JsonValue, deserialize_any);

impl<'de> Visitor<'de> for Root<'_> {
    type Value = RootValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a scene document object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        self.0.check_depth(ROOT_DEPTH)?;
        let mut version = None;
        let mut last_id = None;
        let mut entities = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "format_version" => {
                    self.0.field("format_version", &version)?;
                    version = Some(map.next_value::<StructuralU32>()?.0);
                }
                "last_entity_id" => {
                    self.0.field("last_entity_id", &last_id)?;
                    last_id = Some(map.next_value::<StructuralU32>()?.0);
                }
                "entities" => {
                    self.0.field("entities", &entities)?;
                    entities = Some(map.next_value_seed(Entities(self.0))?);
                }
                _ => {
                    return Err(de::Error::unknown_field(
                        &key,
                        &["format_version", "last_entity_id", "entities"],
                    ));
                }
            }
            self.0.location = JsonRecordLocation::default();
        }
        Ok(RootValue {
            version: version.ok_or_else(|| de::Error::missing_field("format_version"))?,
            last_id: last_id.ok_or_else(|| de::Error::missing_field("last_entity_id"))?,
            entities: entities.ok_or_else(|| de::Error::missing_field("entities"))?,
        })
    }
}

impl<'de> Visitor<'de> for Entities<'_> {
    type Value = Vec<SceneEntity<JsonValue>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of scene entities")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        self.0.check_depth(ENTITIES_DEPTH)?;
        let mut entities = Vec::new();
        while let Some(entity) = seq.next_element_seed(EntityRow(self.0, entities.len()))? {
            self.0.push(&mut entities, entity)?;
        }
        Ok(entities)
    }
}

impl<'de> DeserializeSeed<'de> for EntityRow<'_> {
    type Value = SceneEntity<JsonValue>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        self.0.location = JsonRecordLocation {
            entity_index: Some(self.1),
            ..JsonRecordLocation::default()
        };
        // SeqAccess invokes this seed only when an element is present.
        self.0.check_count(
            self.1,
            self.0.limits.document.entities,
            SceneLimit::Entities,
        )?;
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for EntityRow<'_> {
    type Value = SceneEntity<JsonValue>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a scene entity object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        self.0.check_depth(ENTITY_DEPTH)?;
        let mut location = self.0.location;
        let mut id = None;
        let mut components = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "id" => {
                    self.0.field("id", &id)?;
                    let raw = map.next_value::<StructuralU32>()?.0;
                    let authored = SceneEntityId::new(raw)
                        .map_err(|error| self.0.reject(JsonParseIssue::InvalidEntityId(error)))?;
                    location.entity = Some(authored);
                    id = Some(authored);
                }
                "components" => {
                    self.0.field("components", &components)?;
                    components = Some(map.next_value_seed(Components(self.0))?);
                }
                _ => return Err(de::Error::unknown_field(&key, &["id", "components"])),
            }
            self.0.location = location;
        }
        Ok(SceneEntity {
            id: id.ok_or_else(|| de::Error::missing_field("id"))?,
            components: components.ok_or_else(|| de::Error::missing_field("components"))?,
        })
    }
}

impl<'de> Visitor<'de> for Components<'_> {
    type Value = Vec<ComponentRecord<JsonValue>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of scene components")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        self.0.check_depth(COMPONENTS_DEPTH)?;
        let mut components = Vec::new();
        while let Some(component) = seq.next_element_seed(Component(self.0, components.len()))? {
            self.0.push(&mut components, component)?;
        }
        Ok(components)
    }
}

impl<'de> DeserializeSeed<'de> for Component<'_> {
    type Value = ComponentRecord<JsonValue>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        self.0.location.component_index = Some(self.1);
        self.0.location.field = None;
        let limits = self.0.limits.document;
        self.0.check_count(
            self.1,
            limits.components_per_entity,
            SceneLimit::ComponentsPerEntity,
        )?;
        self.0.total_components = self
            .0
            .total_components
            .checked_add(1)
            .filter(|&total| total <= limits.total_components)
            .ok_or_else(|| {
                self.0.reject(JsonParseIssue::CollectionLimit {
                    limit: SceneLimit::TotalComponents,
                    maximum: limits.total_components,
                })
            })?;
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Component<'_> {
    type Value = ComponentRecord<JsonValue>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a scene component object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        self.0.check_depth(COMPONENT_DEPTH)?;
        let mut component_key = None;
        let mut version = None;
        let mut payload = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "key" => {
                    self.0.field("key", &component_key)?;
                    let raw = map.next_value::<String>()?;
                    component_key = Some(ComponentKey::try_from(raw).map_err(|error| {
                        self.0.reject(JsonParseIssue::InvalidComponentKey(error))
                    })?);
                }
                "version" => {
                    self.0.field("version", &version)?;
                    version = Some(map.next_value::<StructuralU32>()?.0);
                }
                "data" => {
                    self.0.field("data", &payload)?;
                    payload = Some(map.next_value_seed(Payload(self.0, COMPONENT_DEPTH))?);
                }
                _ => return Err(de::Error::unknown_field(&key, &["key", "version", "data"])),
            }
            self.0.location.field = None;
        }
        Ok(ComponentRecord {
            key: component_key.ok_or_else(|| de::Error::missing_field("key"))?,
            version: version.ok_or_else(|| de::Error::missing_field("version"))?,
            payload: payload.ok_or_else(|| de::Error::missing_field("data"))?,
        })
    }
}

impl<'de> Visitor<'de> for Payload<'_> {
    type Value = JsonValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON payload value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(JsonValue::Null)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(JsonValue::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(JsonValue::from(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(JsonValue::from(value))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        super::JsonNumber::from_f64(value)
            .map(JsonValue::Number)
            .ok_or_else(|| self.0.reject(JsonParseIssue::Malformed))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(JsonValue::String(value.to_owned()))
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        let depth = self.1 + 1;
        self.0.check_depth(depth)?;
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(Payload(self.0, depth))? {
            self.0.push(&mut values, value)?;
        }
        Ok(JsonValue::Array(values))
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let depth = self.1 + 1;
        self.0.check_depth(depth)?;
        let mut values = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(self.0.reject(JsonParseIssue::DuplicateProperty(key)));
            }
            values.insert(key, map.next_value_seed(Payload(self.0, depth))?);
        }
        Ok(JsonValue::Object(values))
    }
}

struct StructuralU32(u32);

impl<'de> Deserialize<'de> for StructuralU32 {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UnsignedInteger)
    }
}

struct UnsignedInteger;

impl Visitor<'_> for UnsignedInteger {
    type Value = StructuralU32;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an unsigned 32-bit integer token")
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        u32::try_from(value)
            .map(StructuralU32)
            .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(value), &self))
    }
}
