use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::physics::query::{QueryFilter, RayMode, SpatialQuery};
use gamorama5000_engine::physics::runtime::PhysicsRuntime2d;
use gamorama5000_engine::physics::{BodyId, BodyKind};
use gamorama5000_engine::{Camera2d, Color, Draw2d, InputState};

#[derive(Default)]
pub(super) struct Interaction {
    enters: u64,
    exits: u64,
    highlight: Option<(BodyId, u64)>,
}

impl Interaction {
    pub(super) fn observe(&mut self, runtime: &PhysicsRuntime2d) {
        let previous = (self.enters, self.exits);
        for batch in runtime.contact_batches() {
            for event in batch.events {
                match event.transition {
                    ContactTransition::SensorEnter => {
                        self.enters = self.enters.saturating_add(1);
                        for body in event.bodies {
                            if runtime.entity_for(body).is_some()
                                && runtime
                                    .physics()
                                    .body(body)
                                    .is_ok_and(|s| s.kind == BodyKind::Dynamic)
                            {
                                self.highlight = Some((body, batch.tick.saturating_add(60)));
                            }
                        }
                    }
                    ContactTransition::SensorExit => self.exits = self.exits.saturating_add(1),
                    _ => {}
                }
            }
        }
        if (self.enters, self.exits) != previous {
            println!(
                "Physics interaction | tick {} | sensor enters {} exits {}",
                runtime.physics().completed_ticks(),
                self.enters,
                self.exits
            );
        }
    }

    pub(super) fn highlighted(&self, body: BodyId, tick: u64) -> bool {
        self.highlight
            .is_some_and(|(highlight, until)| highlight == body && tick <= until)
    }

    pub(super) fn draw_queries(
        &self,
        runtime: &mut PhysicsRuntime2d,
        camera: Camera2d,
        input: &InputState,
        draw: &mut Draw2d,
    ) {
        let scale = runtime.scale();
        let point = input
            .cursor_position()
            .and_then(|(x, y)| camera.screen_to_world([x, y], draw.viewport_size()))
            .map(|[x, y]| [x / scale.length(1.0), -y / scale.length(1.0)])
            .unwrap_or([0.0, -5.25]);
        let anchor = [0.0, 6.25];
        let filter = QueryFilter::default();
        let target = if point == anchor {
            None
        } else {
            runtime
                .query(
                    SpatialQuery::Segment {
                        from: anchor,
                        to: point,
                        mode: RayMode::Closest,
                    },
                    filter,
                )
                .ok()
                .and_then(|r| r.hits.first()?.ray.map(|ray| ray.position))
        };
        let overlaps = runtime
            .query(SpatialQuery::Point(point), filter)
            .is_ok_and(|r| !r.hits.is_empty());
        let picture = |[x, y]: [f64; 2]| [scale.length(x) as f32, scale.length(-y) as f32];
        let blue = Color::rgba(0.12, 0.52, 0.92, 1.0);
        let gold = Color::rgba(1.0, 0.71, 0.21, 1.0);
        let grey = Color::rgba(0.65, 0.71, 0.79, 1.0);
        draw.set_camera(camera);
        draw.draw_line(picture(anchor), picture(target.unwrap_or(point)), 2.0, blue);
        if let Some(target) = target {
            let [x, y] = picture(target);
            draw.fill_triangle([x, y - 7.0], [x + 7.0, y], [x, y + 7.0], gold);
            draw.fill_triangle([x, y - 7.0], [x, y + 7.0], [x - 7.0, y], gold);
        }
        let [x, y] = picture(point);
        draw.stroke_circle(
            x,
            y,
            if overlaps { 11.0 } else { 7.0 },
            2.0,
            if overlaps { gold } else { grey },
        );
        draw.clear_camera();
    }
}
