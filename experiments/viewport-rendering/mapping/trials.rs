use super::*;
use std::hint::black_box;
use std::time::Instant;

const REFERENCE: [u32; 2] = [800, 600];
const POLICIES: &[(&str, Visibility)] = &[
    ("fit", Visibility::Fit),
    ("fill", Visibility::Fill),
    ("stretch", Visibility::Stretch),
    ("fixed-height", Visibility::FixedHeight),
    ("fixed-width", Visibility::FixedWidth),
    ("camera-extent", Visibility::CameraExtent([320, 240])),
    ("window-logical", Visibility::WindowLogical),
];
const RESOLUTIONS: &[(&str, Resolution)] = &[
    ("native", Resolution::Native),
    ("fixed-320x180", Resolution::Fixed([320, 180])),
    ("half", Resolution::Fraction(0.5)),
    ("integer-320x240", Resolution::IntegerFit([320, 240])),
];

fn error(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

fn close(a: [f64; 2], b: [f64; 2], tolerance: f64) {
    assert!(
        error(a, b) <= tolerance,
        "{a:?} vs {b:?}, tolerance {tolerance}"
    );
}

fn sample(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    ((*seed >> 11) as f64 + 0.5) / (1u64 << 53) as f64
}

fn check(view: View, camera: Camera2d, seed: &mut u64) -> [f64; 3] {
    let mut worst = [0.0_f64; 3];
    let rect = view.content;
    assert!(rect.contains(rect.origin));
    for axis in 0..2 {
        let mut upper = rect.origin;
        upper[axis] += rect.size[axis];
        assert!(view.physical_to_world(upper, camera).is_none());
        let mut below = rect.origin;
        below[axis] -= 0.01;
        assert!(view.physical_to_target(below).is_none());
    }
    for _ in 0..16 {
        let physical: [f64; 2] =
            std::array::from_fn(|i| rect.origin[i] + (0.01 + 0.98 * sample(seed)) * rect.size[i]);
        let world = view.physical_to_world(physical, camera).unwrap();
        let projected = view.world_to_physical(world, camera).unwrap();
        let restored_world = view.physical_to_world(projected, camera).unwrap();
        let target = view.physical_to_target(physical).unwrap();
        let restored_physical = view.target_to_physical(target);
        // At interior sample locations, losing information from texel quantization
        // stays within a half presentation texel along each axis.
        let texel_center = target.map(|v| v.floor() + 0.5);
        let quantized = view.target_to_physical(texel_center);
        for i in 0..2 {
            assert!(
                (quantized[i] - physical[i]).abs()
                    <= rect.size[i] / f64::from(view.target[i]) / 2.0 + 1e-9
            );
        }
        let logical = view.physical_to_logical(physical);
        let restored_logical = view.physical_to_logical(view.logical_to_physical(logical));
        worst[0] = worst[0].max(error(world, restored_world));
        worst[1] = worst[1].max(error(physical, restored_physical));
        worst[2] = worst[2].max(error(logical, restored_logical));
        close(projected, physical, 1e-7);
    }
    assert!(worst.into_iter().all(|v| v <= 1e-7), "{worst:?}");
    worst
}

pub(super) fn matrix() {
    let sizes = [
        [640, 640],
        [800, 600],
        [1280, 720],
        [1280, 800],
        [1680, 720],
        [450, 800],
        [33, 1501],
        [3071, 177],
        [1001, 701],
        [159, 117],
        [1, 1],
        [4096, 4096],
        [8193, 800],
        [0, 720],
    ];
    let mut seed = 0x011a_d457;
    println!(
        "panel_width,panel_height,panel_x,panel_y,dpi,visibility,resolution,camera,status,content_x,content_y,content_width,content_height,target_width,target_height,max_world_error,max_target_to_physical_error,max_logical_error"
    );
    for size in sizes {
        for origin in [[0, 0], [23, 37]] {
            let surface = [size[0] + origin[0], size[1] + origin[1]];
            for dpi in [1.0, 1.25, 1.5, 1.75, 2.0] {
                for &(policy_name, policy) in POLICIES {
                    for &(res_name, resolution) in RESOLUTIONS {
                        for (cam, camera) in [
                            ("axis", Camera2d::new([-53.0, -71.0], 0.0, 1.0).unwrap()),
                            (
                                "rotated",
                                Camera2d::new([111.0, -237.0], 0.51, 2.75).unwrap(),
                            ),
                        ] {
                            let prefix = format!(
                                "{},{},{},{},{dpi},{policy_name},{res_name},{cam}",
                                size[0], size[1], origin[0], origin[1]
                            );
                            let prepared = View::prepare(
                                surface, origin, size, REFERENCE, dpi, policy, resolution,
                            );
                            let expected_issue = if size.contains(&0) {
                                Some(Invalid::Dimensions)
                            } else if matches!(resolution, Resolution::IntegerFit(_)) {
                                if !matches!(policy, Visibility::Fit | Visibility::CameraExtent(_))
                                {
                                    Some(Invalid::IncompatibleIntegerFit)
                                } else if size[0] < 320 || size[1] < 240 {
                                    Some(Invalid::WindowSmallerThanTarget)
                                } else {
                                    None
                                }
                            } else if matches!(resolution, Resolution::Native)
                                && size[0] > 8192
                                && !matches!(policy, Visibility::Fit | Visibility::CameraExtent(_))
                            {
                                Some(Invalid::TargetLimit)
                            } else {
                                None
                            };
                            assert_eq!(
                                prepared.as_ref().err().copied(),
                                expected_issue,
                                "{prefix}"
                            );
                            match prepared {
                                Ok(view) => {
                                    let [world, target, logical] = check(view, camera, &mut seed);
                                    let rect = view.content;
                                    println!(
                                        "{prefix},pass,{},{},{},{},{},{},{world:.12e},{target:.12e},{logical:.12e}",
                                        rect.origin[0],
                                        rect.origin[1],
                                        rect.size[0],
                                        rect.size[1],
                                        view.target[0],
                                        view.target[1]
                                    );
                                }
                                Err(reason) => println!("{prefix},expected-{reason:?},,,,,,,,,"),
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn bench() {
    // Vary panel dimensions to prevent reuse of a single prepared mapping. Each
    // timing batch includes the black-box barriers and loop index arithmetic.
    const OPERATIONS: usize = 16_384;
    let camera = Camera2d::new([-37.0, 231.0], 0.51, 2.75).unwrap();
    println!("stage,repetition,batch,operations,elapsed_ns");
    for rep in 0..3 {
        for stage in ["prepare", "cursor_to_world"] {
            let view = View::prepare(
                [1920, 1080],
                [0, 0],
                [1920, 1080],
                REFERENCE,
                1.5,
                Visibility::Fit,
                Resolution::Fixed([320, 240]),
            )
            .unwrap();
            for batch in 0..56 {
                let start = Instant::now();
                for index in 0..OPERATIONS {
                    if stage == "prepare" {
                        let size = black_box([1919 + (index % 3) as u32, 1080]);
                        black_box(View::prepare(
                            size,
                            [0, 0],
                            size,
                            REFERENCE,
                            black_box(1.5),
                            black_box(Visibility::Fit),
                            black_box(Resolution::Fixed([320, 240])),
                        ))
                        .unwrap();
                    } else {
                        let logical = black_box([320.0 + (index % 256) as f64, 281.37]);
                        let sample = view.logical_to_physical(logical);
                        black_box(view.physical_to_world(sample, black_box(camera))).unwrap();
                    }
                }
                let elapsed = start.elapsed().as_nanos();
                if batch >= 5 {
                    println!("{stage},{rep},{},{OPERATIONS},{elapsed}", batch - 5);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::Transform2d;
    use std::f64::consts::FRAC_PI_2;

    fn arena(policy: Visibility, resolution: Resolution) -> View {
        View::prepare(
            [1280, 720],
            [0, 0],
            [1280, 720],
            REFERENCE,
            1.5,
            policy,
            resolution,
        )
        .unwrap()
    }

    #[test]
    fn known_physical_edges_and_cropped_world_extents() {
        let camera = Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap();
        let examples = [
            (Visibility::Fit, [160.0, 0.0], [160.0, 0.0], [0.0, 0.0]),
            (Visibility::Fill, [0.0, -120.0], [0.0, 0.0], [0.0, 75.0]),
            (Visibility::Stretch, [0.0, 0.0], [0.0, 0.0], [0.0, 0.0]),
            (
                Visibility::FixedHeight,
                [160.0, 0.0],
                [0.0, 0.0],
                [-133.33333333333334, 0.0],
            ),
            (
                Visibility::FixedWidth,
                [0.0, -120.0],
                [0.0, 0.0],
                [0.0, 75.0],
            ),
        ];
        for (policy, virtual_top_left, active_top_left, visible_min) in examples {
            let view = arena(policy, Resolution::Native);
            close(
                view.world_to_physical([0.0, 0.0], camera).unwrap(),
                virtual_top_left,
                1e-10,
            );
            close(view.content.origin, active_top_left, 1e-10);
            close(
                view.physical_to_world(active_top_left, camera).unwrap(),
                visible_min,
                1e-10,
            );
        }
        let fit = arena(Visibility::Fit, Resolution::Native);
        assert!(fit.physical_to_world([159.999, 360.0], camera).is_none());
        assert!(fit.physical_to_world([1120.0, 360.0], camera).is_none());
        let fill = arena(Visibility::Fill, Resolution::Native);
        assert!(
            !fill
                .content
                .contains(fill.world_to_physical([400.0, 74.0], camera).unwrap())
        );
    }

    #[test]
    fn integer_scaling_on_odd_panels_and_small_window_rejection() {
        let build = |size| {
            View::prepare(
                size,
                [0, 0],
                size,
                [640, 480],
                1.75,
                Visibility::Fit,
                Resolution::IntegerFit([320, 240]),
            )
        };
        let view = build([1001, 801]).unwrap();
        assert_eq!(view.content.origin, [20.0, 40.0]);
        assert_eq!(view.content.size, [960.0, 720.0]);
        assert_eq!(view.target_to_physical([1.0, 1.0]), [23.0, 43.0]);
        assert_eq!(view.physical_to_target([23.0, 43.0]), Some([1.0, 1.0]));
        assert_eq!(
            build([319, 240]).unwrap_err(),
            Invalid::WindowSmallerThanTarget
        );
        assert_eq!(
            View::prepare(
                [1000, 800],
                [0, 0],
                [1000, 800],
                REFERENCE,
                1.25,
                Visibility::Fit,
                Resolution::IntegerFit([320, 180])
            )
            .unwrap_err(),
            Invalid::IncompatibleIntegerFit
        );
    }

    #[test]
    fn invalid_sizes_scales_and_resource_bounds() {
        let make = |surface, origin, size, reference, dpi, policy, target| {
            View::prepare(surface, origin, size, reference, dpi, policy, target)
        };
        for dpi in [0.0, -1.0, f64::INFINITY, f64::NAN] {
            assert_eq!(
                make(
                    REFERENCE,
                    [0; 2],
                    REFERENCE,
                    REFERENCE,
                    dpi,
                    Visibility::Fit,
                    Resolution::Native
                )
                .unwrap_err(),
                Invalid::Scale
            );
        }
        assert_eq!(
            make(
                REFERENCE,
                [1, 0],
                REFERENCE,
                REFERENCE,
                1.0,
                Visibility::Fit,
                Resolution::Native
            )
            .unwrap_err(),
            Invalid::Panel
        );
        assert_eq!(
            make(
                REFERENCE,
                [0; 2],
                REFERENCE,
                [0, 600],
                1.0,
                Visibility::Fit,
                Resolution::Native
            )
            .unwrap_err(),
            Invalid::Dimensions
        );
        assert_eq!(
            make(
                [0, 0],
                [0; 2],
                [0, 0],
                REFERENCE,
                1.0,
                Visibility::Fit,
                Resolution::Native
            )
            .unwrap_err(),
            Invalid::Dimensions
        );
        assert_eq!(
            make(
                REFERENCE,
                [0; 2],
                REFERENCE,
                REFERENCE,
                1.0,
                Visibility::CameraExtent([0, 600]),
                Resolution::Native
            )
            .unwrap_err(),
            Invalid::Dimensions
        );
        for (resolution, error) in [
            (Resolution::Fixed([4096, 4097]), Invalid::TargetLimit),
            (Resolution::Fixed([0, 1]), Invalid::Dimensions),
            (Resolution::Fraction(f64::INFINITY), Invalid::Scale),
            (Resolution::Fraction(-1.0), Invalid::Scale),
        ] {
            assert_eq!(
                make(
                    REFERENCE,
                    [0; 2],
                    REFERENCE,
                    REFERENCE,
                    1.0,
                    Visibility::Fit,
                    resolution
                )
                .unwrap_err(),
                error
            );
        }
        assert!(
            make(
                REFERENCE,
                [0; 2],
                REFERENCE,
                REFERENCE,
                f64::from_bits(1),
                Visibility::WindowLogical,
                Resolution::Native
            )
            .is_err()
        );
    }

    #[test]
    fn rotated_picking_matches_object_and_ui_across_target_changes() {
        let camera = Camera2d::new([-100.0, -50.0], FRAC_PI_2, 2.0).unwrap();
        let object = Transform2d::new([-88.0, -44.0], 0.3, 2.0).unwrap();
        let local = object.inverse().unwrap();
        for resolution in [
            Resolution::Native,
            Resolution::Fixed([320, 180]),
            Resolution::Fraction(0.5),
        ] {
            let view = arena(Visibility::Fit, resolution);
            let logical = [654.4 / 1.5, 331.2 / 1.5];
            let pixel = view.logical_to_physical(logical);
            let world = view.physical_to_world(pixel, camera).unwrap();
            close(world, [-88.0, -44.0], 1e-10);
            close(local.transform_point(world).unwrap(), [0.0, 0.0], 1e-10);
            close(view.world_to_physical(world, camera).unwrap(), pixel, 1e-10);
            // A whole-window HUD at display scale 1.5 stays interactive in bars.
            assert_eq!(view.physical_to_logical([75.0, 60.0]), [50.0, 40.0]);
            assert!(view.physical_to_world([75.0, 60.0], camera).is_none());
        }
    }

    #[test]
    fn overlapping_panels_use_explicit_route_precedence() {
        let camera = Camera2d::new([0.0, 0.0], 0.0, 1.0).unwrap();
        let full = arena(Visibility::Stretch, Resolution::Native);
        let top = View::prepare(
            [1280, 720],
            [500, 300],
            [200, 100],
            [200, 100],
            1.5,
            Visibility::Stretch,
            Resolution::Native,
        )
        .unwrap();
        assert_eq!(
            top.physical_to_world([600.0, 350.0], camera),
            Some([0.0, 0.0])
        );
        assert_ne!(
            full.physical_to_world([600.0, 350.0], camera),
            Some([0.0, 0.0])
        );
        assert!(top.physical_to_world([700.0, 350.0], camera).is_none());
        assert!(full.physical_to_world([700.0, 350.0], camera).is_some());
    }

    #[test]
    fn separated_presented_snapshot_picks_visible_camera() {
        let snapshot = arena(Visibility::Fit, Resolution::Native);
        let presented = Camera2d::new([-10.0, 20.0], 0.0, 1.0).unwrap();
        let prepared = Camera2d::new([90.0, 20.0], 0.0, 1.0).unwrap();
        assert_eq!(
            snapshot.physical_to_world([640.0, 360.0], presented),
            Some([-10.0, 20.0])
        );
        assert_eq!(
            snapshot.physical_to_world([640.0, 360.0], prepared),
            Some([90.0, 20.0])
        );
    }
}
