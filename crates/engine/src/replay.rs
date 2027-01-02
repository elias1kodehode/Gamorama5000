//! Deterministic headless physics replay recording and JSON trace export.
//!
//! Capture per-tick bodies, colliders, velocities, raycasts, collision/CCD/sensor
//! events, and telemetry metrics from [`PhysicsWorld2d`] or [`PhysicsRuntime2d`],
//! then export to JSON (with the `scene-json` feature) for frame-by-frame
//! inspection in `tools/replay-scrubber.html`.

#![forbid(unsafe_code)]

use crate::physics::events::ContactTransition;
use crate::physics::runtime::PhysicsRuntime2d;
use crate::physics::{BodyId, BodyKind, PhysicsWorld2d, SensorTransition2d, Shape2d};

/// Current replay JSON format version.
pub const REPLAY_FORMAT_VERSION: u32 = 1;

/// Rigid-body motion policy recorded in a [`ReplayBody`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayBodyKind {
    Static,
    Kinematic,
    Dynamic,
}

impl ReplayBodyKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Kinematic => "kinematic",
            Self::Dynamic => "dynamic",
        }
    }

    fn from_kind(kind: BodyKind) -> Self {
        match kind {
            BodyKind::Static => Self::Static,
            BodyKind::Kinematic => Self::Kinematic,
            BodyKind::Dynamic => Self::Dynamic,
        }
    }
}

/// Collider geometry recorded for a [`ReplayBody`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReplayColliderShape {
    Circle { radius: f64 },
    Box { half_extents: [f64; 2] },
}

/// Attached collider snapshot for one [`ReplayBody`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayCollider {
    pub shape: ReplayColliderShape,
    pub sensor: bool,
    pub continuous_sensor: bool,
    pub user_data: u64,
}

/// Deterministic snapshot of one physics body on a single tick (Y-up meters, CCW radians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayBody {
    pub id: u64,
    pub mode: ReplayBodyKind,
    pub position: [f64; 2],
    pub angle: f64,
    pub linear_velocity: [f64; 2],
    pub angular_velocity: f64,
    pub user_data: u64,
    pub collider: Option<ReplayCollider>,
}

/// Visualized raycast segment recorded during a tick.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayRay {
    pub origin: [f64; 2],
    pub end: [f64; 2],
    pub hit: bool,
    pub label: String,
}

/// Notable simulation or gameplay event captured on a tick.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplayEvent {
    Contact {
        bodies: [u64; 2],
        begin: bool,
        position: Option<[f64; 2]>,
    },
    CcdImpact {
        bodies: [u64; 2],
        fraction: f64,
        position: [f64; 2],
    },
    SensorEnter {
        bodies: [u64; 2],
        continuous: bool,
        position: Option<[f64; 2]>,
    },
    SensorExit {
        bodies: [u64; 2],
        continuous: bool,
        position: Option<[f64; 2]>,
    },
    Custom {
        kind: String,
        message: String,
        position: Option<[f64; 2]>,
    },
}

/// Named scalar telemetry metric for one tick (for example, `score` or `ball_speed`).
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayMetric {
    pub key: String,
    pub value: f64,
}

/// Complete deterministic snapshot for one recorded simulation tick.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayFrame {
    pub tick: u64,
    pub bodies: Vec<ReplayBody>,
    pub rays: Vec<ReplayRay>,
    pub events: Vec<ReplayEvent>,
    pub metrics: Vec<ReplayMetric>,
}

/// Multi-frame replay recording produced by [`ReplayRecorder`].
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayTrace {
    pub format_version: u32,
    pub title: String,
    pub step_hz: u32,
    pub frames: Vec<ReplayFrame>,
}

/// Incremental recorder that captures deterministic frames from [`PhysicsWorld2d`]
/// or [`PhysicsRuntime2d`].
pub struct ReplayRecorder {
    trace: ReplayTrace,
    last_contact_tick: Option<u64>,
    last_ccd_tick: Option<u64>,
    last_sensor_tick: Option<u64>,
    pending_rays: Vec<ReplayRay>,
    pending_events: Vec<ReplayEvent>,
    pending_metrics: Vec<ReplayMetric>,
}

impl ReplayRecorder {
    /// Creates an empty recorder with `title` and fixed cadence `step_hz` (clamped to `>= 1`).
    pub fn new(title: impl Into<String>, step_hz: u32) -> Self {
        Self {
            trace: ReplayTrace {
                format_version: REPLAY_FORMAT_VERSION,
                title: title.into(),
                step_hz: step_hz.max(1),
                frames: Vec::new(),
            },
            last_contact_tick: None,
            last_ccd_tick: None,
            last_sensor_tick: None,
            pending_rays: Vec::new(),
            pending_events: Vec::new(),
            pending_metrics: Vec::new(),
        }
    }

