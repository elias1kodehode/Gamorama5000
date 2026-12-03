use super::*;

fn camera() -> Camera2d {
    Camera2d::new([0.0, 0.0], 0.0, 1.0).unwrap()
}

fn full(size: [u32; 2], dpi: f64, visibility: Visibility2d, camera: Camera2d) -> ViewportMapping {
    let metrics = WindowMetrics::new(size, dpi).unwrap();
    ViewportMapping::new(metrics, metrics.full_panel(), visibility, camera).unwrap()
}

const ARENA: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};

fn close(actual: [f64; 2], expected: [f64; 2], tolerance: f64) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert!((a - e).abs() <= tolerance, "{actual:?} != {expected:?}");
    }
}

#[test]
fn legacy_matches_existing_camera_and_full_surface_projection() {
    for (size, dpi) in [([1280, 720], 1.25), ([1281, 721], 1.75), ([1500, 900], 2.0)] {
        let camera = Camera2d::new([30.0, -20.0], 0.7, 1.75).unwrap();
        let view = full(size, dpi, Visibility2d::LegacyLogical, camera);
        let [w, h] = size.map(|n| (f64::from(n) / dpi) as f32);
        assert_eq!(view.reference_extent(), [f64::from(w), f64::from(h)]);
        assert_eq!(view.raster_coverage(), view.panel());
        let world = [-50.0, 125.0];
        let existing = camera.world_to_screen(world, (w, h)).unwrap();
        assert_eq!(view.world_to_viewport(world), Some(ViewportPoint(existing)));
        let expected = [
            existing[0] * f64::from(size[0]) / f64::from(w),
            existing[1] * f64::from(size[1]) / f64::from(h),
        ];
        close(view.world_to_physical(world).unwrap().0, expected, 1e-12);
    }
}

#[test]
fn fit_preserves_the_entire_reference_rectangle() {
    let view = full([1280, 720], 1.0, ARENA, camera());
    assert_eq!(view.content().min(), PhysicalPoint([160.0, 0.0]));
    assert_eq!(view.content().max(), PhysicalPoint([1120.0, 720.0]));
    assert_eq!(view.reference_extent(), [800.0, 600.0]);
    assert_eq!(
        view.world_to_physical([-400.0, -300.0]),
        Some(view.content().min())
    );
    assert_eq!(
        view.world_to_physical([400.0, 300.0]),
        Some(view.content().max())
    );
    assert_eq!(
        view.pick(PhysicalPoint([640.0, 360.0])),
        Pick2d::Inside { world: [0.0, 0.0] }
    );
}

#[test]
fn fit_survives_portrait_and_ultrawide() {
    let portrait = full([600, 1000], 1.5, ARENA, camera());
    assert_eq!(portrait.content().min(), PhysicalPoint([0.0, 275.0]));
    assert_eq!(portrait.content().size(), [600.0, 450.0]);
    let wide = full([2520, 1080], 2.0, ARENA, camera());
    close(wide.content().min().0, [540.0, 0.0], 1e-10);
    close(wide.content().size(), [1440.0, 1080.0], 1e-10);
}

#[test]
fn fixed_height_changes_width_and_preserves_the_camera_center() {
    let camera = Camera2d::new([-4.0, 12.0], 0.0, 1.0).unwrap();
    let policy = Visibility2d::FixedHeight { height: 600.0 };
    let wide = full([2520, 1080], 1.0, policy, camera);
    let portrait = full([600, 1000], 2.0, policy, camera);
    close(wide.reference_extent(), [1400.0, 600.0], 1e-10);
    assert_eq!(portrait.reference_extent(), [360.0, 600.0]);
    assert_eq!(wide.raster_coverage(), wide.panel());
    assert_eq!(portrait.raster_coverage(), portrait.panel());
    assert_eq!(
        wide.pick(PhysicalPoint([1260.0, 540.0])),
        Pick2d::Inside {
            world: [-4.0, 12.0]
        }
    );
    assert_eq!(
        portrait.pick(PhysicalPoint([300.0, 500.0])),
        Pick2d::Inside {
            world: [-4.0, 12.0]
        }
    );
}

