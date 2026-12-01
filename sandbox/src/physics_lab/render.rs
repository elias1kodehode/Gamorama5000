use gamorama5000_engine::physics::runtime::PresentationScale2d;
use gamorama5000_engine::physics::{BodyKind, Shape2d};
use gamorama5000_engine::{Camera2d, Color, Draw2d};

use super::model::{Gesture, Lab, RayResult, Tool, aim_impulse};

const OVERLAY_LIMIT: usize = 120;

fn picture(scale: PresentationScale2d, [x, y]: [f64; 2]) -> [f32; 2] {
    [scale.length(x) as f32, scale.length(-y) as f32]
}

impl Lab {
    pub(super) fn draw(&self, camera: Camera2d, pointer: Option<[f64; 2]>, draw: &mut Draw2d) {
        let ink = Color::rgba(0.022, 0.036, 0.056, 1.0);
        let gold = Color::rgba(1.0, 0.70, 0.19, 1.0);
        let blue = Color::rgba(0.15, 0.54, 0.93, 1.0);
        let neutral = Color::rgba(0.32, 0.40, 0.50, 1.0);
        let pale = Color::rgba(0.70, 0.78, 0.87, 1.0);
        draw.set_clear_color(ink);
        draw.set_camera(camera);
        let scale = self.runtime.scale();
        let world = self.runtime.physics();
        let mut overlay_count = 0;
        for (body, state) in world.bodies() {
            let Some(entity) = self.runtime.entity_for(body) else {
                continue;
            };
            let Some(pose) = self.runtime.presentation(entity) else {
                continue;
            };
            let Some(collider) = state.collider else {
                continue;
            };
            let Ok(c) = world.collider(collider) else {
                continue;
            };
            let selected = self.selected == Some(body);
            let dynamic = state.kind == BodyKind::Dynamic;
            let filled = if dynamic {
                match c.desc.shape {
                    Shape2d::Circle { .. } => blue,
                    Shape2d::Box { .. } => gold,
                }
            } else {
                neutral
            };
            draw.set_transform(pose.transform());
            let outline = self.overlays > 0 || c.desc.sensor || selected;
            let edge = if c.desc.sensor { gold } else { pale };
            let reach = match c.desc.shape {
                Shape2d::Circle { radius } => {
                    let r = scale.length(radius) as f32;
                    if !c.desc.sensor {
                        draw.fill_circle(0.0, 0.0, r, filled);
                    }
                    if outline {
                        draw.stroke_circle(0.0, 0.0, r, 1.5, edge);
                    }
                    if selected {
                        draw.stroke_circle(0.0, 0.0, r + 5.0, 2.5, Color::WHITE);
                    }
                    r
                }
                Shape2d::Box { half_extents } => {
                    let [w, h] = half_extents.map(|v| scale.length(v) as f32);
                    if !c.desc.sensor {
                        draw.fill_rectangle(-w, -h, 2.0 * w, 2.0 * h, filled);
                    }
                    if outline {
                        draw.stroke_rectangle(
                            -w,
                            -h,
                            2.0 * w,
                            2.0 * h,
                            if c.desc.sensor { 2.5 } else { 1.5 },
                            edge,
                        );
                    }
                    if selected {
                        draw.stroke_rectangle(
                            -w - 5.0,
                            -h - 5.0,
                            2.0 * w + 10.0,
                            2.0 * h + 10.0,
                            2.5,
                            Color::WHITE,
                        );
                    }
                    w
                }
            };
            if dynamic && (selected || state.velocity.angular.abs() > 0.02) {
                draw.draw_line([0.0; 2], [reach * 0.83, 0.0], 2.5, ink);
                draw.fill_circle(0.0, 0.0, 2.5, Color::WHITE);
            }
            draw.reset_transform();
            if self.overlays >= 2 && dynamic && (overlay_count < OVERLAY_LIMIT || selected) {
                if !selected {
                    overlay_count += 1;
                }
                let aim = state.velocity.linear.map(|v| (v * 0.20).clamp(-2.0, 2.0));
                let start = picture(scale, state.pose.position);
                let end = picture(
                    scale,
                    [
                        state.pose.position[0] + aim[0],
                        state.pose.position[1] + aim[1],
                    ],
                );
                draw.draw_line(start, end, 1.75, Color::WHITE);
                if self.overlays == 3
                    && let Ok(bounds) = world.collider_bounds(collider)
                {
                    let [x, y] = picture(scale, [bounds.min[0], bounds.max[1]]);
                    let span = [
                        scale.length(bounds.max[0] - bounds.min[0]) as f32,
                        scale.length(bounds.max[1] - bounds.min[1]) as f32,
                    ];
                    draw.stroke_rectangle(
                        x,
                        y,
                        span[0],
                        span[1],
                        0.9,
                        Color::rgba(0.52, 0.66, 0.80, 0.75),
                    );
                }
            }
        }
        if let Some(Gesture::Aim(body)) = self.gesture
            && let Some(target) = pointer
            && let Ok((state, _)) = self.live_object(body)
            && let Ok(j) = aim_impulse(state.pose.position, target)
        {
            let a = picture(scale, state.pose.position);
            let b = picture(
                scale,
                [
                    state.pose.position[0] + j[0] / 2.5,
                    state.pose.position[1] + j[1] / 2.5,
                ],
            );
            arrow(draw, a, b, 3.0, gold);
        }
        if let Some(ray) = self.ray {
            let from = picture(scale, ray.from);
            let to = picture(scale, ray.to);
            match ray.result {
                RayResult::Hit(hit) => {
                    draw.draw_line(from, to, 1.0, pale);
                    let [x, y] = picture(scale, hit.position);
                    draw.draw_line(from, [x, y], 2.25, blue);
                    draw.fill_triangle([x, y - 7.0], [x + 7.0, y], [x, y + 7.0], gold);
                    draw.fill_triangle([x, y - 7.0], [x, y + 7.0], [x - 7.0, y], gold);
                    if let Some([nx, ny]) = hit.normal {
                        arrow(
                            draw,
                            [x, y],
                            [x + nx as f32 * 28.0, y - ny as f32 * 28.0],
                            2.0,
                            Color::WHITE,
                        );
                    }
                }
                RayResult::Miss => {
                    draw.draw_line(from, to, 1.5, pale);
                    draw.stroke_circle(to[0], to[1], 5.0, 1.5, pale);
                }
                RayResult::Rejected => {
                    let [x, y] = to;
                    draw.draw_line([x - 7.0, y - 7.0], [x + 7.0, y + 7.0], 2.0, gold);
                    draw.draw_line([x + 7.0, y - 7.0], [x - 7.0, y + 7.0], 2.0, gold);
                }
            }
        } else if let Some(p) = pointer
            && matches!(self.tool, Tool::Circle | Tool::Box)
        {
            let [x, y] = picture(scale, p);
            let r = scale.length(self.spawn.settings().0) as f32;
            if self.tool == Tool::Circle {
                draw.stroke_circle(x, y, r, 1.3, pale);
            } else {
                draw.stroke_rectangle(x - r, y - 0.78 * r, 2.0 * r, 1.56 * r, 1.3, pale);
            }
        }
        draw.clear_camera();
        if self.runtime.is_paused() {
            for x in [20.0, 33.0] {
                draw.fill_rectangle(x, 20.0, 6.0, 22.0, Color::WHITE);
            }
        }
        if self.fault.is_some() {
            draw.stroke_rectangle(14.0, 14.0, 32.0, 34.0, 2.0, gold);
            draw.draw_line([54.0, 16.0], [70.0, 46.0], 3.0, gold);
            draw.draw_line([70.0, 16.0], [54.0, 46.0], 3.0, gold);
        }
    }
}

fn arrow(draw: &mut Draw2d, a: [f32; 2], b: [f32; 2], width: f32, color: Color) {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let length = dx.hypot(dy);
    if length < 1.0 {
        return;
    }
    let [ux, uy] = [dx / length, dy / length];
    let head = length.min(10.0);
    draw.draw_line(a, b, width, color);
    draw.fill_triangle(
        b,
        [
            b[0] - ux * head - uy * head * 0.4,
            b[1] - uy * head + ux * head * 0.4,
        ],
        [
            b[0] - ux * head + uy * head * 0.4,
            b[1] - uy * head - ux * head * 0.4,
        ],
        color,
    );
}