    /// Captures all live bodies, colliders, velocities, `user_data` tags, and
    /// newly committed contact/CCD/sensor events from `world` for `tick`.
    pub fn record_world(&mut self, tick: u64, world: &PhysicsWorld2d) {
        let mut bodies: Vec<ReplayBody> = world
            .bodies()
            .map(|(body_id, state)| {
                let collider = state.collider.and_then(|col_id| {
                    let col = world.collider(col_id).ok()?;
                    let continuous_sensor =
                        world.sensor_continuous_enabled(col_id).unwrap_or(false);
                    let shape = match col.desc.shape {
                        Shape2d::Circle { radius } => ReplayColliderShape::Circle { radius },
                        Shape2d::Box { half_extents } => ReplayColliderShape::Box { half_extents },
                    };
                    Some(ReplayCollider {
                        shape,
                        sensor: col.desc.sensor,
                        continuous_sensor,
                        user_data: col.user_data,
                    })
                });
                ReplayBody {
                    id: body_id.replay_key(),
                    mode: ReplayBodyKind::from_kind(state.kind),
                    position: clean_pair(state.pose.position),
                    angle: clean_scalar(state.pose.angle),
                    linear_velocity: clean_pair(state.velocity.linear),
                    angular_velocity: clean_scalar(state.velocity.angular),
                    user_data: state.user_data,
                    collider,
                }
            })
            .collect();
        bodies.sort_by_key(|body| body.id);

        let mut events = std::mem::take(&mut self.pending_events);

        // Discrete contact & discrete sensor transitions
        for batch in world.contact_batches() {
            if self
                .last_contact_tick
                .is_some_and(|last| batch.tick <= last)
            {
                continue;
            }
            for ev in batch.events {
                let ids = [ev.bodies[0].replay_key(), ev.bodies[1].replay_key()];
                let pos = pair_midpoint(world, ev.bodies);
                match ev.transition {
                    ContactTransition::PhysicalBegin => events.push(ReplayEvent::Contact {
                        bodies: ids,
                        begin: true,
                        position: pos,
                    }),
                    ContactTransition::PhysicalEnd => events.push(ReplayEvent::Contact {
                        bodies: ids,
                        begin: false,
                        position: pos,
                    }),
                    ContactTransition::SensorEnter => events.push(ReplayEvent::SensorEnter {
                        bodies: ids,
                        continuous: false,
                        position: pos,
                    }),
                    ContactTransition::SensorExit => events.push(ReplayEvent::SensorExit {
                        bodies: ids,
                        continuous: false,
                        position: pos,
                    }),
                }
            }
            self.last_contact_tick = Some(batch.tick);
        }

        // Transient CCD impacts
        for batch in world.ccd_impact_batches() {
            if self.last_ccd_tick.is_some_and(|last| batch.tick <= last) {
                continue;
            }
            for impact in batch.impacts {
                let ids = [impact.bodies[0].replay_key(), impact.bodies[1].replay_key()];
                let position = impact
                    .manifold
                    .points()
                    .first()
                    .map(|p| {
                        clean_pair([
                            (p.witness_a[0] + p.witness_b[0]) * 0.5,
                            (p.witness_a[1] + p.witness_b[1]) * 0.5,
                        ])
                    })
                    .unwrap_or_else(|| {
                        let a = impact.poses[0].position;
                        let b = impact.poses[1].position;
                        clean_pair([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5])
                    });
                events.push(ReplayEvent::CcdImpact {
                    bodies: ids,
                    fraction: clean_scalar(impact.fraction),
                    position,
                });
            }
            self.last_ccd_tick = Some(batch.tick);
        }

        // Continuous sensor observations
        for batch in world.sensor_observation_batches() {
            if self.last_sensor_tick.is_some_and(|last| batch.tick <= last) {
                continue;
            }
            for obs in batch.observations {
                let ids = [obs.bodies[0].replay_key(), obs.bodies[1].replay_key()];
                let pos = pair_midpoint(world, obs.bodies);
                match obs.transition {
                    SensorTransition2d::Enter => events.push(ReplayEvent::SensorEnter {
                        bodies: ids,
                        continuous: true,
                        position: pos,
                    }),
                    SensorTransition2d::Exit => events.push(ReplayEvent::SensorExit {
                        bodies: ids,
                        continuous: true,
                        position: pos,
                    }),
                    SensorTransition2d::CoverageLost => {}
                }
            }
            self.last_sensor_tick = Some(batch.tick);
        }

        let rays = std::mem::take(&mut self.pending_rays);
        let mut metrics = std::mem::take(&mut self.pending_metrics);
        metrics.sort_by(|a, b| a.key.cmp(&b.key));

        self.trace.frames.push(ReplayFrame {
            tick,
            bodies,
            rays,
            events,
            metrics,
        });
    }

