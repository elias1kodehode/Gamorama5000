use super::*;
use crate::drawing::{BatchKind, LayerProjection, SpriteFrame};

mod panels;

const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};

fn config(visibility: Visibility2d) -> PresentationConfig {
    PresentationConfig {
        visibility,
        camera: Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap(),
        ..Default::default()
    }
}

fn frame(size: [u32; 2], visibility: Visibility2d) -> PresentationFrame {
    let mut frame = PresentationFrame::new(config(visibility));
    frame.observe(size, 1.0, true);
    frame.begin_frame(Some(1));
    frame
}

#[test]
fn preparation_requires_commands_to_have_had_an_update_and_valid_metrics() {
    let mut frame = PresentationFrame::new(config(FIT));
    assert!(frame.last_presented().is_none());
    assert!(frame.prepare().is_none());
    frame.observe([1281, 720], 1.0, true);
    assert!(frame.prepare().is_none());
    frame.begin_frame(None);
    assert!(frame.prepare().is_some());
    frame.observe([1281, 720], f64::NAN, true);
    assert!(frame.prepare().is_none());
    frame.observe([2, 1], 1.0, true);
    frame.set_view(
        Visibility2d::Fit {
            reference: [1.0, 4.0],
        },
        config(FIT).camera,
    );
    assert!(frame.prepare().is_none());
}

#[test]
fn prepares_and_publishes_only_a_successful_attempt() {
    let mut frame = frame([1281, 720], FIT);
    let first = frame.prepare().unwrap();
    assert!(frame.last_presented().is_none());
    frame.did_present(first);
    let prior = frame.last_presented().unwrap();
    assert_eq!(prior.identity.frame_id, PresentationFrameId(1));
    let changed_camera = Camera2d::new([510.0, 360.0], 0.5, 1.2).unwrap();
    frame.set_view(FIT, changed_camera);
    let changed = frame.prepare().unwrap();
    // A skip or failure drops the prepared value without publication.
    assert_eq!(frame.last_presented(), Some(prior));
    frame.did_present(changed);
    let presented = frame.last_presented().unwrap();
    assert_eq!(
        presented.identity.metrics_generation,
        prior.identity.metrics_generation
    );
    assert_eq!(presented.identity.frame_id, PresentationFrameId(2));
    assert_eq!(presented.mapping.camera(), changed_camera);
    frame.did_present(changed);
    assert_eq!(
        frame.last_presented().unwrap().identity.frame_id,
        PresentationFrameId(3)
    );
}

#[test]
fn metrics_invalidation_discards_the_previous_mapping_and_stale_attempts() {
    let mut frame = frame([1281, 720], FIT);
    let initial = frame.prepare().unwrap();
    frame.did_present(initial);
    frame.observe([0, 0], 1.0, false);
    assert!(frame.last_presented().is_none());
    assert!(frame.prepare().is_none());
    frame.observe([801, 601], 1.25, true);
    let recovered = frame.prepare().unwrap();
    assert_eq!(recovered.mapping.metrics().physical_size(), [801, 601]);
    assert_eq!(recovered.mapping.metrics().scale_factor(), 1.25);
    frame.did_present(initial);
    assert!(frame.last_presented().is_none());
    frame.did_present(recovered);
    assert_eq!(
        frame.last_presented().unwrap().identity.frame_id,
        PresentationFrameId(2)
    );
    assert_ne!(initial.generation, recovered.generation);
    frame.observe([801, 601], 1.5, true);
    assert!(frame.last_presented().is_none());
}

#[test]
fn native_viewport_preserves_pixel_centers_on_fractional_and_odd_bounds() {
    let odd = frame([1281, 720], FIT).prepare().unwrap();
    assert_eq!(odd.viewport.origin, [160.5, 0.0]);
    assert_eq!(odd.viewport.size, [960.0, 720.0]);
    assert_eq!(odd.viewport.scissor.origin, [160, 0]);
    assert_eq!(odd.viewport.scissor.size, [960, 720]);
    for size in [[601, 801], [1680, 720], [1, 55], [55, 1], [32_768, 32_768]] {
        let prepared = frame(size, FIT).prepare().unwrap();
        assert_eq!(
            prepared.viewport.scissor,
            prepared.mapping.raster_coverage()
        );
    }
    assert!(
        frame([16_777_217, 9], Visibility2d::LegacyLogical)
            .prepare()
            .is_none()
    );
    let near_half = Visibility2d::Fit {
        reference: [100.00000008, 100.0],
    };
    assert!(frame([101, 100], near_half).prepare().is_none());
}

