use gamorama5000_engine::{
    ApplicationError, Color, Draw2d, TextureError, TextureFilter, TextureHandle, TextureRegistry,
    Transform2d, WindowConfig, run_with_textures,
};

use crate::world::{Scene, draw_grid};

const SHIP: [u32; 4] = [0, 0, 5, 5];
const BEACON: [u32; 4] = [6, 0, 5, 5];
const CORNERS: [u8; 16] = [
    255, 64, 32, 255, 45, 224, 96, 255, 30, 96, 248, 255, 255, 238, 25, 0,
];

struct Sprites {
    scene: Scene,
    sheet: TextureHandle,
    nearest: TextureHandle,
    linear: TextureHandle,
}

impl Sprites {
    fn create(registry: &mut TextureRegistry<'_>) -> Result<Self, TextureError> {
        let rows = [
            b"..A.....B..",
            b".AAA...BCB.",
            b"ADADA.BCDCB",
            b"..D....BCB.",
            b".D.D....B..",
        ];
        let mut pixels = [[0; 4]; 55];
        for (pixel, &symbol) in pixels
            .iter_mut()
            .zip(rows.iter().flat_map(|row| row.iter()))
        {
            *pixel = match symbol {
                b'A' => [53, 212, 242, 255],
                b'B' => [251, 192, 66, 255],
                b'C' => [180, 43, 201, 255],
                b'D' => [246, 246, 235, 225],
                _ => [0; 4],
            };
        }
        Ok(Self {
            scene: Scene::new(),
            sheet: registry.create_rgba8(
                [11, 5],
                pixels.as_slice().as_flattened(),
                TextureFilter::Nearest,
            )?,
            nearest: registry.create_rgba8([2, 2], &CORNERS, TextureFilter::Nearest)?,
            linear: registry.create_rgba8([2, 2], &CORNERS, TextureFilter::Linear)?,
        })
    }

    fn draw(&self, draw: &mut Draw2d) {
        let white = Color::WHITE;
        draw.set_clear_color(Color::rgba(0.012, 0.019, 0.032, 1.0));
        draw.set_camera(self.scene.camera());
        draw_grid(draw);

        draw.set_transform(Transform2d::new(self.scene.player.map(f64::from), 0.20, 1.0).unwrap());
        draw.draw_sprite_region(self.sheet, SHIP, [-40.0, -40.0, 80.0, 80.0], white);
        draw.set_transform(Transform2d::new([226.0, 104.0], -0.24, 1.5).unwrap());
        draw.draw_sprite_region(self.sheet, BEACON, [-40.0, -40.0, 80.0, 80.0], white);
        draw.reset_transform();
        draw.draw_sprite_region(
            self.sheet,
            BEACON,
            [338.0, 174.0, 45.0, 45.0],
            Color::rgba(0.66, 0.92, 1.0, 0.62),
        );
        draw.draw_sprite_region(self.sheet, SHIP, [20.0, 116.0, 52.0, 52.0], white);
        draw.stroke_rectangle(15.0, 111.0, 62.0, 62.0, 2.0, white);
        draw.clear_camera();

        let panel = Color::rgba(0.03, 0.047, 0.08, 1.0);
        draw.fill_rectangle(28.0, 32.0, 470.0, 165.0, panel);
        draw.draw_sprite(self.nearest, [44.0, 48.0, 128.0, 128.0], white);
        draw.draw_sprite(self.linear, [200.0, 48.0, 128.0, 128.0], white);
        draw.draw_sprite(
            self.nearest,
            [350.0, 48.0, 128.0, 128.0],
            Color::rgba(0.45, 1.0, 0.5, 0.5),
        );
        // This stripe sits in front of all three specimens.
        draw.fill_rectangle(36.0, 157.0, 450.0, 5.0, Color::rgba(1.0, 0.75, 0.32, 0.38));
        draw.draw_sprite_region(self.sheet, SHIP, [44.0, 215.0, 40.0, 40.0], white);
        draw.draw_sprite_region(self.sheet, BEACON, [92.0, 215.0, 40.0, 40.0], white);
    }
}

pub(super) fn run(config: WindowConfig) -> Result<(), ApplicationError> {
    println!("Sprites | WASD player | arrows pan | Q/E rotate | Z/X zoom | R reset camera");
    println!("Top comparison, left to right: nearest, linear, tinted nearest");
    run_with_textures(config, Sprites::create, |sprites, delta, input, draw| {
        sprites.scene.update(delta, input);
        sprites.draw(draw);
    })
}
