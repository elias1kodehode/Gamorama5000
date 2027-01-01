/// A 2D similarity transform. Points are uniformly scaled, rotated clockwise
/// for positive angles, then translated. Angles are in radians.
#[derive(Clone, Copy, Debug)]
pub struct Transform2d {
    // Multiplication by a + bi represents scale and rotation together.
    linear: [f64; 2],
    translation: [f64; 2],
    // Preserve the supplied magnitude for discrete text resolution decisions.
    // Recovering it from sin/cos can cross an exact bucket edge by one ULP.
    #[cfg(feature = "text")]
    pub(crate) uniform_scale: f64,
}

impl PartialEq for Transform2d {
    fn eq(&self, other: &Self) -> bool {
        self.linear == other.linear && self.translation == other.translation
    }
}

impl Default for Transform2d {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2d {
    pub const IDENTITY: Self = Self {
        linear: [1.0, 0.0],
        translation: [0.0, 0.0],
        #[cfg(feature = "text")]
        uniform_scale: 1.0,
    };

    /// Creates a transform from translation, rotation in radians and positive
    /// uniform scale. Invalid or unrepresentable parameters return `None`.
    pub fn new(translation: [f64; 2], rotation: f64, scale: f64) -> Option<Self> {
        if !rotation.is_finite() || !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let (sin, cos) = rotation.sin_cos();
        Self::from_parts(
            [scale * cos, scale * sin],
            translation,
            #[cfg(feature = "text")]
            scale,
        )
    }

    /// Applies scale, rotation and translation to a finite point.
    pub fn transform_point(self, point: [f64; 2]) -> Option<[f64; 2]> {
        let [x, y] = multiply(self.linear, point);
        finite([x + self.translation[0], y + self.translation[1]])
    }

    /// Applies scale and rotation to a displacement.
    pub fn transform_direction(self, direction: [f64; 2]) -> Option<[f64; 2]> {
        finite(multiply(self.linear, direction))
    }

    /// Combines transforms in parent-child order. The child is applied first.
    pub fn compose(self, child: Self) -> Option<Self> {
        #[cfg(feature = "text")]
        let uniform_scale = self.uniform_scale * child.uniform_scale;
        Self::from_parts(
            multiply(self.linear, child.linear),
            self.transform_point(child.translation)?,
            #[cfg(feature = "text")]
            uniform_scale,
        )
    }

    /// Returns the inverse when its coefficients and translation are representable.
    pub fn inverse(self) -> Option<Self> {
        let scale = self.scale();
        let [a, b] = self.linear;
        let inverse = [(a / scale) / scale, (-b / scale) / scale];
        Self::from_parts(
            inverse,
            multiply(inverse, self.translation.map(|v| -v)),
            #[cfg(feature = "text")]
            self.uniform_scale.recip(),
        )
    }

    pub(crate) fn scale(self) -> f64 {
        self.linear[0].hypot(self.linear[1])
    }

    fn from_parts(
        linear: [f64; 2],
        translation: [f64; 2],
        #[cfg(feature = "text")] uniform_scale: f64,
    ) -> Option<Self> {
        let transform = Self {
            linear,
            translation: finite(translation)?,
            #[cfg(feature = "text")]
            uniform_scale,
        };
        let scale = transform.scale();
        (scale.is_finite() && scale > 0.0).then_some(transform)
    }
}

/// A 2D camera looking at a world position from the center of a logical viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera2d {
    position: [f64; 2],
    // Unit complex rotation of the camera in world space.
    rotation: [f64; 2],
    zoom: f64,
}

impl Camera2d {
    /// Creates a camera. Positive rotation turns the camera clockwise. Zoom
    /// must be finite and positive, with 1 mapping a world unit to a logical pixel.
    pub fn new(position: [f64; 2], rotation: f64, zoom: f64) -> Option<Self> {
        if !rotation.is_finite() || !zoom.is_finite() || zoom <= 0.0 {
            return None;
        }
        let (sin, cos) = rotation.sin_cos();
        Some(Self {
            position: finite(position)?,
            rotation: [cos, sin],
            zoom,
        })
    }

    /// Returns the world-space position looked at by the camera center.
    pub const fn position(&self) -> [f64; 2] {
        self.position
    }

    /// Returns the camera's clockwise rotation angle in radians (`(-π, π]`).
    pub fn rotation(&self) -> f64 {
        self.rotation[1].atan2(self.rotation[0])
    }

    /// Returns the positive camera zoom factor (logical pixels per world unit).
    pub const fn zoom(&self) -> f64 {
        self.zoom
    }

