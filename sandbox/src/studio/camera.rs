//! World projection in client-logical pixels, independent of widget scale and viewport aspect.
use gamorama5000_engine::{Color, physics::Pose2d, presentation::DrawLayer2d, ui::UiRect};

#[derive(Clone, Copy)]
pub(super) struct Camera {
    pub center: [f64; 2],
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: [0.; 2],
            zoom: 67.,
        }
    }
}

impl Camera {
    pub fn projection(self, clip: UiRect, ui_scale: f64) -> Projection {
        Projection {
            center: self.center,
            pixels_per_meter: self.zoom / ui_scale,
            clip,
        }
    }

    pub fn zoom_at(&mut self, at: [f32; 2], clip: UiRect, ui_scale: f64, delta: f64) {
        if !delta.is_finite() {
            return;
        }
        let before = self.projection(clip, ui_scale).world(at);
        self.zoom = (self.zoom * 1.14_f64.powf(delta.clamp(-8., 8.))).clamp(0.001, 2000.);
        let after = self.projection(clip, ui_scale).world(at);
        for i in 0..2 {
            self.center[i] += before[i] - after[i];
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Projection {
    center: [f64; 2],
    pixels_per_meter: f64,
    pub clip: UiRect,
}

impl Projection {
    fn origin(self) -> [f64; 2] {
        let [x, y, w, h] = self.clip.bounds().map(f64::from);
        [x + w / 2., y + h / 2.]
    }

    pub fn project(self, point: [f64; 2]) -> [f32; 2] {
        let [x, y] = self.origin();
        [
            (x + (point[0] - self.center[0]) * self.pixels_per_meter) as f32,
            (y - (point[1] - self.center[1]) * self.pixels_per_meter) as f32,
        ]
    }

    pub fn world(self, point: [f32; 2]) -> [f64; 2] {
        let [x, y] = self.origin();
        [
            self.center[0] + (f64::from(point[0]) - x) / self.pixels_per_meter,
            self.center[1] - (f64::from(point[1]) - y) / self.pixels_per_meter,
        ]
    }
}

fn triangle(d: &mut DrawLayer2d<'_>, clip: UiRect, points: [[f32; 2]; 3], color: Color) {
    gamorama5000_engine::ui::clipped_triangle(d, points, clip, color);
}
pub(super) fn line(
    d: &mut DrawLayer2d<'_>,
    clip: UiRect,
    a: [f32; 2],
    b: [f32; 2],
    width: f32,
    color: Color,
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length = dx.hypot(dy);
    if length <= 0. {
        return;
    }
    let x = -dy * width / (2. * length);
    let y = dx * width / (2. * length);
    let corners = [
        [a[0] - x, a[1] - y],
        [b[0] - x, b[1] - y],
        [b[0] + x, b[1] + y],
        [a[0] + x, a[1] + y],
    ];
    triangle(d, clip, [corners[0], corners[1], corners[2]], color);
    triangle(d, clip, [corners[0], corners[2], corners[3]], color);
}
pub(super) fn disc(d: &mut DrawLayer2d<'_>, clip: UiRect, p: [f32; 2], r: f32, color: Color) {
    let [x, y, w, h] = clip.bounds();
    if p[0] - r >= x && p[0] + r <= x + w && p[1] - r >= y && p[1] + r <= y + h {
        d.fill_circle(p[0], p[1], r, color);
        return;
    }
    if p[0] + r < x || p[0] - r > x + w || p[1] + r < y || p[1] - r > y + h {
        return;
    }
    let point = |i: usize| {
        let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
        [p[0] + r * c, p[1] + r * s]
    };
    for i in 0..24 {
        triangle(d, clip, [p, point(i), point(i + 1)], color);
    }
}
pub(super) fn geom(
    d: &mut DrawLayer2d<'_>,
    cam: Projection,
    p: Pose2d,
    half: [f64; 2],
    color: Color,
    fill: bool,
) {
    let clip = cam.clip;
    let (s, c) = p.angle.sin_cos();
    let corners = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[a, b]| {
        cam.project([
            p.position[0] + a * half[0] * c - b * half[1] * s,
            p.position[1] + a * half[0] * s + b * half[1] * c,
        ])
    });
    if fill {
        triangle(d, clip, [corners[0], corners[1], corners[2]], color);
        triangle(d, clip, [corners[0], corners[2], corners[3]], color);
    } else {
        for i in 0..4 {
            let [a, b] = [corners[i], corners[(i + 1) % 4]];
            let segments = ((b[0] - a[0]).hypot(b[1] - a[1]) / 8.)
                .ceil()
                .clamp(1., 128.) as usize;
            let at = |part: f32| {
                std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * part / segments as f32)
            };
            for segment in 0..segments {
                line(
                    d,
                    clip,
                    at(segment as f32),
                    at(segment as f32 + 0.63),
                    2.,
                    color,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_preserves_world_center_and_isotropic_projection() {
        let camera = Camera {
            center: [12.0, -7.0],
            zoom: 92.0,
        };
        for scale in [0.8, 1., 1.25, 1.75] {
            for extent in [
                [800., 600.],
                [1920., 1080.],
                [2560., 1440.],
                [3840., 2160.],
                [700., 1700.],
            ] {
                let clip = UiRect::new([20., 100., extent[0], extent[1]]).unwrap();
                let projection = camera.projection(clip, scale);
                let middle = projection.project(camera.center);
                assert_eq!(projection.world(middle), camera.center);
                let [right, up] = [[13., -7.], [12., -6.]].map(|p| projection.project(p));
                assert!((f64::from(right[0] - middle[0]) * scale - camera.zoom).abs() < 0.001);
                assert!((f64::from(middle[1] - up[1]) * scale - camera.zoom).abs() < 0.001);
            }
        }
    }

    #[test]
    fn zoom_preserves_world_point_under_cursor() {
        let mut cam = Camera::default();
        let clip = UiRect::new([31., 85., 810., 530.]).unwrap();
        let at = [234., 295.];
        for delta in [1., -2., 1., 20., -20.] {
            let before = cam.projection(clip, 1.35).world(at);
            cam.zoom_at(at, clip, 1.35, delta);
            let after = cam.projection(clip, 1.35).world(at);
            assert!((before[0] - after[0]).abs() < 1e-10);
            assert!((before[1] - after[1]).abs() < 1e-10);
        }
    }

    #[test]
    fn fractional_native_dpi_and_ui_scale_share_the_same_pointer_projection() {
        use gamorama5000_engine::{
            PointerLocation,
            viewport::{PhysicalPoint, WindowMetrics},
        };
        for dpi in [1.25, 1.5, 1.75] {
            let metrics = WindowMetrics::new([1920, 1080], dpi).unwrap();
            for scale in [0.875, 1., 1.25] {
                let extent = metrics.logical_size().map(|x| (x / scale) as f32);
                let bounds = super::super::workspace::Workspace::new(extent, true, 328.).viewport;
                let camera = Camera::default().projection(bounds, scale);
                let point = [-1.45, 0.9];
                let client = camera.project(point).map(|x| f64::from(x) * scale * dpi);
                let pointer =
                    PointerLocation::from_physical(PhysicalPoint(client), metrics).unwrap();
                assert!(pointer.in_client);
                let world = camera.world(pointer.logical.0.map(|value| (value / scale) as f32));
                assert!((world[0] - point[0]).abs() < 1e-5);
                assert!((world[1] - point[1]).abs() < 1e-5);
            }
        }
    }
}
