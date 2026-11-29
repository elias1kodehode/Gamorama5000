use std::time::Duration;

use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, Draw2d, InputState, Key, Transform2d, WindowConfig,
};

const WORLD_EDGE: f32 = 3200.0;
const GRID_SPACING: i16 = 100;

#[derive(Default)]
pub(super) struct Scene {
    pub(super) player: [f32; 2],
    camera_position: [f64; 2],
    rotation: f64,
    log_zoom: f64,
}

pub(super) fn run(config: WindowConfig) -> Result<(), ApplicationError> {
    println!("WASD player | arrows pan | Q/E rotate | Z/X zoom | R reset camera");
    let mut scene = Scene::new();
    gamorama5000_engine::run(config, |delta, input, draw| {
        scene.update(delta, input);
        scene.draw(input, draw);
    })
}

impl Scene {
    pub(super) fn new() -> Self {
        Self {
            player: [-165.0, 125.0],
            ..Self::default()
        }
    }

    pub(super) fn camera(&self) -> Camera2d {
        Camera2d::new(self.camera_position, self.rotation, self.log_zoom.exp2())
            .expect("bounded sandbox camera")
    }

    pub(super) fn update(&mut self, delta: Duration, input: &InputState) {
        let dt = delta.as_secs_f64();
        let player = direction(input, Key::A, Key::D, Key::W, Key::S);
        for (position, axis) in self.player.iter_mut().zip(player) {
            *position = (*position + (axis * dt * 260.0) as f32).clamp(-WORLD_EDGE, WORLD_EDGE);
        }
        self.update_camera(delta, input, Key::R);
    }

    pub(super) fn update_camera(&mut self, delta: Duration, input: &InputState, reset: Key) {
        let dt = delta.as_secs_f64();
        if input.is_key_pressed(reset) {
            self.camera_position = [0.0; 2];
            self.rotation = 0.0;
            self.log_zoom = 0.0;
            return;
        }
        let pan = direction(
            input,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        );
        for (position, axis) in self.camera_position.iter_mut().zip(pan) {
            let edge = f64::from(WORLD_EDGE);
            *position = (*position + axis * dt * 360.0).clamp(-edge, edge);
        }
        self.rotation = (self.rotation + axis(input, Key::Q, Key::E) * dt * 1.5)
            .rem_euclid(std::f64::consts::TAU);
        self.log_zoom = (self.log_zoom + axis(input, Key::X, Key::Z) * dt * 1.8).clamp(-2.0, 2.0);
    }

    fn draw(&self, input: &InputState, draw: &mut Draw2d) {
        let camera = self.camera();
        let viewport = draw.viewport_size();
        draw.set_clear_color(Color::rgba(0.012, 0.019, 0.032, 1.0));
        draw.set_camera(camera);
        draw_grid(draw);
        draw_objects(draw, self.player);

        if let Some((x, y)) = input.cursor_position()
            && let Some([world_x, world_y]) = camera.screen_to_world([x, y], viewport)
        {
            let pink = Color::rgba(1.0, 0.28, 0.51, 1.0);
            let marker = Transform2d::new(
                [world_x, world_y],
                std::f64::consts::FRAC_PI_4,
                self.log_zoom.exp2().recip(),
            )
            .expect("bounded sandbox marker");
            draw.set_transform(marker);
            draw.stroke_rectangle(-10.0, -10.0, 20.0, 20.0, 2.0, pink);
        }

        draw.reset_transform();
        draw.clear_camera();
        draw_crosshair(draw, [viewport.0 * 0.5, viewport.1 * 0.5]);
    }
}

pub(super) fn draw_grid(draw: &mut Draw2d) {
    let grid = Color::rgba(0.038, 0.060, 0.085, 1.0);
    let axis_x = Color::rgba(0.19, 0.32, 0.39, 1.0);
    let axis_y = Color::rgba(0.20, 0.25, 0.32, 1.0);
    for index in -32..=32 {
        if index == 0 {
            continue;
        }
        let mark = f32::from(index * GRID_SPACING);
        draw.draw_line([mark, -WORLD_EDGE], [mark, WORLD_EDGE], 1.3, grid);
        draw.draw_line([-WORLD_EDGE, mark], [WORLD_EDGE, mark], 1.3, grid);
    }
    draw.draw_line([-WORLD_EDGE, 0.0], [WORLD_EDGE, 0.0], 2.5, axis_x);
    for index in -32..32 {
        let mark = f32::from(index * GRID_SPACING);
        draw.draw_line([0.0, mark], [0.0, mark + 64.0], 2.5, axis_y);
    }
}

fn draw_objects(draw: &mut Draw2d, player: [f32; 2]) {
    let cyan = Color::rgba(0.10, 0.62, 0.85, 1.0);
    let gold = Color::rgba(0.97, 0.53, 0.10, 1.0);
    let mint = Color::rgba(0.12, 0.68, 0.39, 1.0);
    let ink = Color::rgba(0.025, 0.056, 0.075, 1.0);

    draw.set_transform(Transform2d::new([-275.0, -125.0], 0.45, 1.0).unwrap());
    draw.fill_rectangle(-62.0, -36.0, 124.0, 72.0, cyan);
    draw.draw_line([-37.0, 0.0], [35.0, 0.0], 5.0, ink);
    draw.fill_triangle([47.0, 0.0], [27.0, -14.0], [27.0, 14.0], ink);

    draw.set_transform(Transform2d::new([218.0, -96.0], -0.30, 1.9).unwrap());
    draw.fill_triangle([-37.0, 27.0], [3.0, -34.0], [38.0, 27.0], gold);
    draw.stroke_circle(3.0, 1.0, 47.0, 3.0, gold);
    draw.fill_circle(3.0, 5.0, 11.0, ink);

    draw.set_transform(Transform2d::new([260.0, 140.0], 0.22, 1.0).unwrap());
    draw.stroke_rectangle(-83.0, -54.0, 166.0, 108.0, 5.0, cyan);
    draw.fill_circle(-27.0, 0.0, 39.0, cyan);
    draw.stroke_circle(22.0, 0.0, 41.0, 11.0, Color::rgba(1.0, 0.51, 0.12, 0.64));

    draw.set_transform(Transform2d::new(player.map(f64::from), -0.16, 1.0).unwrap());
    draw.fill_rectangle(-42.0, -26.0, 84.0, 52.0, mint);
    draw.stroke_rectangle(-42.0, -26.0, 84.0, 52.0, 3.0, ink);
    draw.fill_triangle([-13.0, -11.0], [16.0, 0.0], [-13.0, 11.0], ink);
    draw.reset_transform();
}

fn draw_crosshair(draw: &mut Draw2d, [x, y]: [f32; 2]) {
    let white = Color::rgba(0.91, 0.96, 1.0, 1.0);
    for sign in [-1.0, 1.0] {
        draw.draw_line([x + sign * 11.0, y], [x + sign * 20.0, y], 2.0, white);
        draw.draw_line([x, y + sign * 11.0], [x, y + sign * 20.0], 2.0, white);
    }
}

fn axis(input: &InputState, negative: Key, positive: Key) -> f64 {
    f64::from(i8::from(input.is_key_down(positive)) - i8::from(input.is_key_down(negative)))
}

fn direction(input: &InputState, left: Key, right: Key, up: Key, down: Key) -> [f64; 2] {
    let [x, y] = [axis(input, left, right), axis(input, up, down)];
    let length = x.hypot(y).max(1.0);
    [x / length, y / length]
}