#[test]
fn offset_panel_rotation_zoom_and_translation_match_expected_position() {
    let metrics = WindowMetrics::new([1440, 900], 1.25).unwrap();
    let panel = PhysicalRect {
        origin: [40, 20],
        size: [1280, 720],
    };
    let camera = Camera2d::new([-10.0, -20.0], std::f64::consts::FRAC_PI_2, 2.0).unwrap();
    let view = ViewportMapping::new(metrics, panel, ARENA, camera).unwrap();
    // World offset (0,10) rotates in the inverse camera to (10,0).
    let world = [-10.0, -10.0];
    let point = view.world_to_physical(world).unwrap();
    close(point.0, [704.0, 380.0], 1e-12);
    close(
        metrics.physical_to_logical(point).unwrap().0,
        [563.2, 304.0],
        1e-12,
    );
    close(
        view.physical_to_world_unrestricted(point).unwrap(),
        world,
        1e-12,
    );
    assert_eq!(view.pick(PhysicalPoint([100.0, 380.0])), Pick2d::Bar);
    assert_eq!(
        view.pick(PhysicalPoint([39.0, 380.0])),
        Pick2d::OutsidePanel
    );
}

#[test]
fn containment_and_pixel_center_coverage_share_half_open_edges() {
    let view = full([1281, 720], 1.0, ARENA, camera());
    assert_eq!(view.content().min(), PhysicalPoint([160.5, 0.0]));
    assert_eq!(view.content().max(), PhysicalPoint([1120.5, 720.0]));
    assert_eq!(
        view.raster_coverage(),
        PhysicalRect {
            origin: [160, 0],
            size: [960, 720]
        }
    );
    assert!(matches!(
        view.pick(PhysicalPoint::pixel_center([160, 0])),
        Pick2d::Inside { .. }
    ));
    assert!(matches!(
        view.pick(PhysicalPoint([1120.5_f64.next_down(), 5.0])),
        Pick2d::Inside { .. }
    ));
    assert_eq!(
        view.pick(PhysicalPoint([160.5_f64.next_down(), 5.0])),
        Pick2d::Bar
    );
    assert_eq!(
        view.pick(PhysicalPoint::pixel_center([1120, 0])),
        Pick2d::Bar
    );
    assert_eq!(
        view.pick(PhysicalPoint([1281.0, 5.0])),
        Pick2d::OutsidePanel
    );
    assert_eq!(
        view.pick(PhysicalPoint([300.0, 720.0])),
        Pick2d::OutsidePanel
    );
    assert_eq!(
        view.pick(PhysicalPoint([f64::NAN, 0.0])),
        Pick2d::Unavailable
    );
    assert!(
        view.physical_to_world_unrestricted(PhysicalPoint([-10.0, 30.0]))
            .is_some()
    );
    assert!(view.world_to_physical([-10_000.0, 30.0]).unwrap().0[0] < 0.0);
}

#[test]
fn tiny_positive_panel_can_have_no_raster_coverage() {
    let tiny_policy = Visibility2d::Fit {
        reference: [1.0, 4.0],
    };
    let empty = WindowMetrics::new([2, 1], 1.0).unwrap();
    assert_eq!(
        ViewportMapping::new(empty, empty.full_panel(), tiny_policy, camera()),
        Err(ViewportError::NoRasterCoverage)
    );
    let one = full([1, 1], 1.0, tiny_policy, camera());
    assert_eq!(one.raster_coverage().size, [1, 1]);
    assert_eq!(
        one.pick(PhysicalPoint::pixel_center([0, 0])),
        Pick2d::Inside { world: [0.0, 0.0] }
    );
}

#[test]
fn invalid_metrics_policy_and_overflow_are_rejected() {
    assert_eq!(
        WindowMetrics::new([1, 0], 1.0),
        Err(ViewportError::EmptyClient)
    );
    for dpi in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        assert_eq!(
            WindowMetrics::new([1, 1], dpi),
            Err(ViewportError::InvalidScaleFactor)
        );
    }
    assert_eq!(
        WindowMetrics::new([1, 1], f64::from_bits(1)),
        Err(ViewportError::Unrepresentable)
    );
    let metrics = WindowMetrics::new([u32::MAX, u32::MAX], 1.0).unwrap();
    for panel in [
        PhysicalRect {
            origin: [u32::MAX, 0],
            size: [1, 1],
        },
        PhysicalRect {
            origin: [0, 0],
            size: [0, 1],
        },
    ] {
        assert_eq!(
            ViewportMapping::new(metrics, panel, ARENA, camera()),
            Err(ViewportError::InvalidPanel)
        );
    }
    for reference in [
        [0.0, 1.0],
        [-1.0, 1.0],
        [f64::NAN, 1.0],
        [1.0, f64::INFINITY],
    ] {
        assert_eq!(
            ViewportMapping::new(
                metrics,
                metrics.full_panel(),
                Visibility2d::Fit { reference },
                camera()
            ),
            Err(ViewportError::InvalidReferenceExtent)
        );
    }
    let wide = WindowMetrics::new([u32::MAX, 1], 1.0).unwrap();
    assert_eq!(
        ViewportMapping::new(
            wide,
            wide.full_panel(),
            Visibility2d::FixedHeight { height: f64::MAX },
            camera()
        ),
        Err(ViewportError::Unrepresentable)
    );
}

