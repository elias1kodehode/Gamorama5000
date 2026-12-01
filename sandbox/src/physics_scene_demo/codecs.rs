use std::error::Error;

use gamorama5000_engine::Color;
use gamorama5000_engine::ecs::Entity;
use gamorama5000_engine::scene::json::JsonValue;
use gamorama5000_engine::scene::physics::register_json_body_codec;
use gamorama5000_engine::scene::{ComponentKey, DecodeError, SceneCodecs, SceneEntityId};

#[derive(Clone, Copy)]
pub(super) struct Appearance {
    pub(super) color: Color,
    pub(super) marker: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Driver {
    pub(super) target: Entity,
    pub(super) speed: f64,
    pub(super) half_period: u64,
}

pub(super) fn codecs() -> Result<SceneCodecs<JsonValue>, Box<dyn Error>> {
    let mut codecs = SceneCodecs::new();
    register_json_body_codec(&mut codecs)?;
    codecs.register::<Appearance>(
        ComponentKey::new("sandbox.physics_appearance")?,
        1,
        |value, _| {
            let data = value
                .as_object()
                .filter(|data| {
                    data.keys()
                        .all(|k| matches!(k.as_str(), "color" | "marker"))
                })
                .ok_or_else(|| {
                    DecodeError::invalid_payload("appearance expects color and optional marker")
                })?;
            let color = match data.get("color").and_then(JsonValue::as_str) {
                Some("blue") => Color::rgba(0.20, 0.57, 0.90, 1.0),
                Some("gold") => Color::rgba(0.96, 0.70, 0.23, 1.0),
                Some("neutral") => Color::rgba(0.39, 0.46, 0.55, 1.0),
                _ => {
                    return Err(DecodeError::invalid_payload(
                        "color must be blue, gold or neutral",
                    ));
                }
            };
            let marker = match data.get("marker") {
                Some(value) => value
                    .as_bool()
                    .ok_or_else(|| DecodeError::invalid_payload("marker must be a boolean"))?,
                None => false,
            };
            Ok(Appearance { color, marker })
        },
    )?;
    codecs.register::<Driver>(
        ComponentKey::new("sandbox.physics_driver")?,
        1,
        |value, resolve| {
            let object = value
                .as_object()
                .filter(|data| data.len() == 3)
                .ok_or_else(|| {
                    DecodeError::invalid_payload(
                        "driver expects target, speed and half_period_ticks",
                    )
                })?;
            let target = object
                .get("target")
                .and_then(JsonValue::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .and_then(|v| SceneEntityId::new(v).ok())
                .ok_or_else(|| {
                    DecodeError::invalid_payload("target must be a persistent scene identity")
                })?;
            let speed = object
                .get("speed")
                .and_then(JsonValue::as_f64)
                .filter(|v| (0.01..=10.0).contains(v))
                .ok_or_else(|| {
                    DecodeError::invalid_payload("speed must be between 0.01 and 10 m/s")
                })?;
            let half_period = object
                .get("half_period_ticks")
                .and_then(JsonValue::as_u64)
                .filter(|v| (1..=600).contains(v))
                .ok_or_else(|| {
                    DecodeError::invalid_payload("half_period_ticks must be between 1 and 600")
                })?;
            Ok(Driver {
                target: resolve.require(target)?,
                speed,
                half_period,
            })
        },
    )?;
    Ok(codecs)
}
