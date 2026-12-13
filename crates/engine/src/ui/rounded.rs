//! Convex clipping for the rectangular UI clip and tessellated rounded borders.
use super::UiRect;
use crate::{Color, presentation::DrawLayer2d};

/// Submit the intersection of a triangle and a finite UI rectangle to an overlay layer.
pub fn clipped_triangle(d: &mut DrawLayer2d<'_>, triangle: [[f32; 2]; 3], clip: UiRect, c: Color) {
    let [x, y, w, h] = clip.bounds();
    let mut points = [[0.; 2]; 8];
    points[..3].copy_from_slice(&triangle);
    let mut count = 3;
    for (axis, edge, low) in [
        (0, x, true),
        (0, x + w, false),
        (1, y, true),
        (1, y + h, false),
    ] {
        if count < 3 {
            return;
        }
        let mut out = [[0.; 2]; 8];
        let mut n = 0;
        let mut a = points[count - 1];
        for &b in &points[..count] {
            let inside = |p: [f32; 2]| {
                if low {
                    p[axis] >= edge
                } else {
                    p[axis] <= edge
                }
            };
            if inside(a) != inside(b) {
                let t = (edge - a[axis]) / (b[axis] - a[axis]);
                out[n] = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                n += 1;
            }
            if inside(b) {
                out[n] = b;
                n += 1;
            }
            a = b;
        }
        points = out;
        count = n;
    }
    for i in 2..count {
        d.fill_triangle(points[0], points[i - 1], points[i], c);
    }
}
fn corners([x, y, w, h]: [f32; 4], radius: f32) -> [[f32; 2]; 28] {
    let r = radius.clamp(0., 0.5 * w.min(h));
    let centers = [
        [x + w - r, y + r],
        [x + w - r, y + h - r],
        [x + r, y + h - r],
        [x + r, y + r],
    ];
    std::array::from_fn(|i| {
        let k = i / 7;
        let angle = (k as f32 - 1. + (i % 7) as f32 / 6.) * std::f32::consts::FRAC_PI_2;
        let (s, c) = angle.sin_cos();
        [centers[k][0] + r * c, centers[k][1] + r * s]
    })
}
pub(super) fn paint(
    d: &mut DrawLayer2d<'_>,
    rect: UiRect,
    clip: UiRect,
    radius: f32,
    border: f32,
    colors: [Color; 2],
) {
    let [x, y, w, h] = rect.bounds();
    let width = border.min(0.5 * w.min(h));
    let center = [x + w / 2., y + h / 2.];
    let outer = corners(rect.bounds(), radius);
    let inner = corners(
        [
            x + width,
            y + width,
            (w - 2. * width).max(0.),
            (h - 2. * width).max(0.),
        ],
        (radius - width).max(0.),
    );
    for i in 0..outer.len() {
        let j = (i + 1) % outer.len();
        if colors[0].components()[3] > 0. {
            clipped_triangle(d, [center, inner[i], inner[j]], clip, colors[0]);
        }
        if width > 0. {
            clipped_triangle(d, [outer[i], outer[j], inner[i]], clip, colors[1]);
            clipped_triangle(d, [outer[j], inner[j], inner[i]], clip, colors[1]);
        }
    }
}
pub(super) fn contains(rect: UiRect, radius: f32, p: [f32; 2]) -> bool {
    let [x, y, w, h] = rect.bounds();
    let r = radius.min(w / 2.).min(h / 2.);
    let local = [p[0] - x, p[1] - y];
    let nearest = [
        local[0].clamp(r, (w - r).max(r)),
        local[1].clamp(r, (h - r).max(r)),
    ];
    (local[0] - nearest[0]).hypot(local[1] - nearest[1]) <= r
}