#[test]
fn legacy_f32_domain_and_f64_policies_are_explicit() {
    for dpi in [1e-300, f64::MAX] {
        let metrics = WindowMetrics::new([1280, 720], dpi).unwrap();
        assert_eq!(
            ViewportMapping::new(
                metrics,
                metrics.full_panel(),
                Visibility2d::LegacyLogical,
                camera()
            ),
            Err(ViewportError::Unrepresentable)
        );
        assert!(ViewportMapping::new(metrics, metrics.full_panel(), ARENA, camera()).is_ok());
    }
    let metrics = WindowMetrics::new([256, 256], 1.0).unwrap();
    let fit = Visibility2d::Fit {
        reference: [f64::from_bits(1); 2],
    };
    assert_eq!(
        ViewportMapping::new(metrics, metrics.full_panel(), fit, camera()),
        Err(ViewportError::Unrepresentable)
    );
    let huge = full(
        [u32::MAX, 1],
        1.0,
        Visibility2d::FixedHeight { height: 1.0 },
        camera(),
    );
    assert_eq!(huge.raster_coverage().size, [u32::MAX, 1]);
    assert_eq!(huge.reference_extent(), [f64::from(u32::MAX), 1.0]);
}

#[test]
fn camera_construction_and_unrepresentable_view_are_distinct() {
    assert!(Camera2d::new([f64::NAN, 0.0], 0.0, 1.0).is_none());
    assert!(Camera2d::new([0.0, 0.0], f64::INFINITY, 1.0).is_none());
    assert!(Camera2d::new([0.0, 0.0], 0.0, 0.0).is_none());
    let metrics = WindowMetrics::new([1280, 720], 1.0).unwrap();
    for camera in [
        Camera2d::new([0.0; 2], 0.0, f64::from_bits(1)).unwrap(),
        Camera2d::new([f64::MAX; 2], 0.0, 1.0).unwrap(),
    ] {
        assert_eq!(
            ViewportMapping::new(metrics, metrics.full_panel(), ARENA, camera),
            Err(ViewportError::Unrepresentable)
        );
    }
    let view = full([1280, 720], 2.0, ARENA, camera());
    assert_eq!(
        view.metrics()
            .logical_to_physical(LogicalPoint([f64::MAX; 2])),
        None
    );
    assert_eq!(view.world_to_physical([f64::MAX; 2]), None);
}

#[test]
fn rejects_rotated_camera_when_world_precision_collapses_one_axis() {
    let metrics = WindowMetrics::new([800, 600], 1.0).unwrap();
    let camera = Camera2d::new([1e20, 0.0], std::f64::consts::FRAC_PI_4, 1.0).unwrap();
    let corners = [[0.0, 0.0], [800.0, 0.0], [800.0, 600.0], [0.0, 600.0]];
    let expected = [
        [50.0, -50.0],
        [450.0, 350.0],
        [750.0, 650.0],
        [350.0, 250.0],
    ];
    for (corner, expected) in corners.into_iter().zip(expected) {
        let world = camera.screen_to_world(corner, (800.0, 600.0)).unwrap();
        assert_eq!(world[0], 1e20);
        close(
            camera.world_to_screen(world, (800.0, 600.0)).unwrap(),
            expected,
            1e-10,
        );
    }
    assert_eq!(
        ViewportMapping::new(metrics, metrics.full_panel(), ARENA, camera),
        Err(ViewportError::Unrepresentable)
    );
}

