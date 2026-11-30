use gamorama5000_engine::ecs::Entity;
use gamorama5000_engine::scene::json::JsonValue;
use gamorama5000_engine::scene::{
    CodecRegistrationError, ComponentKey, DecodeError, SceneCodecs, SceneEntityId,
};

pub(super) const ARENA_HALF: [f32; 2] = [540.0, 300.0];
pub(super) const POSITION_LIMIT: [f32; 2] = [520.0, 280.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Position(pub [f32; 2]);
pub(super) struct MoveSpeed(pub f32);
pub(super) struct Visual(pub ComponentKey);
pub(super) struct Player;
pub(super) struct Enemy;
pub(super) struct Target(pub Entity);
pub(super) struct Name(pub String);

pub(super) fn codecs() -> Result<SceneCodecs<JsonValue>, CodecRegistrationError> {
    fn key(s: &str) -> ComponentKey {
        ComponentKey::new(s).expect("fixed sandbox component key")
    }

    let mut codecs = SceneCodecs::<JsonValue>::new();
    codecs.register::<Position>(key("sandbox.position2d"), 1, |value, _| {
        let [x, y] = fields(value, ["x", "y"])?;
        let [limit_x, limit_y] = POSITION_LIMIT;
        Ok(Position([
            number(x, "x", -limit_x, limit_x)?,
            number(y, "y", -limit_y, limit_y)?,
        ]))
    })?;
    codecs.register::<MoveSpeed>(key("sandbox.move_speed"), 1, |value, _| {
        Ok(MoveSpeed(number(value, "speed", 1.0, 500.0)?))
    })?;
    codecs.register::<Visual>(key("sandbox.visual"), 1, |value, _| {
        let key = value.as_str().ok_or_else(|| {
            DecodeError::invalid_payload("visual must be a namespaced string key")
        })?;
        ComponentKey::new(key)
            .map(Visual)
            .map_err(|error| DecodeError::invalid_payload_with_source("invalid visual key", error))
    })?;
    codecs.register::<Player>(key("sandbox.player"), 1, |value, _| {
        marker(value)?;
        Ok(Player)
    })?;
    codecs.register::<Enemy>(key("sandbox.enemy"), 1, |value, _| {
        marker(value)?;
        Ok(Enemy)
    })?;
    codecs.register::<Target>(key("sandbox.target"), 1, |value, resolver| {
        let [id] = fields(value, ["id"])?;
        let id = id
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .and_then(|id| SceneEntityId::new(id).ok())
            .ok_or_else(|| DecodeError::invalid_payload("id must be a positive u32 integer"))?;
        Ok(Target(resolver.require(id)?))
    })?;
    codecs.register::<Name>(key("sandbox.name"), 1, |value, _| {
        let name = value.as_str().filter(|name| {
            !name.trim().is_empty() && name.len() <= 64 && !name.chars().any(char::is_control)
        }).ok_or_else(|| DecodeError::invalid_payload("name must be a non-blank string of at most 64 UTF-8 bytes without control characters"))?;
        Ok(Name(name.to_owned()))
    })?;
    Ok(codecs)
}

fn fields<'a, const N: usize>(
    value: &'a JsonValue,
    names: [&str; N],
) -> Result<[&'a JsonValue; N], DecodeError> {
    let object = value
        .as_object()
        .ok_or_else(|| DecodeError::invalid_payload("expected an object"))?;
    if let Some(unknown) = object.keys().find(|key| !names.contains(&key.as_str())) {
        return Err(DecodeError::invalid_payload(format!(
            "unknown field {unknown:?}"
        )));
    }
    let mut values = [&JsonValue::Null; N];
    for (slot, name) in values.iter_mut().zip(names) {
        *slot = object
            .get(name)
            .ok_or_else(|| DecodeError::invalid_payload(format!("missing field {name:?}")))?;
    }
    Ok(values)
}

fn number(value: &JsonValue, field: &str, minimum: f32, maximum: f32) -> Result<f32, DecodeError> {
    value
        .as_f64()
        .filter(|value| {
            value.is_finite() && (f64::from(minimum)..=f64::from(maximum)).contains(value)
        })
        .map(|value| value as f32)
        .ok_or_else(|| {
            DecodeError::invalid_payload(format!(
                "{field} must be a finite number in {minimum}..={maximum}"
            ))
        })
}

fn marker(value: &JsonValue) -> Result<(), DecodeError> {
    if !value.is_null() {
        return Err(DecodeError::invalid_payload("marker data must be null"));
    }
    Ok(())
}