    /// Converts a world point to logical client coordinates. A non-finite
    /// point, invalid viewport or unrepresentable result returns `None`.
    pub fn world_to_screen(self, world: [f64; 2], viewport: (f32, f32)) -> Option<[f64; 2]> {
        self.world_to_view(world, viewport_center(viewport)?)
    }

    /// Converts a logical client point into world coordinates using the same
    /// viewport size as the forward conversion. Points outside it are allowed.
    pub fn screen_to_world(self, screen: [f64; 2], viewport: (f32, f32)) -> Option<[f64; 2]> {
        self.view_to_world(screen, viewport_center(viewport)?)
    }

    pub(crate) fn world_to_view(self, world: [f64; 2], [cx, cy]: [f64; 2]) -> Option<[f64; 2]> {
        let offset = self.camera_offset(world);
        finite([offset[0] + cx, offset[1] + cy])
    }

    pub(crate) fn view_to_world(self, view: [f64; 2], [cx, cy]: [f64; 2]) -> Option<[f64; 2]> {
        let [x, y] = multiply(
            self.rotation,
            [(view[0] - cx) / self.zoom, (view[1] - cy) / self.zoom],
        );
        finite([x + self.position[0], y + self.position[1]])
    }

    pub(crate) fn local_to_screen(
        self,
        object: Transform2d,
        viewport: (f32, f32),
    ) -> Option<Transform2d> {
        self.local_to_view(object, viewport_center(viewport)?)
    }

    pub(crate) fn local_to_view(
        self,
        object: Transform2d,
        center: [f64; 2],
    ) -> Option<Transform2d> {
        #[cfg(feature = "text")]
        let uniform_scale = object.uniform_scale * self.zoom;
        Transform2d::from_parts(
            multiply(self.inverse_rotation(), object.linear).map(|v| v * self.zoom),
            self.world_to_view(object.translation, center)?,
            #[cfg(feature = "text")]
            uniform_scale,
        )
    }

    fn camera_offset(self, world: [f64; 2]) -> [f64; 2] {
        multiply(
            self.inverse_rotation(),
            [world[0] - self.position[0], world[1] - self.position[1]],
        )
        .map(|v| v * self.zoom)
    }

    fn inverse_rotation(self) -> [f64; 2] {
        [self.rotation[0], -self.rotation[1]]
    }
}

pub(crate) fn viewport_center((width, height): (f32, f32)) -> Option<[f64; 2]> {
    (width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0)
        .then_some([f64::from(width) * 0.5, f64::from(height) * 0.5])
}

fn multiply([a, b]: [f64; 2], [x, y]: [f64; 2]) -> [f64; 2] {
    [a * x - b * y, b * x + a * y]
}

