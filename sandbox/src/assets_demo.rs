use std::path::PathBuf;
use std::process::ExitCode;

use gamorama5000_engine::assets::{AssetPath, AssetRoot, TextureAssets};
use gamorama5000_engine::{
    Color, Draw2d, TextureError, TextureFilter, TextureHandle, TextureRegistry, Transform2d,
    WindowConfig, run_with_textures,
};

use crate::world::{Scene, draw_grid};

const ATLAS: &str = "sprites/atlas.png";
const BLUE: [u32; 4] = [0, 0, 32, 32];
const GOLD: [u32; 4] = [32, 0, 32, 32];
const SAMPLE: [u8; 16] = [
    44, 133, 229, 255, 241, 178, 36, 255, 222, 231, 244, 255, 0, 0, 0, 0,
];
const BENCHMARKS: [&str; 3] = [
    "sprites/load-64.png",
    "sprites/load-256.png",
    "sprites/load-1024.png",
];

struct Display {
    scene: Scene,
    atlas: TextureHandle,
    linear: TextureHandle,
    generated: TextureHandle,
}

fn resolve_required(
    catalog: &[(&str, TextureHandle)],
    authored: AssetPath<'_>,
    region: [u32; 4],
) -> Result<TextureHandle, TextureError> {
    let handle = catalog
        .iter()
        .find(|(key, _)| *key == authored.as_str())
        .map(|(_, handle)| *handle)
        .ok_or_else(|| {
            TextureError::Graphics(format!(
                "required texture {:?} is absent from the preload catalog",
                authored.as_str()
            ))
        })?;
    let [width, height] = handle.size();
    let [x, y, w, h] = region;
    if w == 0
        || h == 0
        || x.checked_add(w).is_none_or(|right| right > width)
        || y.checked_add(h).is_none_or(|bottom| bottom > height)
    {
        return Err(TextureError::Graphics(format!(
            "source region {region:?} outside {:?} ({width}x{height})",
            authored.as_str()
        )));
    }
    Ok(handle)
}

fn preload(
    registry: &mut TextureRegistry<'_>,
    root: AssetRoot,
    required: AssetPath<'_>,
    measure: bool,
) -> Result<Display, TextureError> {
    let mut cache = TextureAssets::new(root);
    let mut load = |path: &str, filter| {
        let asset_error = |error: gamorama5000_engine::assets::AssetError| {
            TextureError::Graphics(error.to_string())
        };
        let key = AssetPath::new(path).map_err(asset_error)?;
        let (handle, stats) = cache.load_png(registry, key, filter).map_err(asset_error)?;
        let us = |value: std::time::Duration| value.as_secs_f64() * 1e6;
        println!(
            "asset load,{path},{filter:?},{},{:.3},{:.3},{:.3},{:.3},{:.3},{}",
            stats.cache_hit,
            us(stats.lookup),
            us(stats.read),
            us(stats.decode),
            us(stats.conversion),
            us(stats.upload),
            stats.staging_bytes,
        );
        Ok::<_, TextureError>(handle)
    };
    println!(
        "record,path,filter,cache_hit,lookup_us,read_us,decode_us,conversion_us,registration_us,staging_bytes"
    );
    let nearest = load(ATLAS, TextureFilter::Nearest)?;
    let reused = load(ATLAS, TextureFilter::Nearest)?;
    if reused != nearest {
        return Err(TextureError::Graphics(
            "asset cache returned a different handle".into(),
        ));
    }
    let linear = load(ATLAS, TextureFilter::Linear)?;
    if measure {
        for case in BENCHMARKS {
            load(case, TextureFilter::Nearest)?;
            load(case, TextureFilter::Nearest)?;
        }
    }
    let catalog = [(ATLAS, nearest)];
    let atlas = resolve_required(&catalog, required, BLUE)?;
    resolve_required(&catalog, required, GOLD)?;
    for (_, entry) in cache.metadata() {
        println!(
            "asset metadata,{},{:?},{},{},{},{}",
            entry.logical_path,
            entry.filter,
            entry.size[0],
            entry.size[1],
            entry.encoded_bytes,
            entry.rgba_bytes
        );
    }
    println!("asset uploads,{}", cache.uploads());
    let generated = registry.create_rgba8([2, 2], &SAMPLE, TextureFilter::Nearest)?;
    println!("generated uploads,1");
    Ok(Display {
        scene: Scene::new(),
        atlas,
        linear,
        generated,
    })
}