#[test]
fn ordinary_fit_half_pixel_bounds_prepare_and_publish() {
    use crate::viewport::{PhysicalPoint, Pick2d};

    let mut rejected = Vec::new();
    for ([width, height], expected) in [
        ([656, 603], [55.5, 547.5]),
        ([328, 301], [27.5, 273.5]),
        ([1312, 1201], [108.5, 1092.5]),
    ] {
        let mut frame = frame([width, height], FIT);
        frame.observe([width, height], 1.25, true);
        let metrics = frame.metrics().unwrap();
        let map =
            ViewportMapping::new(metrics, metrics.full_panel(), FIT, config(FIT).camera).unwrap();
        let native = frame.prepare();
        eprintln!(
            "{width}x{height}: y={:?}, scissor={:?}, native={}",
            [map.content().min().0[1], map.content().max().0[1]],
            map.raster_coverage(),
            native.is_some()
        );
        let Some(prepared) = native else {
            rejected.push([width, height]);
            continue;
        };
        assert_eq!(
            [map.content().min().0[1], map.content().max().0[1]],
            expected
        );
        frame.did_present(prepared);
        let presented = frame.last_presented().unwrap().mapping;
        assert_eq!(presented, map);
        assert_eq!(prepared.viewport.scissor, presented.raster_coverage());
        let y = prepared.viewport.scissor.origin[1];
        assert!(matches!(
            presented.pick(PhysicalPoint::pixel_center([0, y])),
            Pick2d::Inside { .. }
        ));
        assert_eq!(
            presented.pick(PhysicalPoint::pixel_center([0, y - 1])),
            Pick2d::Bar
        );
        assert_eq!(
            presented.pick(PhysicalPoint::pixel_center([
                0,
                y + prepared.viewport.scissor.size[1]
            ])),
            Pick2d::Bar
        );
    }
    assert!(
        rejected.is_empty(),
        "usable fit sizes rejected: {rejected:?}"
    );
}

#[test]
fn exact_and_near_half_pixel_edges_keep_their_own_coverage() {
    use crate::viewport::PhysicalPoint;

    let height_limited = frame([1001, 600], FIT).prepare().unwrap();
    let content = height_limited.mapping.content();
    assert_eq!(content.min(), PhysicalPoint([100.5, 0.0]));
    assert_eq!(content.max(), PhysicalPoint([900.5, 600.0]));
    assert_eq!(height_limited.viewport.scissor.origin, [100, 0]);
    assert_eq!(height_limited.viewport.scissor.size, [800, 600]);
    assert!(!content.contains(PhysicalPoint([100.5_f64.next_down(), 300.0])));
    assert!(content.contains(PhysicalPoint([100.5_f64.next_up(), 300.0])));
    assert!(content.contains(PhysicalPoint([900.5_f64.next_down(), 300.0])));
    assert!(!content.contains(PhysicalPoint([900.5_f64.next_up(), 300.0])));

    let metrics = WindowMetrics::new([101, 100], 1.0).unwrap();
    for (reference_width, origin, width) in [(100.00000008, 0, 101), (99.99999992, 1, 99)] {
        let visibility = Visibility2d::Fit {
            reference: [reference_width, 100.0],
        };
        let mapping = ViewportMapping::new(
            metrics,
            metrics.full_panel(),
            visibility,
            config(FIT).camera,
        )
        .unwrap();
        assert_eq!(mapping.raster_coverage().origin[0], origin);
        assert_eq!(mapping.raster_coverage().size[0], width);
        // This deliberately nonintegral reference genuinely crosses both
        // half-pixel edges by less than the f32 viewport can represent.
        assert!(NativeViewport::new(mapping).is_none());
    }
}