    /// Captures the live physics world inside `runtime` for `tick`.
    pub fn record_runtime(&mut self, tick: u64, runtime: &PhysicsRuntime2d) {
        self.record_world(tick, runtime.physics());
    }

    /// Records a raycast segment on the most recently captured frame (or queues
    /// it for the next frame if none has been captured yet).
    pub fn record_ray(
        &mut self,
        origin: [f64; 2],
        end: [f64; 2],
        hit: bool,
        label: impl Into<String>,
    ) {
        let ray = ReplayRay {
            origin: clean_pair(origin),
            end: clean_pair(end),
            hit,
            label: label.into(),
        };
        if let Some(frame) = self.trace.frames.last_mut() {
            frame.rays.push(ray);
        } else {
            self.pending_rays.push(ray);
        }
    }

    /// Records a custom or synthetic [`ReplayEvent`] on the most recently
    /// captured frame (or queues it for the next frame).
    pub fn record_event(&mut self, event: ReplayEvent) {
        if let Some(frame) = self.trace.frames.last_mut() {
            frame.events.push(event);
        } else {
            self.pending_events.push(event);
        }
    }

    /// Records a scalar telemetry metric on the most recently captured frame
    /// (updating in place if `key` already exists and keeping metrics sorted by `key`).
    pub fn record_metric(&mut self, key: impl Into<String>, value: f64) {
        let key = key.into();
        let value = clean_scalar(value);
        let target = self
            .trace
            .frames
            .last_mut()
            .map_or(&mut self.pending_metrics, |frame| &mut frame.metrics);
        if let Some(existing) = target.iter_mut().find(|m| m.key == key) {
            existing.value = value;
        } else {
            target.push(ReplayMetric { key, value });
            target.sort_by(|a, b| a.key.cmp(&b.key));
        }
    }

    /// Returns the number of recorded frames so far.
    pub fn frame_count(&self) -> usize {
        self.trace.frames.len()
    }

    /// Borrows the accumulated [`ReplayTrace`].
    pub fn trace(&self) -> &ReplayTrace {
        &self.trace
    }

    /// Consumes the recorder and returns the completed [`ReplayTrace`].
    pub fn finish(self) -> ReplayTrace {
        self.trace
    }
}

fn clean_scalar(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        0.0
    } else {
        value
    }
}

fn clean_pair(pair: [f64; 2]) -> [f64; 2] {
    [clean_scalar(pair[0]), clean_scalar(pair[1])]
}

fn pair_midpoint(world: &PhysicsWorld2d, bodies: [BodyId; 2]) -> Option<[f64; 2]> {
    let a = world.body(bodies[0]).ok()?.pose.position;
    let b = world.body(bodies[1]).ok()?.pose.position;
    Some(clean_pair([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]))
}

#[cfg(feature = "scene-json")]
mod json_codec {
    use std::error::Error;
    use std::fmt;
    use std::path::Path;

    use serde_json::{Map, Number, Value};

    use super::{
        REPLAY_FORMAT_VERSION, ReplayBody, ReplayBodyKind, ReplayCollider, ReplayColliderShape,
        ReplayEvent, ReplayFrame, ReplayMetric, ReplayRay, ReplayTrace, clean_scalar,
    };

    /// Failure encoding, decoding, or writing a JSON [`ReplayTrace`].
    #[derive(Debug)]
    #[non_exhaustive]
    pub enum ReplayJsonError {
        Json(serde_json::Error),
        Io(std::io::Error),
        Schema(String),
    }

