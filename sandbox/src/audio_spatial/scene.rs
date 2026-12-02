use gamorama5000_engine::Draw2d;
use gamorama5000_engine::audio::{AudioError, VoiceHandle};
use gamorama5000_engine::physics::events::{ContactEvent, ContactTransition};
use gamorama5000_engine::physics::runtime::{
    PhysicsRuntime2d, PresentationScale2d, RuntimeError, UpdateReport,
};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyId, BodyKind, BodyMode2d, ColliderDesc2d, MassProperties2d, Pose2d, Shape2d,
    StepConfig2d, Velocity2d,
};

use super::{Point, Screen, blue, gold, neutral};

#[cfg(test)]
mod tests;

pub(super) struct Stage {
    pub runtime: PhysicsRuntime2d,
    pub emitter: Point,
    pub loop_voice: Option<VoiceHandle>,
    pub variant: bool,
    pub delivery: ContactDelivery,
    bodies: Vec<BodyId>,
}

impl Stage {
    pub fn build(variant: bool, reject: bool) -> Result<Self, RuntimeError> {
        let mut runtime = runtime()?;
        let mut bodies = Vec::new();
        for (position, half_extents, sensor) in [
            ([0.0, -4.4], [8.3, 0.3], false),
            ([-8.2, 0.0], [0.2, 4.2], false),
            ([8.2, 0.0], [0.2, 4.2], false),
            ([-4.0, 1.0], [0.8, 0.32], true),
        ] {
            bodies.push(add_body(
                &mut runtime,
                position,
                BodyMode2d::Static,
                Shape2d::Box { half_extents },
                sensor,
            )?);
        }
        for (position, vx, radius) in [
            ([-4.0, 3.6], 0.0, 0.55),
            ([0.0, 2.5], 2.2, 0.75),
            ([4.0, 3.0], -1.6, if reject { 0.0 } else { 0.5 }),
        ] {
            let position = if variant {
                [position[0], position[1] - 0.5]
            } else {
                position
            };
            bodies.push(add_body(
                &mut runtime,
                position,
                dynamic(vx),
                Shape2d::Circle { radius },
                false,
            )?);
        }
        Ok(Self {
            runtime,
            emitter: [if variant { 4.0 } else { -1.0 }, -2.0],
            loop_voice: None,
            variant,
            delivery: ContactDelivery::default(),
            bodies,
        })
    }

    pub fn draw(&self, screen: Screen, draw: &mut Draw2d) {
        for &body in &self.bodies {
            let Ok(state) = self.runtime.physics().body(body) else {
                continue;
            };
            let Some(collider) = state
                .collider
                .and_then(|id| self.runtime.physics().collider(id).ok())
            else {
                continue;
            };
            let [x, y] = screen.project(state.pose.position);
            match collider.desc.shape {
                Shape2d::Circle { radius } => {
                    let color = if self.variant { gold() } else { blue() };
                    let radius = screen.scale * radius as f32;
                    draw.fill_circle(x, y, radius, color);
                    let (sin, cos) = state.pose.angle.sin_cos();
                    draw.draw_line(
                        [x, y],
                        [x + cos as f32 * radius, y - sin as f32 * radius],
                        2.0,
                        neutral(),
                    );
                }
                Shape2d::Box {
                    half_extents: [w, h],
                } => {
                    let [w, h] = [w as f32 * screen.scale, h as f32 * screen.scale];
                    if collider.desc.sensor {
                        draw.stroke_rectangle(x - w, y - h, w * 2.0, h * 2.0, 3.0, gold());
                    } else {
                        draw.fill_rectangle(x - w, y - h, w * 2.0, h * 2.0, neutral());
                    }
                }
            }
        }
    }
}

fn runtime() -> Result<PhysicsRuntime2d, RuntimeError> {
    let mut runtime =
        PhysicsRuntime2d::new(StepConfig2d::default(), PresentationScale2d::default(), 4)?;
    runtime.set_contact_tracking(true);
    Ok(runtime)
}

fn add_body(
    runtime: &mut PhysicsRuntime2d,
    position: Point,
    mode: BodyMode2d,
    shape: Shape2d,
    sensor: bool,
) -> Result<BodyId, RuntimeError> {
    let mut collider = ColliderDesc2d::new(shape);
    collider.sensor = sensor;
    collider.material.restitution = 0.55;
    let (_, body) = runtime.spawn_bound(
        BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.0,
            },
            mode,
        },
        Some(collider),
    )?;
    Ok(body)
}

fn dynamic(vx: f64) -> BodyMode2d {
    BodyMode2d::Dynamic {
        velocity: Velocity2d {
            linear: [vx, 0.0],
            angular: 0.0,
        },
        mass: MassProperties2d {
            mass: 1.0,
            bare_inertia: 0.5,
        },
    }
}

#[derive(Default)]
pub(super) struct ContactDelivery {
    last_tick: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct ContactAudioCounts {
    pub impacts: usize,
    pub sensor_enters: usize,
    pub admitted: usize,
    pub silent: usize,
    pub rejected: usize,
}

impl ContactDelivery {
    /// Call once with the latest result from this runtime. The watermark also
    /// prevents a repeated consumption of that result, including rejected plays.
    pub fn consume(
        &mut self,
        runtime: &PhysicsRuntime2d,
        report: &UpdateReport,
        mut request: impl FnMut(ContactTransition, Point) -> Result<Option<VoiceHandle>, AudioError>,
    ) -> ContactAudioCounts {
        let mut counts = ContactAudioCounts::default();
        for batch in runtime
            .contact_batches()
            .take(usize::from(report.event_batches))
        {
            if self.last_tick.is_some_and(|tick| batch.tick <= tick) {
                continue;
            }
            self.last_tick = Some(batch.tick);
            for event in batch.events {
                let counter = match event.transition {
                    ContactTransition::PhysicalBegin => &mut counts.impacts,
                    ContactTransition::SensorEnter => &mut counts.sensor_enters,
                    _ => continue,
                };
                let Some(position) = event_position(runtime, event) else {
                    continue;
                };
                *counter += 1;
                match request(event.transition, position) {
                    Ok(Some(_)) => counts.admitted += 1,
                    Ok(None) => counts.silent += 1,
                    Err(_) => counts.rejected += 1,
                }
            }
        }
        counts
    }
}

fn event_position(runtime: &PhysicsRuntime2d, event: &ContactEvent) -> Option<Point> {
    let [a, b] = event.bodies;
    runtime.entity_for(a)?;
    runtime.entity_for(b)?;
    let a = runtime.physics().body(a).ok()?;
    let b = runtime.physics().body(b).ok()?;
    match (a.kind, b.kind) {
        (_, BodyKind::Static) => Some(a.pose.position),
        (BodyKind::Static, _) => Some(b.pose.position),
        _ => Some([0, 1].map(|axis| a.pose.position[axis] * 0.5 + b.pose.position[axis] * 0.5)),
    }
}
