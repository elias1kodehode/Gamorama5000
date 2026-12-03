use gamorama5000_engine::presentation::DrawLayer2d;
use gamorama5000_engine::{
    Camera2d, Color, Draw2d, TextureError, TextureFilter, TextureHandle, TextureRegistry,
    Transform2d,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SpriteCase {
    Shared,
    Regions,
    Alternating,
    Interleaved,
    Transformed,
}

impl SpriteCase {
    pub(crate) const ALL: [Self; 5] = [
        Self::Shared,
        Self::Regions,
        Self::Alternating,
        Self::Interleaved,
        Self::Transformed,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Regions => "regions",
            Self::Alternating => "alternating",
            Self::Interleaved => "interleaved",
            Self::Transformed => "transformed",
        }
    }

    pub(crate) fn max_count(self) -> usize {
        match self {
            Self::Alternating | Self::Interleaved => 1_000,
            _ => 10_000,
        }
    }
}

pub(crate) struct SpriteScene {
    case: SpriteCase,
    positions: Vec<[f32; 2]>,
    sheet: TextureHandle,
    alternate: Option<TextureHandle>,
}

impl SpriteScene {
    pub(crate) fn create(
        registry: &mut TextureRegistry<'_>,
        case: SpriteCase,
        count: usize,
        mut seed: u64,
    ) -> Result<Self, TextureError> {
        let image = [
            [255, 135, 50, 255],
            [18, 149, 232, 127],
            [0, 0, 0, 0],
            [61, 232, 119, 255],
            [225, 43, 163, 255],
            [22, 42, 63, 255],
        ];
        let sheet = registry.create_rgba8(
            [6, 1],
            image.as_slice().as_flattened(),
            TextureFilter::Nearest,
        )?;
        let alternate = if case == SpriteCase::Alternating {
            Some(registry.create_rgba8(
                [1, 3],
                &[255, 240, 44, 255, 153, 32, 208, 140, 0, 0, 0, 0],
                TextureFilter::Linear,
            )?)
        } else {
            None
        };
        let mut coordinate = |limit: u32| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((seed >> 32) as u32 % limit) as f32
        };
        let positions = (0..count)
            .map(|_| [80.0 + coordinate(1110), 65.0 + coordinate(570)])
            .collect();
        Ok(Self {
            case,
            positions,
            sheet,
            alternate,
        })
    }

    pub(crate) fn submit(&self, draw: &mut Draw2d) {
        if self.case == SpriteCase::Transformed {
            draw.set_camera(Camera2d::new([640.0, 360.0], 0.09, 1.1).unwrap());
        }
        for (index, &[x, y]) in self.positions.iter().enumerate() {
            let dest = [x, y, 12.0, 12.0];
            match self.case {
                SpriteCase::Shared => {
                    draw.draw_sprite(self.sheet, dest, Color::WHITE);
                }
                SpriteCase::Regions => {
                    draw.draw_sprite_region(
                        self.sheet,
                        [(index % 2 * 3) as u32, 0, 3, 1],
                        dest,
                        Color::WHITE,
                    );
                }
                SpriteCase::Alternating => {
                    let texture = if index % 2 == 0 {
                        self.sheet
                    } else {
                        self.alternate.expect("alternating scene has two textures")
                    };
                    draw.draw_sprite(texture, dest, Color::WHITE);
                }
                SpriteCase::Interleaved => {
                    draw.draw_sprite(self.sheet, dest, Color::WHITE);
                    draw.fill_rectangle(
                        x + 3.0,
                        y + 3.0,
                        6.0,
                        6.0,
                        Color::rgba(0.1, 0.8, 0.5, 0.4),
                    );
                }
                SpriteCase::Transformed => {
                    let angle = if index % 2 == 0 { 0.27 } else { -0.39 };
                    draw.set_transform(
                        Transform2d::new([f64::from(x), f64::from(y)], angle, 1.25).unwrap(),
                    );
                    draw.draw_sprite(self.sheet, [-6.0, -6.0, 12.0, 12.0], Color::WHITE);
                }
            }
        }
        if self.case == SpriteCase::Transformed {
            draw.reset_transform();
            draw.clear_camera();
            draw.draw_sprite(self.sheet, [24.0, 24.0, 36.0, 15.0], Color::WHITE);
        }
    }

    pub(crate) fn submit_presented(&self, mut world: DrawLayer2d<'_>) {
        for &[x, y] in &self.positions {
            world.draw_sprite(self.sheet, [x, y, 12.0, 12.0], Color::WHITE);
        }
    }
}