    impl fmt::Display for ReplayJsonError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Json(err) => write!(f, "replay JSON syntax error: {err}"),
                Self::Io(err) => write!(f, "replay file I/O error: {err}"),
                Self::Schema(msg) => write!(f, "replay schema error: {msg}"),
            }
        }
    }

    impl Error for ReplayJsonError {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            match self {
                Self::Json(err) => Some(err),
                Self::Io(err) => Some(err),
                Self::Schema(_) => None,
            }
        }
    }

    impl ReplayTrace {
        /// Encodes this replay trace as deterministic, pretty-printed JSON.
        pub fn to_json_pretty(&self) -> Result<String, ReplayJsonError> {
            let value = encode_trace(self)?;
            serde_json::to_string_pretty(&value).map_err(ReplayJsonError::Json)
        }

        /// Parses and validates a JSON replay trace produced by [`Self::to_json_pretty`].
        pub fn from_json_str(input: &str) -> Result<Self, ReplayJsonError> {
            let value: Value = serde_json::from_str(input).map_err(ReplayJsonError::Json)?;
            decode_trace(&value)
        }

        /// Writes this replay trace as pretty-printed JSON to `path`.
        pub fn write_json_file(&self, path: impl AsRef<Path>) -> Result<(), ReplayJsonError> {
            let text = self.to_json_pretty()?;
            std::fs::write(path, text).map_err(ReplayJsonError::Io)
        }
    }

    fn schema(msg: impl Into<String>) -> ReplayJsonError {
        ReplayJsonError::Schema(msg.into())
    }

    fn json_num(v: f64, field: &str) -> Result<Value, ReplayJsonError> {
        let normalized = clean_scalar(v);
        Number::from_f64(normalized)
            .map(Value::Number)
            .ok_or_else(|| schema(format!("{field} must be a finite number")))
    }

    fn json_pair(pair: [f64; 2], field: &str) -> Result<Value, ReplayJsonError> {
        Ok(Value::Array(vec![
            json_num(pair[0], field)?,
            json_num(pair[1], field)?,
        ]))
    }

    fn encode_collider(col: &ReplayCollider) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        match col.shape {
            ReplayColliderShape::Circle { radius } => {
                map.insert("shape".into(), Value::String("circle".into()));
                map.insert("radius".into(), json_num(radius, "radius")?);
            }
            ReplayColliderShape::Box { half_extents } => {
                map.insert("shape".into(), Value::String("box".into()));
                map.insert(
                    "half_extents".into(),
                    json_pair(half_extents, "half_extents")?,
                );
            }
        }
        map.insert("sensor".into(), Value::Bool(col.sensor));
        map.insert(
            "continuous_sensor".into(),
            Value::Bool(col.continuous_sensor),
        );
        map.insert("user_data".into(), Value::from(col.user_data));
        Ok(Value::Object(map))
    }

    fn encode_body(body: &ReplayBody) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        map.insert("id".into(), Value::from(body.id));
        map.insert("mode".into(), Value::String(body.mode.as_str().into()));
        map.insert("position".into(), json_pair(body.position, "position")?);
        map.insert("angle".into(), json_num(body.angle, "angle")?);
        map.insert(
            "linear_velocity".into(),
            json_pair(body.linear_velocity, "linear_velocity")?,
        );
        map.insert(
            "angular_velocity".into(),
            json_num(body.angular_velocity, "angular_velocity")?,
        );
        map.insert("user_data".into(), Value::from(body.user_data));
        if let Some(col) = &body.collider {
            map.insert("collider".into(), encode_collider(col)?);
        }
        Ok(Value::Object(map))
    }

    fn encode_ray(ray: &ReplayRay) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        map.insert("origin".into(), json_pair(ray.origin, "origin")?);
        map.insert("end".into(), json_pair(ray.end, "end")?);
        map.insert("hit".into(), Value::Bool(ray.hit));
        map.insert("label".into(), Value::String(ray.label.clone()));
        Ok(Value::Object(map))
    }

    fn encode_event(event: &ReplayEvent) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        match event {
            ReplayEvent::Contact {
                bodies,
                begin,
                position,
            } => {
                map.insert("type".into(), Value::String("contact".into()));
                map.insert(
                    "bodies".into(),
                    Value::Array(vec![Value::from(bodies[0]), Value::from(bodies[1])]),
                );
                map.insert("begin".into(), Value::Bool(*begin));
                if let Some(pos) = position {
                    map.insert("position".into(), json_pair(*pos, "position")?);
                }
            }
            ReplayEvent::CcdImpact {
                bodies,
                fraction,
                position,
            } => {
                map.insert("type".into(), Value::String("ccd_impact".into()));
                map.insert(
                    "bodies".into(),
                    Value::Array(vec![Value::from(bodies[0]), Value::from(bodies[1])]),
                );
                map.insert("fraction".into(), json_num(*fraction, "fraction")?);
                map.insert("position".into(), json_pair(*position, "position")?);
            }
            ReplayEvent::SensorEnter {
                bodies,
                continuous,
                position,
            } => {
                map.insert("type".into(), Value::String("sensor_enter".into()));
                map.insert(
                    "bodies".into(),
                    Value::Array(vec![Value::from(bodies[0]), Value::from(bodies[1])]),
                );
                map.insert("continuous".into(), Value::Bool(*continuous));
                if let Some(pos) = position {
                    map.insert("position".into(), json_pair(*pos, "position")?);
                }
            }
            ReplayEvent::SensorExit {
                bodies,
                continuous,
                position,
            } => {
                map.insert("type".into(), Value::String("sensor_exit".into()));
                map.insert(
                    "bodies".into(),
                    Value::Array(vec![Value::from(bodies[0]), Value::from(bodies[1])]),
                );
                map.insert("continuous".into(), Value::Bool(*continuous));
                if let Some(pos) = position {
                    map.insert("position".into(), json_pair(*pos, "position")?);
                }
            }
            ReplayEvent::Custom {
                kind,
                message,
                position,
            } => {
                map.insert("type".into(), Value::String("custom".into()));
                map.insert("kind".into(), Value::String(kind.clone()));
                map.insert("message".into(), Value::String(message.clone()));
                if let Some(pos) = position {
                    map.insert("position".into(), json_pair(*pos, "position")?);
                }
            }
        }
        Ok(Value::Object(map))
    }

    fn encode_metric(metric: &ReplayMetric) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        map.insert("key".into(), Value::String(metric.key.clone()));
        map.insert("value".into(), json_num(metric.value, "value")?);
        Ok(Value::Object(map))
    }

    fn encode_frame(frame: &ReplayFrame) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        map.insert("tick".into(), Value::from(frame.tick));
        map.insert(
            "bodies".into(),
            Value::Array(
                frame
                    .bodies
                    .iter()
                    .map(encode_body)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        );
        map.insert(
            "rays".into(),
            Value::Array(
                frame
                    .rays
                    .iter()
                    .map(encode_ray)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        );
        map.insert(
            "events".into(),
            Value::Array(
                frame
                    .events
                    .iter()
                    .map(encode_event)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        );
        map.insert(
            "metrics".into(),
            Value::Array(
                frame
                    .metrics
                    .iter()
                    .map(encode_metric)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        );
        Ok(Value::Object(map))
    }

    fn encode_trace(trace: &ReplayTrace) -> Result<Value, ReplayJsonError> {
        let mut map = Map::new();
        map.insert("format_version".into(), Value::from(trace.format_version));
        map.insert("title".into(), Value::String(trace.title.clone()));
        map.insert("step_hz".into(), Value::from(trace.step_hz));
        map.insert(
            "frames".into(),
            Value::Array(
                trace
                    .frames
                    .iter()
                    .map(encode_frame)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        );
        Ok(Value::Object(map))
    }

    fn as_obj<'a>(value: &'a Value, ctx: &str) -> Result<&'a Map<String, Value>, ReplayJsonError> {
        value
            .as_object()
            .ok_or_else(|| schema(format!("{ctx} must be an object")))
    }

    fn req<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a Value, ReplayJsonError> {
        obj.get(key)
            .ok_or_else(|| schema(format!("missing required field \"{key}\"")))
    }

    fn get_u64(obj: &Map<String, Value>, key: &str) -> Result<u64, ReplayJsonError> {
        req(obj, key)?
            .as_u64()
            .ok_or_else(|| schema(format!("{key} must be an unsigned integer")))
    }

    fn get_u32(obj: &Map<String, Value>, key: &str) -> Result<u32, ReplayJsonError> {
        let raw = get_u64(obj, key)?;
        u32::try_from(raw).map_err(|_| schema(format!("{key} exceeds u32 range")))
    }

    fn get_f64(obj: &Map<String, Value>, key: &str) -> Result<f64, ReplayJsonError> {
        req(obj, key)?
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| schema(format!("{key} must be a finite number")))
    }

    fn get_bool(obj: &Map<String, Value>, key: &str) -> Result<bool, ReplayJsonError> {
        req(obj, key)?
            .as_bool()
            .ok_or_else(|| schema(format!("{key} must be a boolean")))
    }

    fn get_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, ReplayJsonError> {
        req(obj, key)?
            .as_str()
            .ok_or_else(|| schema(format!("{key} must be a string")))
    }

    fn get_pair(obj: &Map<String, Value>, key: &str) -> Result<[f64; 2], ReplayJsonError> {
        let arr = req(obj, key)?
            .as_array()
            .ok_or_else(|| schema(format!("{key} must be a 2-element array")))?;
        if arr.len() != 2 {
            return Err(schema(format!("{key} must have length 2")));
        }
        let x = arr[0]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| schema(format!("{key}[0] must be finite")))?;
        let y = arr[1]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| schema(format!("{key}[1] must be finite")))?;
        Ok([clean_scalar(x), clean_scalar(y)])
    }

    fn opt_pair(obj: &Map<String, Value>, key: &str) -> Result<Option<[f64; 2]>, ReplayJsonError> {
        match obj.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(_) => get_pair(obj, key).map(Some),
        }
    }

    fn get_body_pair(obj: &Map<String, Value>, key: &str) -> Result<[u64; 2], ReplayJsonError> {
        let arr = req(obj, key)?
            .as_array()
            .ok_or_else(|| schema(format!("{key} must be a 2-element body ID array")))?;
        if arr.len() != 2 {
            return Err(schema(format!("{key} must have length 2")));
        }
        let a = arr[0]
            .as_u64()
            .ok_or_else(|| schema(format!("{key}[0] must be a u64")))?;
        let b = arr[1]
            .as_u64()
            .ok_or_else(|| schema(format!("{key}[1] must be a u64")))?;
        Ok([a, b])
    }

    fn decode_collider(value: &Value) -> Result<ReplayCollider, ReplayJsonError> {
        let obj = as_obj(value, "collider")?;
        let shape = match get_str(obj, "shape")? {
            "circle" => ReplayColliderShape::Circle {
                radius: get_f64(obj, "radius")?,
            },
            "box" => ReplayColliderShape::Box {
                half_extents: get_pair(obj, "half_extents")?,
            },
            other => return Err(schema(format!("unsupported collider shape \"{other}\""))),
        };
        let sensor = obj.get("sensor").and_then(Value::as_bool).unwrap_or(false);
        let continuous_sensor = obj
            .get("continuous_sensor")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let user_data = obj.get("user_data").and_then(Value::as_u64).unwrap_or(0);
        Ok(ReplayCollider {
            shape,
            sensor,
            continuous_sensor,
            user_data,
        })
    }

    fn decode_body(value: &Value) -> Result<ReplayBody, ReplayJsonError> {
        let obj = as_obj(value, "body")?;
        let mode = match get_str(obj, "mode")? {
            "static" => ReplayBodyKind::Static,
            "kinematic" => ReplayBodyKind::Kinematic,
            "dynamic" => ReplayBodyKind::Dynamic,
            other => return Err(schema(format!("unknown body mode \"{other}\""))),
        };
        let collider = match obj.get("collider") {
            None | Some(Value::Null) => None,
            Some(v) => Some(decode_collider(v)?),
        };
        Ok(ReplayBody {
            id: get_u64(obj, "id")?,
            mode,
            position: get_pair(obj, "position")?,
            angle: clean_scalar(get_f64(obj, "angle")?),
            linear_velocity: get_pair(obj, "linear_velocity")?,
            angular_velocity: clean_scalar(get_f64(obj, "angular_velocity")?),
            user_data: obj.get("user_data").and_then(Value::as_u64).unwrap_or(0),
            collider,
        })
    }

    fn decode_ray(value: &Value) -> Result<ReplayRay, ReplayJsonError> {
        let obj = as_obj(value, "ray")?;
        Ok(ReplayRay {
            origin: get_pair(obj, "origin")?,
            end: get_pair(obj, "end")?,
            hit: get_bool(obj, "hit")?,
            label: get_str(obj, "label")?.to_owned(),
        })
    }

    fn decode_event(value: &Value) -> Result<ReplayEvent, ReplayJsonError> {
        let obj = as_obj(value, "event")?;
        match get_str(obj, "type")? {
            "contact" => Ok(ReplayEvent::Contact {
                bodies: get_body_pair(obj, "bodies")?,
                begin: get_bool(obj, "begin")?,
                position: opt_pair(obj, "position")?,
            }),
            "ccd_impact" => Ok(ReplayEvent::CcdImpact {
                bodies: get_body_pair(obj, "bodies")?,
                fraction: clean_scalar(get_f64(obj, "fraction")?),
                position: get_pair(obj, "position")?,
            }),
            "sensor_enter" => Ok(ReplayEvent::SensorEnter {
                bodies: get_body_pair(obj, "bodies")?,
                continuous: get_bool(obj, "continuous")?,
                position: opt_pair(obj, "position")?,
            }),
            "sensor_exit" => Ok(ReplayEvent::SensorExit {
                bodies: get_body_pair(obj, "bodies")?,
                continuous: get_bool(obj, "continuous")?,
                position: opt_pair(obj, "position")?,
            }),
            "custom" => Ok(ReplayEvent::Custom {
                kind: get_str(obj, "kind")?.to_owned(),
                message: get_str(obj, "message")?.to_owned(),
                position: opt_pair(obj, "position")?,
            }),
            other => Err(schema(format!("unknown event type \"{other}\""))),
        }
    }

    fn decode_metric(value: &Value) -> Result<ReplayMetric, ReplayJsonError> {
        let obj = as_obj(value, "metric")?;
        Ok(ReplayMetric {
            key: get_str(obj, "key")?.to_owned(),
            value: clean_scalar(get_f64(obj, "value")?),
        })
    }

    fn decode_frame(value: &Value) -> Result<ReplayFrame, ReplayJsonError> {
        let obj = as_obj(value, "frame")?;
        let bodies = req(obj, "bodies")?
            .as_array()
            .ok_or_else(|| schema("frame.bodies must be an array"))?
            .iter()
            .map(decode_body)
            .collect::<Result<Vec<_>, _>>()?;
        let rays = obj
            .get("rays")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(decode_ray).collect::<Result<Vec<_>, _>>())
            .transpose()?
            .unwrap_or_default();
        let events = obj
            .get("events")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(decode_event).collect::<Result<Vec<_>, _>>())
            .transpose()?
            .unwrap_or_default();
        let metrics = obj
            .get("metrics")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(decode_metric).collect::<Result<Vec<_>, _>>())
            .transpose()?
            .unwrap_or_default();
        Ok(ReplayFrame {
            tick: get_u64(obj, "tick")?,
            bodies,
            rays,
            events,
            metrics,
        })
    }

    fn decode_trace(value: &Value) -> Result<ReplayTrace, ReplayJsonError> {
        let obj = as_obj(value, "replay trace")?;
        let format_version = get_u32(obj, "format_version")?;
        if format_version != REPLAY_FORMAT_VERSION {
            return Err(schema(format!(
                "unsupported replay format_version {format_version} (expected {REPLAY_FORMAT_VERSION})"
            )));
        }
        let step_hz = get_u32(obj, "step_hz")?;
        if step_hz == 0 {
            return Err(schema("step_hz must be >= 1"));
        }
        let frames = req(obj, "frames")?
            .as_array()
            .ok_or_else(|| schema("frames must be an array"))?
            .iter()
            .map(decode_frame)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ReplayTrace {
            format_version,
            title: get_str(obj, "title")?.to_owned(),
            step_hz,
            frames,
        })
    }
}