#[test]
fn accepts_large_rotated_camera_with_subpixel_corner_error() {
    let center = [1e14, -2e14];
    let camera = Camera2d::new(center, std::f64::consts::FRAC_PI_4, 1.0).unwrap();
    let view = full([800, 600], 1.0, ARENA, camera);
    assert_eq!(
        view.pick(PhysicalPoint([400.0, 300.0])),
        Pick2d::Inside { world: center }
    );
    for corner in [[0.0, 0.0], [800.0, 0.0], [800.0, 600.0], [0.0, 600.0]] {
        let world = view
            .physical_to_world_unrestricted(PhysicalPoint(corner))
            .unwrap();
        close(view.world_to_physical(world).unwrap().0, corner, 0.03);
    }
}

#[test]
fn evaluates_corner_error_at_the_physical_display_scale() {
    let camera = Camera2d::new([1e16, 0.0], 0.0, 1.0).unwrap();
    let policy = Visibility2d::Fit {
        reference: [803.0, 601.0],
    };
    let metrics = WindowMetrics::new([803, 601], 1.0).unwrap();
    // At 1:1 the view's half-unit residual exceeds one quarter physical pixel.
    assert_eq!(
        ViewportMapping::new(metrics, metrics.full_panel(), policy, camera),
        Err(ViewportError::Unrepresentable)
    );
    let smaller = full([200, 150], 1.0, policy, camera);
    let origin = smaller.content().min();
    let world = smaller.physical_to_world_unrestricted(origin).unwrap();
    let residual = smaller.world_to_physical(world).unwrap().0[0] - origin.0[0];
    assert!(residual.abs() > 0.1 && residual.abs() <= 0.25);
}

#[test]
fn camera_frames_are_distinct_under_the_same_window_metrics() {
    let first = full([800, 600], 1.0, ARENA, camera());
    let other_camera = Camera2d::new([20.0, 11.0], 0.0, 1.0).unwrap();
    let second = full([800, 600], 1.0, ARENA, other_camera);
    let a = PresentationIdentity {
        metrics_generation: WindowMetricsGeneration(4),
        frame_id: PresentationFrameId(8),
    };
    let b = PresentationIdentity {
        frame_id: PresentationFrameId(9),
        ..a
    };
    assert_eq!(first.metrics(), second.metrics());
    assert_eq!(a.metrics_generation, b.metrics_generation);
    assert_ne!(a, b);
    assert_ne!(
        first.pick(PhysicalPoint([400.0, 300.0])),
        second.pick(PhysicalPoint([400.0, 300.0]))
    );
    let missing: Option<&ViewportMapping> = None;
    assert_eq!(
        missing.map_or(Pick2d::Unavailable, |view| view
            .pick(PhysicalPoint([400.0, 300.0]))),
        Pick2d::Unavailable
    );
}

#[test]
fn generated_round_trips_cover_aspects_dpi_offsets_and_cameras() {
    let mut seed = 0x011b_2026_1203_u64;
    let mut unit = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 11) as f64 / (1_u64 << 53) as f64
    };
    for size in [
        [640, 640],
        [800, 600],
        [1280, 720],
        [1280, 800],
        [1680, 720],
        [501, 1001],
        [3, 4001],
        [4001, 3],
    ] {
        for dpi in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for policy in [
                Visibility2d::LegacyLogical,
                ARENA,
                Visibility2d::FixedHeight { height: 600.0 },
            ] {
                let metrics = WindowMetrics::new([size[0] + 17, size[1] + 19], dpi).unwrap();
                let camera =
                    Camera2d::new([-19.0, 23.0], -1.7 + unit() * 3.4, 0.5 + unit() * 3.0).unwrap();
                let view = ViewportMapping::new(
                    metrics,
                    PhysicalRect {
                        origin: [7, 11],
                        size,
                    },
                    policy,
                    camera,
                )
                .unwrap();
                let rect = view.content();
                for _ in 0..24 {
                    let p = PhysicalPoint(std::array::from_fn(|i| {
                        rect.min().0[i] + (0.01 + 0.98 * unit()) * rect.size()[i]
                    }));
                    let Pick2d::Inside { world } = view.pick(p) else {
                        panic!("unexpected pick {p:?}")
                    };
                    close(view.world_to_physical(world).unwrap().0, p.0, 1e-8);
                    close(
                        metrics
                            .logical_to_physical(metrics.physical_to_logical(p).unwrap())
                            .unwrap()
                            .0,
                        p.0,
                        1e-10,
                    );
                    let v = view.physical_to_viewport(p).unwrap();
                    close(view.viewport_to_physical(v).unwrap().0, p.0, 1e-10);
                }
            }
        }
    }
}