fn finite(point: [f64; 2]) -> Option<[f64; 2]> {
    point.into_iter().all(f64::is_finite).then_some(point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    fn close(actual: [f64; 2], expected: [f64; 2]) {
        for (a, b) in actual.into_iter().zip(expected) {
            assert!((a - b).abs() < 1e-10, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    #[cfg(feature = "text")]
    fn raster_magnitude_does_not_change_transform_equality() {
        let mut transform = Transform2d::IDENTITY;
        transform.uniform_scale = transform.uniform_scale.next_up();
        assert_eq!(transform, Transform2d::IDENTITY);
        assert_ne!(transform, Transform2d::new([1.0, 0.0], 0.0, 1.0).unwrap());
    }

    #[test]
    fn identity_preserves_points_and_directions() {
        let point = [-3.0, 4.25];
        assert_eq!(Transform2d::IDENTITY.transform_point(point), Some(point));
        assert_eq!(
            Transform2d::default().transform_direction(point),
            Some(point)
        );
    }

    #[test]
    fn scales_and_rotates_before_translating_and_leaves_directions_untranslated() {
        let transform = Transform2d::new([8.0, -3.0], FRAC_PI_2, 2.0).unwrap();
        close(
            transform.transform_direction([3.0, 2.0]).unwrap(),
            [-4.0, 6.0],
        );
        close(transform.transform_point([3.0, 2.0]).unwrap(), [4.0, 3.0]);
    }

    #[test]
    fn composition_applies_the_child_first_and_inverse_round_trips() {
        let parent = Transform2d::new([22.0, 19.0], 0.67, 1.92).unwrap();
        let child = Transform2d::new([-5.0, 10.0], -0.82, 0.4).unwrap();
        let point = [7.0, 3.5];
        let composed = parent.compose(child).unwrap();
        let transformed = composed.transform_point(point).unwrap();
        close(
            transformed,
            parent
                .transform_point(child.transform_point(point).unwrap())
                .unwrap(),
        );
        close(
            composed
                .inverse()
                .unwrap()
                .transform_point(transformed)
                .unwrap(),
            point,
        );
    }

    #[test]
    fn invalid_transforms_and_unrepresentable_operations_return_none() {
        for scale in [0.0, -2.0, f64::INFINITY, f64::NAN] {
            assert!(Transform2d::new([0.0; 2], 0.0, scale).is_none());
            assert!(Camera2d::new([0.0; 2], 0.0, scale).is_none());
        }
        assert!(Transform2d::new([f64::INFINITY, 0.0], 0.0, 1.0).is_none());
        assert!(Transform2d::new([0.0; 2], f64::NAN, 1.0).is_none());
        assert!(Camera2d::new([f64::NAN, 0.0], 0.0, 1.0).is_none());
        assert!(Camera2d::new([0.0; 2], f64::NEG_INFINITY, 1.0).is_none());
        let huge = Transform2d::new([0.0; 2], 0.0, f64::MAX).unwrap();
        assert!(huge.transform_point([2.0, 0.0]).is_none());
        assert!(huge.compose(huge).is_none());
        let tiny = Transform2d::new([0.0; 2], 0.0, f64::from_bits(1)).unwrap();
        assert!(tiny.inverse().is_none());
        assert!(tiny.compose(tiny).is_none());
        assert!(huge.transform_direction([f64::NAN, 0.0]).is_none());
    }

    #[test]
    fn camera_centers_pans_zooms_and_applies_inverse_rotation() {
        let viewport = (200.0, 120.0);
        let centered = Camera2d::new([5.0, 2.0], 0.0, 1.0).unwrap();
        assert_eq!(
            centered.world_to_screen([5.0, 2.0], viewport),
            Some([100.0, 60.0])
        );
        let panned = Camera2d::new([9.0, 2.0], 0.0, 1.0).unwrap();
        assert_eq!(
            panned.world_to_screen([5.0, 2.0], viewport),
            Some([96.0, 60.0])
        );
        let rotated = Camera2d::new([5.0, 2.0], FRAC_PI_2, 2.0).unwrap();
        close(
            rotated.world_to_screen([9.0, 2.0], viewport).unwrap(),
            [100.0, 52.0],
        );
        close(
            rotated.world_to_screen([5.0, 2.0], (99.0, 31.0)).unwrap(),
            [49.5, 15.5],
        );
    }

    #[test]
    fn camera_round_trips_and_rejects_invalid_conversions() {
        let camera = Camera2d::new([-30.0, 42.0], 1.3, 2.7).unwrap();
        let object = Transform2d::new([-28.0, 63.0], -0.21, 0.81).unwrap();
        let local = [23.0, 8.0];
        let world = object.transform_point(local).unwrap();
        for viewport in [(1280.0, 720.0), (305.5, 51.0)] {
            let screen = camera.world_to_screen(world, viewport).unwrap();
            close(camera.screen_to_world(screen, viewport).unwrap(), world);
            close(
                camera
                    .local_to_screen(object, viewport)
                    .unwrap()
                    .transform_point(local)
                    .unwrap(),
                screen,
            );
        }
        for viewport in [
            (0.0, 300.0),
            (640.0, -1.0),
            (f32::INFINITY, 10.0),
            (10.0, f32::NAN),
        ] {
            assert!(camera.world_to_screen(world, viewport).is_none());
            assert!(camera.screen_to_world([0.0; 2], viewport).is_none());
        }
        assert!(
            camera
                .world_to_screen([f64::MAX, 0.0], (200.0, 100.0))
                .is_none()
        );
        assert!(
            camera
                .screen_to_world([f64::NAN, 0.0], (200.0, 100.0))
                .is_none()
        );
    }

    #[test]
    fn camera_getters_return_position_rotation_and_zoom() {
        let camera = Camera2d::new([-12.5, 34.0], 0.75, 2.25).unwrap();
        assert_eq!(camera.position(), [-12.5, 34.0]);
        assert!((camera.rotation() - 0.75).abs() < 1e-12);
        assert_eq!(camera.zoom(), 2.25);

        let negative = Camera2d::new([0.0, 0.0], -FRAC_PI_2, 1.0).unwrap();
        assert!((negative.rotation() + FRAC_PI_2).abs() < 1e-12);
    }
}
