use gamorama5000_engine::ecs::Read;
use gamorama5000_engine::{
    Camera2d, Color, Draw2d, TextureError, TextureFilter, TextureHandle, TextureRegistry,
    Transform2d,
};

use super::components::{ARENA_HALF, Enemy, Position, Target, Visual};
use super::state::{DemoResult, SceneDemo, VisualKind};

pub(super) struct Visuals {
    player: TextureHandle,
}

impl Visuals {
    pub(super) fn create(registry: &mut TextureRegistry<'_>) -> Result<Self, TextureError> {
        let mut pixels = [[49, 174, 250, 255]; 64];
        for (index, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (index % 8, index / 8);
            if x == 0 || x == 7 || y == 0 || y == 7 {
                *pixel = [170, 231, 255, 255];
            } else if (3..=4).contains(&x) && (2..=5).contains(&y) {
                *pixel = [20, 49, 83, 255];
            }
        }
        let player = registry.create_rgba8(
            [8, 8],
            pixels.as_slice().as_flattened(),
            TextureFilter::Nearest,
        )?;
        println!("Scene visual resources ready | uploaded one immutable player texture");
        Ok(Self { player })
    }

    pub(super) fn draw(
        &self,
        demo: &SceneDemo,
        camera: Camera2d,
        show_targets: bool,
        draw: &mut Draw2d,
    ) -> DemoResult<()> {
        draw.set_clear_color(Color::rgba(0.009, 0.015, 0.024, 1.0));
        draw.set_camera(camera);
        draw_arena(draw);
        let world = demo.accepted.active.instance.world();
        if show_targets {
            world.for_each_read::<(Read<Enemy>, Read<Position>, Read<Target>), _>(
                |_, (_, position, target)| {
                    if let Ok(Some(destination)) = world.get::<Position>(target.0) {
                        draw.draw_line(
                            position.0,
                            destination.0,
                            2.0,
                            Color::rgba(0.24, 0.76, 0.48, 0.86),
                        );
                    }
                },
            )?;
        }
        // Draw scenery before actors so decorations never obscure a mover.
        for actors in [false, true] {
            world.for_each_read::<(Read<Position>, Read<Visual>), _>(|_, (position, visual)| {
                let Some(kind) = VisualKind::lookup(visual) else {
                    return;
                };
                if matches!(kind, VisualKind::Player | VisualKind::Enemy) != actors {
                    return;
                }
                if let Some(transform) = Transform2d::new(position.0.map(f64::from), 0.0, 1.0) {
                    draw.set_transform(transform);
                    self.draw_visual(kind, draw);
                }
            })?;
        }
        draw.reset_transform();
        draw.clear_camera();
        if demo.paused {
            for x in [22.0, 33.0] {
                draw.fill_rectangle(x, 22.0, 6.0, 20.0, Color::WHITE);
            }
        }
        Ok(())
    }

    fn draw_visual(&self, kind: VisualKind, draw: &mut Draw2d) {
        let slate = Color::rgba(0.29, 0.36, 0.43, 1.0);
        let shadow = Color::rgba(0.043, 0.065, 0.09, 1.0);
        match kind {
            VisualKind::Player => {
                draw.draw_sprite(self.player, [-16.0, -16.0, 32.0, 32.0], Color::WHITE);
            }
            VisualKind::Enemy => {
                draw.fill_triangle(
                    [-16.0, 13.0],
                    [0.0, -17.0],
                    [16.0, 13.0],
                    Color::rgba(0.96, 0.57, 0.06, 1.0),
                );
                draw.fill_circle(0.0, 5.0, 3.0, shadow);
            }
            VisualKind::Pillar => {
                draw.fill_rectangle(-14.0, -14.0, 28.0, 28.0, shadow);
                draw.stroke_rectangle(-14.0, -14.0, 28.0, 28.0, 2.5, slate);
                draw.draw_line([-7.0, -7.0], [7.0, 7.0], 2.0, slate);
                draw.draw_line([-7.0, 7.0], [7.0, -7.0], 2.0, slate);
            }
            VisualKind::Beacon => {
                draw.fill_circle(0.0, 0.0, 15.0, shadow);
                draw.stroke_circle(0.0, 0.0, 15.0, 3.0, slate);
                draw.fill_circle(0.0, 0.0, 4.0, slate);
            }
        }
    }
}

fn draw_arena(draw: &mut Draw2d) {
    let [x, y] = ARENA_HALF;
    draw.fill_rectangle(
        -x,
        -y,
        2.0 * x,
        2.0 * y,
        Color::rgba(0.021, 0.033, 0.051, 1.0),
    );
    let grid = Color::rgba(0.038, 0.058, 0.079, 1.0);
    for column in -5..=5_i16 {
        let mark = f32::from(column) * 90.0;
        draw.draw_line([mark, -y], [mark, y], 1.0, grid);
    }
    for row in -3..=3_i16 {
        let mark = f32::from(row) * 75.0;
        draw.draw_line([-x, mark], [x, mark], 1.0, grid);
    }
    draw.stroke_rectangle(
        -x,
        -y,
        2.0 * x,
        2.0 * y,
        4.0,
        Color::rgba(0.68, 0.79, 0.87, 1.0),
    );
}