impl Display {
    fn draw(&self, draw: &mut Draw2d) {
        draw.set_clear_color(Color::rgba(0.018, 0.026, 0.043, 1.0));
        draw.set_camera(self.scene.camera());
        draw_grid(draw);
        for y in -2..=2 {
            for x in -6..=6 {
                let region = if (x + y) % 2 == 0 { BLUE } else { GOLD };
                draw.set_transform(
                    Transform2d::new(
                        [f64::from(x) * 80.0, f64::from(y) * 80.0],
                        f64::from(x) * 0.12,
                        if y == 0 { 1.35 } else { 1.0 },
                    )
                    .unwrap(),
                );
                draw.draw_sprite_region(
                    self.atlas,
                    region,
                    [-27.0, -27.0, 54.0, 54.0],
                    Color::WHITE,
                );
            }
        }
        draw.reset_transform();
        let [x, y] = self.scene.player;
        draw.draw_sprite(
            self.generated,
            [x - 16.0, y - 16.0, 32.0, 32.0],
            Color::WHITE,
        );
        draw.clear_camera();

        draw.fill_rectangle(20.0, 16.0, 642.0, 150.0, Color::rgba(0.07, 0.10, 0.14, 1.0));
        for x in (29..650).step_by(24) {
            draw.fill_rectangle(
                x as f32,
                26.0,
                12.0,
                128.0,
                Color::rgba(0.28, 0.33, 0.37, 1.0),
            );
        }
        draw.draw_sprite(self.atlas, [28.0, 26.0, 250.0, 125.0], Color::WHITE);
        draw.draw_sprite(self.linear, [302.0, 26.0, 250.0, 125.0], Color::WHITE);
        draw.draw_sprite(self.generated, [568.0, 42.0, 76.0, 76.0], Color::WHITE);
    }
}

pub(super) fn run(
    mut config: WindowConfig,
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> ExitCode {
    let mut root = PathBuf::from("sandbox/assets");
    let mut required = ATLAS.to_owned();
    let mut measure = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--asset-root") => match args.next() {
                Some(path) => root = path.into(),
                None => {
                    eprintln!("--asset-root needs a directory");
                    return ExitCode::FAILURE;
                }
            },
            Some("--scene-texture") => match args.next().and_then(|value| value.into_string().ok())
            {
                Some(path) => required = path,
                None => {
                    eprintln!("--scene-texture needs a portable logical path");
                    return ExitCode::FAILURE;
                }
            },
            Some("--measure-loads") => measure = true,
            _ => {
                eprintln!("Unknown asset option {arg:?}");
                return ExitCode::FAILURE;
            }
        }
    }
    let root = match AssetRoot::open(&root) {
        Ok(root) => root,
        Err(error) => {
            eprintln!("{root:?}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let required = match AssetPath::new(&required) {
        Ok(key) => key,
        Err(error) => {
            eprintln!("Invalid scene texture {required:?}: {error}");
            return ExitCode::FAILURE;
        }
    };
    config.title.push_str(" - Assets");
    println!(
        "Assets | left nearest, middle linear, right generated | arrows pan | Q/E rotate | Z/X zoom | R reset | WASD move marker"
    );
    crate::exit_with(run_with_textures(
        config,
        |registry| preload(registry, root, required, measure),
        |display, delta, input, draw| {
            display.scene.update(delta, input);
            display.draw(draw);
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_catalog_rejects_a_required_texture() {
        assert!(resolve_required(&[], AssetPath::new(ATLAS).unwrap(), BLUE).is_err());
    }
}
