use serde_json::Map;

use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, Pose2d, Shape2d, Velocity2d,
};
use crate::scene::json::JsonValue;
use crate::scene::{CodecRegistrationError, DecodeError, SceneCodecs};

use super::{AuthoredBody2d, register_body_codec};

/// Register the engine's strict version 1 JSON physics payload schema.
pub fn register_json_body_codec(
    codecs: &mut SceneCodecs<JsonValue>,
) -> Result<(), CodecRegistrationError> {
    register_body_codec(codecs, |value, _| decode(value))
}

fn invalid(field: &str, expected: &str) -> DecodeError {
    DecodeError::invalid_payload(format!("{field} {expected}"))
}

fn fields(
    object: &Map<String, JsonValue>,
    base: &[&str],
    specific: &[&str],
) -> Result<(), DecodeError> {
    if let Some(field) = object
        .keys()
        .find(|name| !base.contains(&name.as_str()) && !specific.contains(&name.as_str()))
    {
        return Err(invalid(field, "is unknown or not permitted here"));
    }
    Ok(())
}

fn required<'a>(
    object: &'a Map<String, JsonValue>,
    key: &str,
) -> Result<&'a JsonValue, DecodeError> {
    object.get(key).ok_or_else(|| invalid(key, "is required"))
}

fn number(value: &JsonValue, key: &str) -> Result<f64, DecodeError> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| invalid(key, "must be a finite number"))
}

fn optional<T>(
    object: &Map<String, JsonValue>,
    key: &str,
    parse: impl FnOnce(&JsonValue, &str) -> Result<T, DecodeError>,
    default: T,
) -> Result<T, DecodeError> {
    match object.get(key) {
        Some(value) => parse(value, key),
        None => Ok(default),
    }
}

fn pair(value: &JsonValue, key: &str) -> Result<[f64; 2], DecodeError> {
    let [x, y] = value.as_array().map(Vec::as_slice).unwrap_or_default() else {
        return Err(invalid(key, "must contain exactly two numbers"));
    };
    Ok([number(x, key)?, number(y, key)?])
}

fn bits(value: &JsonValue, key: &str) -> Result<u16, DecodeError> {
    value
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| invalid(key, "must be an integer from 0 to 65535"))
}

fn collider(value: &JsonValue) -> Result<ColliderDesc2d, DecodeError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("collider", "must be an object"))?;
    let base = [
        "shape",
        "friction",
        "restitution",
        "sensor",
        "category",
        "mask",
    ];
    let shape = match required(object, "shape")?.as_str() {
        Some("circle") => {
            fields(object, &base, &["radius"])?;
            Shape2d::Circle {
                radius: number(required(object, "radius")?, "radius")?,
            }
        }
        Some("box") => {
            fields(object, &base, &["half_extents"])?;
            Shape2d::Box {
                half_extents: pair(required(object, "half_extents")?, "half_extents")?,
            }
        }
        _ => return Err(invalid("shape", "must be circle or box")),
    };
    let mut desc = ColliderDesc2d::new(shape);
    desc.material.friction = optional(object, "friction", number, desc.material.friction)?;
    desc.material.restitution = optional(object, "restitution", number, desc.material.restitution)?;
    desc.filter.category = optional(object, "category", bits, desc.filter.category)?;
    desc.filter.mask = optional(object, "mask", bits, desc.filter.mask)?;
    desc.sensor = optional(
        object,
        "sensor",
        |v, k| v.as_bool().ok_or_else(|| invalid(k, "must be a boolean")),
        false,
    )?;
    Ok(desc)
}

fn decode(value: &JsonValue) -> Result<AuthoredBody2d, DecodeError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("physics payload", "must be an object"))?;
    let base = ["mode", "position", "angle", "collider"];
    let velocity = || {
        Ok::<_, DecodeError>(Velocity2d {
            linear: optional(object, "linear_velocity", pair, [0.0; 2])?,
            angular: optional(object, "angular_velocity", number, 0.0)?,
        })
    };
    let mode = match required(object, "mode")?.as_str() {
        Some("static") => {
            fields(object, &base, &[])?;
            BodyMode2d::Static
        }
        Some("kinematic") => {
            fields(object, &base, &["linear_velocity", "angular_velocity"])?;
            BodyMode2d::Kinematic {
                velocity: velocity()?,
            }
        }
        Some("dynamic") => {
            fields(
                object,
                &base,
                &[
                    "linear_velocity",
                    "angular_velocity",
                    "mass",
                    "bare_inertia",
                ],
            )?;
            BodyMode2d::Dynamic {
                velocity: velocity()?,
                mass: MassProperties2d {
                    mass: number(required(object, "mass")?, "mass")?,
                    bare_inertia: number(required(object, "bare_inertia")?, "bare_inertia")?,
                },
            }
        }
        _ => return Err(invalid("mode", "must be static, kinematic or dynamic")),
    };
    Ok(AuthoredBody2d {
        body: BodyDesc2d {
            mode,
            pose: Pose2d {
                position: optional(object, "position", pair, [0.0; 2])?,
                angle: optional(object, "angle", number, 0.0)?,
            },
        },
        collider: object.get("collider").map(collider).transpose()?,
    })
}
