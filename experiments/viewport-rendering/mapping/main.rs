//! Standalone 011A numerical experiment. All configuration uses physical surface
//! pixels except design extents, logical pointer coordinates, and the camera.
#![forbid(unsafe_code)]

#[allow(dead_code)] // The experiment uses the public camera conversions only.
#[path = "../../../crates/engine/src/transform.rs"]
mod transform;
use transform::Camera2d;

#[derive(Clone, Copy, Debug)]
struct Rect {
    origin: [f64; 2],
    size: [f64; 2],
}

impl Rect {
    fn contains(self, point: [f64; 2]) -> bool {
        (0..2).all(|i| self.origin[i] <= point[i] && point[i] < self.origin[i] + self.size[i])
    }
}

#[derive(Clone, Copy, Debug)]
enum Visibility {
    Fit,
    Fill,
    Stretch,
    FixedHeight,
    FixedWidth,
    CameraExtent([u32; 2]),
    WindowLogical,
}

#[derive(Clone, Copy, Debug)]
enum Resolution {
    Native,
    Fixed([u32; 2]),
    Fraction(f64),
    IntegerFit([u32; 2]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invalid {
    Dimensions,
    Scale,
    Panel,
    TargetLimit,
    IncompatibleIntegerFit,
    WindowSmallerThanTarget,
}

#[derive(Clone, Copy, Debug)]
struct View {
    // Region of the panel actually populated with world content.
    content: Rect,
    target: [u32; 2],
    // The production camera's viewport argument is expressed in logical units.
    design: (f32, f32),
    // design-space origin in physical pixels and physical pixels per design unit.
    origin: [f64; 2],
    scale: [f64; 2],
    dpi: f64,
}

const TARGET_DIM_LIMIT: u32 = 8192;
const TARGET_PIXEL_LIMIT: u64 = 16_777_216;

fn valid_target(size: [u32; 2]) -> Result<[u32; 2], Invalid> {
    if size.contains(&0) {
        return Err(Invalid::Dimensions);
    }
    if size.iter().any(|&v| v > TARGET_DIM_LIMIT)
        || u64::from(size[0]) * u64::from(size[1]) > TARGET_PIXEL_LIMIT
    {
        return Err(Invalid::TargetLimit);
    }
    Ok(size)
}

impl View {
    fn prepare(
        surface: [u32; 2],
        panel_origin: [u32; 2],
        panel_size: [u32; 2],
        reference: [u32; 2],
        dpi: f64,
        policy: Visibility,
        resolution: Resolution,
    ) -> Result<Self, Invalid> {
        if surface.contains(&0) || panel_size.contains(&0) || reference.contains(&0) {
            return Err(Invalid::Dimensions);
        }
        if !(dpi.is_finite() && dpi > 0.0) {
            return Err(Invalid::Scale);
        }
        for i in 0..2 {
            if u64::from(panel_origin[i]) + u64::from(panel_size[i]) > u64::from(surface[i]) {
                return Err(Invalid::Panel);
            }
        }
        let panel = Rect {
            origin: panel_origin.map(f64::from),
            size: panel_size.map(f64::from),
        };
        let design = match policy {
            Visibility::CameraExtent(size) if size.contains(&0) => return Err(Invalid::Dimensions),
            Visibility::CameraExtent(size) => size.map(f64::from),
            Visibility::WindowLogical => panel.size.map(|v| v / dpi),
            _ => reference.map(f64::from),
        };
        // Match Camera2d's actual viewport precision. Use this same effective
        // design extent in both directions and when constructing the affine map.
        let camera_design = design.map(|v| v as f32);
        if camera_design.iter().any(|&v| !v.is_finite() || v <= 0.0) {
            return Err(Invalid::Scale);
        }
        let design = camera_design.map(f64::from);
        let ratio = [panel.size[0] / design[0], panel.size[1] / design[1]];
        let mut scale = match policy {
            Visibility::Fit | Visibility::CameraExtent(_) => [ratio[0].min(ratio[1]); 2],
            Visibility::Fill => [ratio[0].max(ratio[1]); 2],
            Visibility::Stretch | Visibility::WindowLogical => ratio,
            Visibility::FixedHeight => [ratio[1]; 2],
            Visibility::FixedWidth => [ratio[0]; 2],
        };
        let mut content = panel;
        if matches!(policy, Visibility::Fit | Visibility::CameraExtent(_)) {
            for i in 0..2 {
                content.size[i] = (scale[i] * design[i]).min(panel.size[i]);
                content.origin[i] += (panel.size[i] - content.size[i]) * 0.5;
            }
        }
        let target = match resolution {
            Resolution::Native => content.size.map(|v| v.round().max(1.0) as u32),
            Resolution::Fixed(size) => size,
            Resolution::Fraction(factor) => {
                if !factor.is_finite() || factor <= 0.0 {
                    return Err(Invalid::Scale);
                }
                content.size.map(|v| (v * factor).round().max(1.0) as u32)
            }
            Resolution::IntegerFit(target) => {
                valid_target(target)?;
                if !matches!(policy, Visibility::Fit | Visibility::CameraExtent(_))
                    || design[0] * f64::from(target[1]) != design[1] * f64::from(target[0])
                {
                    return Err(Invalid::IncompatibleIntegerFit);
                }
                let k = (panel_size[0] / target[0]).min(panel_size[1] / target[1]);
                if k == 0 {
                    return Err(Invalid::WindowSmallerThanTarget);
                }
                for i in 0..2 {
                    let used = target[i] * k;
                    content.size[i] = f64::from(used);
                    content.origin[i] = f64::from(panel_origin[i] + (panel_size[i] - used) / 2);
                    scale[i] = content.size[i] / design[i];
                }
                target
            }
        };
        let target = valid_target(target)?;
        let origin = std::array::from_fn(|i| {
            content.origin[i] + (content.size[i] - design[i] * scale[i]) * 0.5
        });
        Ok(Self {
            content,
            target,
            design: (camera_design[0], camera_design[1]),
            scale,
            origin,
            dpi,
        })
    }

    fn world_to_physical(self, world: [f64; 2], camera: Camera2d) -> Option<[f64; 2]> {
        let view = camera.world_to_screen(world, self.design)?;
        let point: [f64; 2] = std::array::from_fn(|i| self.origin[i] + view[i] * self.scale[i]);
        point.into_iter().all(f64::is_finite).then_some(point)
    }

    fn physical_to_world(self, point: [f64; 2], camera: Camera2d) -> Option<[f64; 2]> {
        if !self.content.contains(point) {
            return None;
        }
        let view = std::array::from_fn(|i| (point[i] - self.origin[i]) / self.scale[i]);
        camera.screen_to_world(view, self.design)
    }

    fn logical_to_physical(self, point: [f64; 2]) -> [f64; 2] {
        point.map(|v| v * self.dpi)
    }

    fn physical_to_logical(self, point: [f64; 2]) -> [f64; 2] {
        point.map(|v| v / self.dpi)
    }

    fn physical_to_target(self, point: [f64; 2]) -> Option<[f64; 2]> {
        self.content.contains(point).then(|| {
            std::array::from_fn(|i| {
                (point[i] - self.content.origin[i]) / self.content.size[i]
                    * f64::from(self.target[i])
            })
        })
    }

    fn target_to_physical(self, point: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| {
            self.content.origin[i] + point[i] / f64::from(self.target[i]) * self.content.size[i]
        })
    }
}

mod trials;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("matrix") => trials::matrix(),
        Some("bench") => trials::bench(),
        _ => {
            eprintln!("usage: viewport-mapping matrix|bench");
            std::process::exit(2);
        }
    }
}