#[test]
fn ordinary_fit_size_sweep_matches_integer_pixel_center_oracle() {
    fn ceil_ratio(numerator: i64, denominator: i64) -> i64 {
        -(-numerator).div_euclid(denominator)
    }

    let mut count = 0;
    for width in 300..=2000 {
        for height in 300..=1200 {
            let size = [width, height];
            let scale = [1.0, 1.25, 1.5, 2.0][((width + height) % 4) as usize];
            let metrics = WindowMetrics::new(size, scale).unwrap();
            let mapping =
                ViewportMapping::new(metrics, metrics.full_panel(), FIT, config(FIT).camera)
                    .unwrap();
            let viewport = NativeViewport::new(mapping)
                .unwrap_or_else(|| panic!("ordinary fit rejected at {size:?}, scale {scale}"));
            let [w, h] = size.map(i64::from);
            // With a 4:3 reference the fitted length on the other axis is
            // 3*w/4 or 4*h/3. Derive edge coverage using integer ratios.
            let (axis, center_term, fitted_term, denominator) = if 3 * w <= 4 * h {
                (1, 4 * h, 3 * w, 8)
            } else {
                (0, 3 * w, 4 * h, 6)
            };
            let first = ceil_ratio(
                2 * (center_term - fitted_term) - denominator,
                2 * denominator,
            ) as u32;
            let end = ceil_ratio(
                2 * (center_term + fitted_term) - denominator,
                2 * denominator,
            ) as u32;
            let mut expected = metrics.full_panel();
            expected.origin[axis] = first;
            expected.size[axis] = end - first;
            assert_eq!(
                mapping.raster_coverage(),
                expected,
                "{size:?}, scale {scale}"
            );
            assert_eq!(viewport.scissor, expected, "{size:?}, scale {scale}");
            count += 1;
        }
    }
    assert_eq!(count, 1_532_601);
    eprintln!("{count} ordinary fit sizes prepared with matching integer pixel coverage");
}

#[test]
fn world_clip_space_overlay_and_texture_order_remain_independent() {
    let mut frame = frame([1280, 720], FIT);
    frame.observe([1280, 720], 1.25, true);
    let prepared = frame.prepare().unwrap();
    let texture = TextureHandle::test(1, 0, [1, 1]);
    let foreign = TextureHandle::test(2, 0, [1, 1]);
    let translucent = Color::rgba(0.1, 0.2, 0.3, 0.4);
    frame
        .world()
        .fill_rectangle(0.0, 0.0, 20.0, 20.0, translucent);
    assert!(
        !frame
            .world()
            .draw_sprite(foreign, [0.0, 0.0, 10.0, 10.0], Color::WHITE)
    );
    assert!(
        frame
            .world()
            .draw_sprite(texture, [0.0, 0.0, 10.0, 10.0], translucent)
    );
    assert!(
        frame
            .world()
            .draw_sprite(texture, [10.0, 0.0, 10.0, 10.0], translucent)
    );
    assert!(
        frame
            .overlay()
            .draw_sprite(texture, [16.0, 24.0, 10.0, 10.0], translucent)
    );
    frame
        .overlay()
        .fill_rectangle(16.0, 24.0, 20.0, 10.0, translucent);
    let mut primitives = Vec::new();
    let mut output = SpriteFrame::default();
    frame
        .world
        .append_layer(
            LayerProjection::Configured {
                extent: prepared.mapping.reference_extent(),
                camera: Some(prepared.mapping.camera()),
            },
            &mut primitives,
            &mut output,
            #[cfg(feature = "text")]
            None,
        )
        .unwrap();
    frame
        .overlay
        .append_layer(
            LayerProjection::Configured {
                extent: prepared.mapping.metrics().logical_size(),
                camera: None,
            },
            &mut primitives,
            &mut output,
            #[cfg(feature = "text")]
            None,
        )
        .unwrap();
    assert_eq!(primitives[0].position, [-1.0, 1.0]);
    assert_eq!(output.vertices[0].position, [-1.0, 1.0]);
    // Full-client physical anchor (20,30), including the letterbox bar.
    let expected = [2.0 * 20.0 / 1280.0 - 1.0, 1.0 - 2.0 * 30.0 / 720.0];
    assert_eq!(output.vertices[12].position, expected);
    assert_eq!(primitives[6].position, expected);
    assert_eq!(primitives[6].color[3], 0.4);
    assert_eq!(
        output
            .batches
            .iter()
            .map(|b| (b.kind, b.vertices.clone()))
            .collect::<Vec<_>>(),
        [
            (BatchKind::Primitive, 0..6),
            (BatchKind::Sprite(0), 0..12),
            (BatchKind::Sprite(0), 12..18),
            (BatchKind::Primitive, 6..12)
        ],
    );
}