#[cfg(feature = "scene-json")]
pub use json_codec::ReplayJsonError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::query::{GeometryFilter2d, QueryMode2d};
    use crate::physics::{
        BodyDesc2d, BodyMode2d, CcdConfig2d, ColliderDesc2d, MassProperties2d, Material2d, Pose2d,
        RestitutionCombine2d, StepConfig2d, Velocity2d,
    };

    fn run_sample_simulation() -> ReplayTrace {
        let mut world = PhysicsWorld2d::with_step_config(StepConfig2d {
            frequency_hz: 60,
            gravity: [0.0, -9.81],
            ..StepConfig2d::default()
        })
        .unwrap();
        world.set_restitution_combine(RestitutionCombine2d::Maximum);
        world.set_contact_tracking(true);
        world.set_ccd_config(CcdConfig2d::default()).unwrap();

        // 1: Arena floor
        let floor = world
            .create_body(
                BodyDesc2d::new(
                    Pose2d {
                        position: [0.0, -3.5],
                        angle: 0.0,
                    },
                    BodyMode2d::Static,
                )
                .with_user_data(100),
            )
            .unwrap();
        world
            .attach_collider(
                floor,
                ColliderDesc2d::new(Shape2d::Box {
                    half_extents: [7.0, 0.4],
                })
                .with_user_data(100),
            )
            .unwrap();

        // 2: Angled deflector bumper
        let bumper = world
            .create_body(
                BodyDesc2d::new(
                    Pose2d {
                        position: [-1.2, -1.0],
                        angle: -0.38,
                    },
                    BodyMode2d::Static,
                )
                .with_user_data(200),
            )
            .unwrap();
        let mut bumper_col = ColliderDesc2d::new(Shape2d::Box {
            half_extents: [2.0, 0.25],
        })
        .with_user_data(2001);
        bumper_col.material = Material2d {
            friction: 0.05,
            restitution: 0.92,
        };
        world.attach_collider(bumper, bumper_col).unwrap();

        // 3: Circular bounce post
        let post = world
            .create_body(
                BodyDesc2d::new(
                    Pose2d {
                        position: [2.6, -1.1],
                        angle: 0.0,
                    },
                    BodyMode2d::Static,
                )
                .with_user_data(201),
            )
            .unwrap();
        let mut post_col =
            ColliderDesc2d::new(Shape2d::Circle { radius: 0.55 }).with_user_data(2011);
        post_col.material = Material2d {
            friction: 0.05,
            restitution: 0.9,
        };
        world.attach_collider(post, post_col).unwrap();

        // 4: Continuous sensor gate along the bounce path
        let gate = world
            .create_body(
                BodyDesc2d::new(
                    Pose2d {
                        position: [1.0, -0.3],
                        angle: 0.0,
                    },
                    BodyMode2d::Static,
                )
                .with_user_data(500),
            )
            .unwrap();
        let mut gate_col = ColliderDesc2d::new(Shape2d::Box {
            half_extents: [0.3, 1.4],
        })
        .with_user_data(5001);
        gate_col.sensor = true;
        let gate_cid = world.attach_collider(gate, gate_col).unwrap();
        world.set_sensor_continuous(gate_cid, true).unwrap();

        // 5: Dynamic high-speed orb with CCD enabled
        let ball = world
            .create_body(
                BodyDesc2d::new(
                    Pose2d {
                        position: [-2.4, 2.6],
                        angle: 0.0,
                    },
                    BodyMode2d::Dynamic {
                        velocity: Velocity2d {
                            linear: [3.2, -6.5],
                            angular: 1.5,
                        },
                        mass: MassProperties2d {
                            mass: 0.8,
                            bare_inertia: 0.14,
                        },
                    },
                )
                .with_user_data(1),
            )
            .unwrap();
        let mut ball_col = ColliderDesc2d::new(Shape2d::Circle { radius: 0.35 }).with_user_data(10);
        ball_col.material = Material2d {
            friction: 0.1,
            restitution: 0.88,
        };
        world.attach_collider(ball, ball_col).unwrap();
        world.set_body_ccd(ball, true).unwrap();

        let mut recorder = ReplayRecorder::new("Pinball Bounce & Continuous Sensor Gate", 60);
        let mut score = 0.0_f64;

        for tick in 0..60_u64 {
            if tick > 0 {
                world.step().unwrap();
            }
            recorder.record_world(tick, &world);

            let ball_state = world.body(ball).unwrap();
            let speed = (ball_state.velocity.linear[0].powi(2)
                + ball_state.velocity.linear[1].powi(2))
            .sqrt();

            // Cast a forward lookahead ray along the ball's velocity vector.
            if speed > 0.1 {
                let dir = [
                    ball_state.velocity.linear[0] / speed,
                    ball_state.velocity.linear[1] / speed,
                ];
                let max_dist = 3.5;
                let mut hit = false;
                let mut end = [
                    ball_state.pose.position[0] + dir[0] * max_dist,
                    ball_state.pose.position[1] + dir[1] * max_dist,
                ];
                let filter = GeometryFilter2d {
                    include_sensors: false,
                    exclude_body: Some(ball),
                    ..GeometryFilter2d::default()
                };
                if let Ok(res) = world.queries().ray(
                    ball_state.pose.position,
                    dir,
                    max_dist,
                    QueryMode2d::Closest,
                    filter,
                ) && let Some(impact) = res.hits.first().and_then(|h| h.impact)
                {
                    hit = true;
                    end = impact.position;
                }
                recorder.record_ray(ball_state.pose.position, end, hit, "vel_lookahead");
            }

            // Award score on bumper/sensor events observed this tick.
            let frame_events = recorder.trace().frames.last().unwrap().events.clone();
            for ev in &frame_events {
                match ev {
                    ReplayEvent::Contact {
                        begin: true,
                        position,
                        ..
                    } => {
                        score += 50.0;
                        recorder.record_event(ReplayEvent::Custom {
                            kind: "score".into(),
                            message: "+50 Impact".into(),
                            position: *position,
                        });
                    }
                    ReplayEvent::CcdImpact { position, .. } => {
                        score += 50.0;
                        recorder.record_event(ReplayEvent::Custom {
                            kind: "score".into(),
                            message: "+50 CCD Impact".into(),
                            position: Some(*position),
                        });
                    }
                    ReplayEvent::SensorEnter {
                        continuous: true,
                        position,
                        ..
                    } => {
                        score += 250.0;
                        recorder.record_event(ReplayEvent::Custom {
                            kind: "gate".into(),
                            message: "+250 Continuous Gate".into(),
                            position: *position,
                        });
                    }
                    _ => {}
                }
            }

            recorder.record_metric("ball_speed", (speed * 100.0).round() / 100.0);
            recorder.record_metric("score", score);
        }

        recorder.finish()
    }

    #[test]
    fn replay_recorder_is_deterministic_and_captures_bodies_rays_metrics_and_events() {
        let trace_a = run_sample_simulation();
        let trace_b = run_sample_simulation();
        assert_eq!(trace_a, trace_b);
        assert_eq!(trace_a.format_version, REPLAY_FORMAT_VERSION);
        assert_eq!(trace_a.step_hz, 60);
        assert_eq!(trace_a.frames.len(), 60);
        assert_eq!(trace_a.frames[0].bodies.len(), 5);
        assert!(trace_a.frames.iter().any(|f| !f.rays.is_empty()));
        assert!(
            trace_a
                .frames
                .iter()
                .any(|f| f.events.iter().any(|e| matches!(
                    e,
                    ReplayEvent::Contact { begin: true, .. } | ReplayEvent::CcdImpact { .. }
                )))
        );
        assert!(
            trace_a
                .frames
                .iter()
                .any(|f| f.events.iter().any(|e| matches!(
                    e,
                    ReplayEvent::SensorEnter {
                        continuous: true,
                        ..
                    }
                )))
        );
    }

    #[cfg(feature = "scene-json")]
    #[test]
    fn replay_trace_json_round_trips_losslessly() {
        let trace = run_sample_simulation();
        let json = trace.to_json_pretty().expect("trace should serialize");
        let parsed = ReplayTrace::from_json_str(&json).expect("trace JSON should deserialize");
        assert_eq!(trace, parsed);
    }

    #[cfg(feature = "scene-json")]
    #[test]
    fn sample_replay_json_matches_live_schema_and_simulation() {
        const SAMPLE_REPLAY: &str = include_str!("../../../tools/sample_replay.json");
        let parsed = ReplayTrace::from_json_str(SAMPLE_REPLAY)
            .expect("tools/sample_replay.json must parse via ReplayTrace::from_json_str");
        assert_eq!(parsed.format_version, REPLAY_FORMAT_VERSION);
        assert_eq!(parsed.step_hz, 60);
        assert_eq!(parsed.frames.len(), 60);
        assert_eq!(parsed, run_sample_simulation());
    }
}
