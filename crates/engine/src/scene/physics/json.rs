use serde_json::{Map, Number};

use crate::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, CollisionFilter2d, MassProperties2d, Material2d,
    Pose2d, Shape2d, Velocity2d,
};
use crate::scene::json::{JsonSceneDocument, JsonValue};
use crate::scene::{
    CodecRegistrationError, DecodeError, EncodeError, SceneCodecs, SceneEncodeError, SceneLimits,
};

use super::{AuthoredBody2d, PhysicsSceneInstance, encode_physics_scene, register_body_codec};

/// Register the engine's strict version 1 JSON physics payload schema.
pub fn register_json_body_codec(
    codecs: &mut SceneCodecs<JsonValue>,
) -> Result<(), CodecRegistrationError> {
    register_body_codec(codecs, |value, _| decode_json_body(value))
}

/// Capture a live [`PhysicsSceneInstance`] back into a checked
/// [`JsonSceneDocument`], encoding both bidirectional ECS codecs and live
/// `gamorama5000.physics_body2d` bodies (including `user_data` tags).
pub fn encode_physics_json_scene(
    instance: &PhysicsSceneInstance,
    codecs: &SceneCodecs<JsonValue>,
    limits: SceneLimits,
) -> Result<JsonSceneDocument, SceneEncodeError> {
    encode_physics_scene(instance, codecs, encode_json_body, limits)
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

fn tag(value: &JsonValue, key: &str) -> Result<u64, DecodeError> {
    value
        .as_u64()
        .ok_or_else(|| invalid(key, "must be an unsigned 64-bit integer"))
}

fn collider(value: &JsonValue) -> Result<(ColliderDesc2d, bool), DecodeError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("collider", "must be an object"))?;
    let base = [
        "shape",
        "friction",
        "restitution",
        "sensor",
        "continuous_sensor",
        "category",
        "mask",
        "user_data",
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
    let continuous_sensor = optional(
        object,
        "continuous_sensor",
        |v, k| v.as_bool().ok_or_else(|| invalid(k, "must be a boolean")),
        false,
    )?;
    if continuous_sensor && !desc.sensor {
        return Err(invalid("continuous_sensor", "requires sensor to be true"));
    }
    desc.user_data = optional(object, "user_data", tag, 0)?;
    Ok((desc, continuous_sensor))
}

/// Decode one strict version 1 JSON `gamorama5000.physics_body2d` payload.
pub fn decode_json_body(value: &JsonValue) -> Result<AuthoredBody2d, DecodeError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("physics payload", "must be an object"))?;
    let base = ["mode", "position", "angle", "collider", "user_data"];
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
    let (collider, continuous_sensor) = match object.get("collider").map(collider).transpose()? {
        Some((desc, continuous)) => (Some(desc), continuous),
        None => (None, false),
    };
    Ok(AuthoredBody2d {
        body: BodyDesc2d {
            mode,
            pose: Pose2d {
                position: optional(object, "position", pair, [0.0; 2])?,
                angle: optional(object, "angle", number, 0.0)?,
            },
        },
        collider,
        user_data: optional(object, "user_data", tag, 0)?,
        continuous_sensor,
    })
}

fn json_number(value: f64, field: &str) -> Result<JsonValue, EncodeError> {
    let normalized = if value == 0.0 { 0.0 } else { value };
    Number::from_f64(normalized)
        .map(JsonValue::Number)
        .ok_or_else(|| EncodeError::invalid_value(format!("{field} must be a finite number")))
}

fn json_pair(values: [f64; 2], field: &str) -> Result<JsonValue, EncodeError> {
    Ok(JsonValue::Array(vec![
        json_number(values[0], field)?,
        json_number(values[1], field)?,
    ]))
}

fn encode_collider(
    desc: &ColliderDesc2d,
    continuous_sensor: bool,
) -> Result<JsonValue, EncodeError> {
    let mut object = Map::new();
    match desc.shape {
        Shape2d::Circle { radius } => {
            object.insert("shape".into(), JsonValue::String("circle".into()));
            object.insert("radius".into(), json_number(radius, "radius")?);
        }
        Shape2d::Box { half_extents } => {
            object.insert("shape".into(), JsonValue::String("box".into()));
            object.insert(
                "half_extents".into(),
                json_pair(half_extents, "half_extents")?,
            );
        }
    }
    let default_material = Material2d::default();
    if desc.material.friction != default_material.friction {
        object.insert(
            "friction".into(),
            json_number(desc.material.friction, "friction")?,
        );
    }
    if desc.material.restitution != default_material.restitution {
        object.insert(
            "restitution".into(),
            json_number(desc.material.restitution, "restitution")?,
        );
    }
    if desc.sensor {
        object.insert("sensor".into(), JsonValue::Bool(true));
    }
    if continuous_sensor {
        object.insert("continuous_sensor".into(), JsonValue::Bool(true));
    }
    let default_filter = CollisionFilter2d::default();
    if desc.filter.category != default_filter.category {
        object.insert("category".into(), JsonValue::from(desc.filter.category));
    }
    if desc.filter.mask != default_filter.mask {
        object.insert("mask".into(), JsonValue::from(desc.filter.mask));
    }
    if desc.user_data != 0 {
        object.insert("user_data".into(), JsonValue::from(desc.user_data));
    }
    Ok(JsonValue::Object(object))
}

/// Encode an [`AuthoredBody2d`] into the strict version 1 JSON schema accepted
/// by [`decode_json_body`] and [`register_json_body_codec`].
pub fn encode_json_body(authored: &AuthoredBody2d) -> Result<JsonValue, EncodeError> {
    let mut object = Map::new();
    match authored.body.mode {
        BodyMode2d::Static => {
            object.insert("mode".into(), JsonValue::String("static".into()));
        }
        BodyMode2d::Kinematic { velocity } => {
            object.insert("mode".into(), JsonValue::String("kinematic".into()));
            if velocity.linear != [0.0, 0.0] {
                object.insert(
                    "linear_velocity".into(),
                    json_pair(velocity.linear, "linear_velocity")?,
                );
            }
            if velocity.angular != 0.0 {
                object.insert(
                    "angular_velocity".into(),
                    json_number(velocity.angular, "angular_velocity")?,
                );
            }
        }
        BodyMode2d::Dynamic { velocity, mass } => {
            object.insert("mode".into(), JsonValue::String("dynamic".into()));
            if velocity.linear != [0.0, 0.0] {
                object.insert(
                    "linear_velocity".into(),
                    json_pair(velocity.linear, "linear_velocity")?,
                );
            }
            if velocity.angular != 0.0 {
                object.insert(
                    "angular_velocity".into(),
                    json_number(velocity.angular, "angular_velocity")?,
                );
            }
            object.insert("mass".into(), json_number(mass.mass, "mass")?);
            object.insert(
                "bare_inertia".into(),
                json_number(mass.bare_inertia, "bare_inertia")?,
            );
        }
    }
    object.insert(
        "position".into(),
        json_pair(authored.body.pose.position, "position")?,
    );
    if authored.body.pose.angle != 0.0 {
        object.insert(
            "angle".into(),
            json_number(authored.body.pose.angle, "angle")?,
        );
    }
    if authored.user_data != 0 {
        object.insert("user_data".into(), JsonValue::from(authored.user_data));
    }
    if let Some(collider) = &authored.collider {
        object.insert(
            "collider".into(),
            encode_collider(collider, authored.continuous_sensor)?,
        );
    }
    Ok(JsonValue::Object(object))
}
