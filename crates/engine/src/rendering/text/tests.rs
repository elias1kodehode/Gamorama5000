use super::*;
use crate::Camera2d;
use crate::text::tests::{FONT, STYLE, catalog, table};
use crate::text::{Fonts, HorizontalAlign, TextStyle};
use crate::viewport::{ViewportMapping, Visibility2d};
use std::sync::Arc;

#[test]
fn ceiling_at_every_edge_and_invalid_scales() {
    for (i, b) in BUCKETS.into_iter().enumerate() {
        let edge = f64::from(b);
        for v in [edge.next_down(), edge] {
            assert_eq!(Bucket::select(1.0, v, [1.0; 2]), Some(Bucket(b)));
        }
        let next = BUCKETS.get(i + 1).copied().unwrap_or(128);
        assert_eq!(
            Bucket::select(1.0, edge.next_up(), [1.0; 2]),
            Some(Bucket(next))
        );
    }
    for v in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(Bucket::select(18.0, v, [1.0; 2]), None);
        assert_eq!(Bucket::select(18.0, 1.0, [1.0, v]), None);
        assert_eq!(Bucket::select(v as f32, 1.0, [1.0; 2]), None);
    }
    assert_eq!(Bucket::select(18.0, 1.0, [1.0, 1.4]), Some(Bucket(28)));
    assert_eq!(Bucket::select(18.0, f64::MAX, [2.0; 2]), Some(Bucket(128)));
    assert_eq!(
        Bucket::select(18.0, f64::MIN_POSITIVE, [0.01; 2]),
        Some(Bucket(8))
    );
}

#[test]
fn prepared_world_and_overlay_use_their_own_physical_mapping() {
    for (dpi, overlay) in [(1.0, 18), (1.25, 24), (2.0, 40)] {
        let metrics = WindowMetrics::new([1600, 1000], dpi).unwrap();
        for angle in [0.0, 0.71, 1.7, 2.431, 5.707] {
            let object = Transform2d::new([17.0, -22.0], angle, 1.0).unwrap();
            assert_eq!(
                Bucket::overlay(18.0, object, metrics),
                Some(Bucket(overlay))
            );
            for (visibility, zoom, bucket) in [
                (
                    Visibility2d::Fit {
                        reference: [800.0, 400.0],
                    },
                    0.5,
                    18,
                ),
                (
                    Visibility2d::Fit {
                        reference: [800.0, 400.0],
                    },
                    2.0,
                    80,
                ),
                (Visibility2d::FixedHeight { height: 250.0 }, 1.0, 80),
                (Visibility2d::LegacyLogical, 1.0, overlay),
            ] {
                let camera = Camera2d::new([-57.0, 11.0], -angle, zoom).unwrap();
                let map = ViewportMapping::new(metrics, metrics.full_panel(), visibility, camera)
                    .unwrap();
                assert_eq!(
                    Bucket::world(
                        18.0,
                        camera
                            .local_to_view(object, map.reference_extent().map(|v| v * 0.5))
                            .unwrap(),
                        map.reference_extent(),
                        NativeViewport::new(map).unwrap()
                    ),
                    Some(Bucket(bucket))
                );
            }
        }
        let double = Transform2d::new([0.0; 2], 0.423, 2.0).unwrap();
        assert_eq!(
            Bucket::overlay(9.0, double.compose(double).unwrap(), metrics),
            Bucket::overlay(36.0, Transform2d::IDENTITY, metrics)
        );
    }
}

#[test]
fn offscreen_world_bucket_uses_attachment_density_and_overlay_shares_the_atlas_budget() {
    use crate::Color;
    use crate::presentation::{
        CompositePlacement, CompositeSampling, FixedWorldTarget, PresentationConfig,
        PresentationFrame, WorldRenderMode,
    };
    let extent = [800.0, 600.0];
    let camera = Camera2d::new([400.0, 300.0], 0.3, 1.0).unwrap();
    let mut frame = PresentationFrame::new(PresentationConfig {
        visibility: Visibility2d::Fit { reference: extent },
        camera,
        ..Default::default()
    });
    frame.begin_frame(None);
    frame.observe([1600, 1200], 1.25, true);
    let direct = frame.prepare_world().unwrap();
    let target = FixedWorldTarget::new(
        [400, 300],
        CompositeSampling::Linear,
        CompositePlacement::ContinuousFit,
        Color::WHITE,
    )
    .unwrap();
    frame
        .set_world_rendering(WorldRenderMode::Fixed(target))
        .unwrap();
    let fixed = frame.prepare_world().unwrap();
    let world = camera
        .local_to_view(Transform2d::IDENTITY, [400.0, 300.0])
        .unwrap();
    let world_bucket = |prepared: crate::presentation::PreparedPresentation| {
        Bucket::world(18.0, world, extent, prepared.world_viewport).unwrap()
    };
    let hud_bucket = |prepared: crate::presentation::PreparedPresentation| {
        Bucket::overlay(18.0, Transform2d::IDENTITY, prepared.mapping.metrics()).unwrap()
    };
    assert_eq!(
        (
            world_bucket(direct),
            world_bucket(fixed),
            hud_bucket(direct),
            hud_bucket(fixed)
        ),
        (Bucket(40), Bucket(10), Bucket(24), Bucket(24))
    );
    let (mut fonts, font) = catalog();
    let label = fonts
        .layout(
            font,
            "ABCDEFGHIJKLMNO PQRSTUVWXYZabcdefghi jklmnopqrstuvwxyz",
            STYLE,
        )
        .unwrap();
    let mut cache = GlyphCache::default();
    cache.begin_redraw();
    for i in label.drawable_indices() {
        cache
            .prepare(&label, i, world_bucket(fixed), |_, _| Ok::<_, ()>(()))
            .unwrap();
    }
    assert_eq!(cache.atlas.redraw.attempts, 52);
    let mut deferred = 0;
    for i in label.drawable_indices() {
        let glyph = cache
            .prepare(&label, i, hud_bucket(fixed), |_, _| Ok::<_, ()>(()))
            .unwrap();
        deferred += usize::from(glyph == PreparedGlyph::Deferred);
    }
    assert_eq!(cache.atlas.redraw.attempts, 64);
    assert_eq!(deferred, 40);
    assert!(cache.atlas.redraw.accepted_bytes <= 256 * 1024);
}

fn prepare(cache: &mut GlyphCache, layout: &TextLayout, index: usize, ppem: u16) -> PreparedGlyph {
    cache
        .prepare(layout, index, Bucket(ppem), |_, _| Ok::<_, ()>(()))
        .unwrap()
}

#[test]
fn real_masks_match_prior_probe_and_guards_are_zero_on_reuse() {
    let (mut fonts, font) = catalog();
    let mut cache = GlyphCache::default();
    // Unpadded golden measurements from 011D.2A.1 masks.tsv.
    for (s, i, ppem, left, top, w, h, covered, partial) in [
        ("A", 0, 18, 0, 13, 12, 13, 79, 66),
        ("j", 0, 40, -3, 30, 11, 40, 172, 95),
        ("j", 0, 18, -1, 14, 5, 19, 55, 42),
        ("\u{c5}", 0, 18, 0, 16, 12, 16, 94, 79),
        ("\u{e6}", 0, 18, 0, 10, 15, 11, 116, 100),
        ("x\u{30a}", 1, 18, -2, 15, 5, 5, 19, 19),
        ("\u{ff21}", 0, 18, 1, 13, 9, 13, 67, 67),
    ] {
        let layout = fonts.layout(font, s, STYLE).unwrap();
        let glyph = &layout.glyphs()[i];
        let mut uploaded = None;
        let output = cache
            .prepare(&layout, i, Bucket(ppem), |tile, bytes| {
                uploaded = Some((tile.mask, bytes.to_vec()));
                Ok::<_, ()>(())
            })
            .unwrap();
        let (mask, bytes) = uploaded.unwrap();
        assert_eq!(
            (mask.left, mask.top, mask.size),
            (left, top, [w + 2, h + 2])
        );
        let pitch = usize::from(w + 2);
        assert_eq!(bytes.len(), pitch * usize::from(h + 2));
        for (row, y) in bytes.chunks_exact(pitch).zip(0..) {
            assert_eq!((row[0], row[pitch - 1]), (0, 0));
            if y == 0 || y == h + 1 {
                assert!(row.iter().all(|&v| v == 0));
            }
        }
        assert_eq!(bytes.iter().filter(|&&v| v > 0).count(), covered);
        assert_eq!(bytes.iter().filter(|&&v| v > 0 && v < 255).count(), partial);
        println!(
            "mask id={} ppem={ppem} left={left} top={top} width={w} height={h} covered={covered} partial={partial} padded_bytes={}",
            glyph.id,
            bytes.len()
        );
        if let Some(dir) = std::env::var_os("GAMORAMA_MASK_EVIDENCE") {
            let mut pgm = format!("P5\n{} {}\n255\n", w + 2, h + 2).into_bytes();
            pgm.extend_from_slice(&bytes);
            std::fs::write(
                std::path::Path::new(&dir).join(format!("glyph-{}-{ppem}.pgm", glyph.id)),
                pgm,
            )
            .unwrap();
        }
        assert!(matches!(output,PreparedGlyph::Coverage {missing,..} if missing == (glyph.id==0)));
    }
}

#[test]
fn local_geometry_preserves_shaped_mark_alignment_and_negative_bearing() {
    let (mut fonts, font) = catalog();
    let mut cache = GlyphCache::default();
    let layout = fonts
        .layout(
            font,
            "j\nx\u{30a}",
            TextStyle {
                line_align: HorizontalAlign::End,
                ..STYLE
            },
        )
        .unwrap();
    let metrics = layout.metrics();
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.002, "{a} vs {b}");
    let PreparedGlyph::Coverage { quad, .. } = prepare(&mut cache, &layout, 2, 18) else {
        panic!()
    };
    // x advance 9.522; mark offset -4.824. Baseline 19.242 + 24.516.
    near(quad.local[0][0], 9.522 - 4.824 - 3.0);
    near(quad.local[0][1], 19.242 + 24.516 - 16.0);
    assert_eq!(quad.uv, [[0.0, 0.0], [7.0 / 512.0, 7.0 / 512.0]]);
    let j_advance = fonts.layout(font, "j", STYLE).unwrap().metrics().size()[0];
    for (ppem, left, top, w, h) in [(18, -1, 14, 5, 19), (40, -3, 30, 11, 40)] {
        let PreparedGlyph::Coverage { quad, .. } = prepare(&mut cache, &layout, 0, ppem) else {
            panic!()
        };
        let factor = 18.0 / f32::from(ppem);
        near(
            quad.local[0][0],
            9.522 - j_advance + (left - 1) as f32 * factor,
        );
        near(quad.local[0][1], 19.242 - (top + 1) as f32 * factor);
        near(quad.local[1][0] - quad.local[0][0], (w + 2) as f32 * factor);
        near(quad.local[1][1] - quad.local[0][1], (h + 2) as f32 * factor);
        assert_eq!(layout.metrics(), metrics);
    }
}

#[test]
fn cache_identity_and_borrowed_face_lifetime() {
    let mut fonts = Fonts::new();
    let bytes = Arc::<[u8]>::from(FONT);
    let weak = Arc::downgrade(&bytes);
    let mut cache = GlyphCache::default();
    let a = fonts.register(bytes, 0).unwrap();
    let b = fonts.register(Arc::from(FONT), 0).unwrap();
    let first = fonts.layout(a, "A", STYLE).unwrap();
    let second = fonts.layout(b, "A", STYLE).unwrap();
    drop(fonts);
    let quad = prepare(&mut cache, &first, 0, 18);
    assert_ne!(quad, prepare(&mut cache, &second, 0, 18));
    assert_ne!(quad, prepare(&mut cache, &first, 0, 24));
    cache.begin_redraw();
    assert_eq!(quad, prepare(&mut cache, &first.clone(), 0, 18));
    assert_eq!(
        (
            cache.atlas.redraw.hits,
            cache.atlas.redraw.attempts,
            cache.atlas.redraw.accepted_bytes
        ),
        (1, 0, 0)
    );
    drop(first);
    assert!(weak.upgrade().is_none());
}

#[test]
fn fallback_geometry_and_spaces_bypass_cache() {
    let (mut fonts, _) = catalog();
    let mut bytes = FONT.to_vec();
    let (_, loca) = table(FONT, b"loca");
    let (_, head) = table(FONT, b"head");
    let stride = if FONT[head + 51] == 1 { 4 } else { 2 };
    bytes.copy_within(loca..loca + stride, loca + stride);
    let face = fonts.register(Arc::from(bytes), 0).unwrap();
    let label = fonts.layout(face, "\u{ff21} ", STYLE).unwrap();
    let mut cache = GlyphCache::default();
    let PreparedGlyph::Box {
        edges,
        missing: true,
    } = prepare(&mut cache, &label, 0, 18)
    else {
        panic!()
    };
    for (actual, expected) in edges[0].into_iter().zip([0.0, 5.742, 10.8, 6.867]) {
        assert!((actual - expected).abs() < 0.00001);
    }
    assert_eq!(
        prepare(&mut cache, &label, 1, 18),
        PreparedGlyph::Whitespace
    );
    assert_eq!((cache.atlas.redraw.misses, cache.atlas.page_count), (0, 0));
}

#[test]
fn real_empty_and_damaged_contours_keep_distinct_outcomes() {
    let (mut fonts, _) = catalog();
    let (_, head) = table(FONT, b"head");
    let (_, loca) = table(FONT, b"loca");
    let (_, glyf) = table(FONT, b"glyf");
    let id = 36; // Noto Sans U+0041.
    let start = glyf
        + if FONT[head + 51] == 1 {
            let at = loca + id * 4;
            u32::from_be_bytes(FONT[at..at + 4].try_into().unwrap()) as usize
        } else {
            let at = loca + id * 2;
            usize::from(u16::from_be_bytes(FONT[at..at + 2].try_into().unwrap())) * 2
        };
    let mut cache = GlyphCache::default();
    for contours in [0i16, i16::MAX] {
        let mut bytes = FONT.to_vec();
        bytes[start..start + 2].copy_from_slice(&contours.to_be_bytes());
        let face = fonts.register(Arc::from(bytes), 0).unwrap();
        let label = fonts.layout(face, "A", STYLE).unwrap();
        if contours == 0 {
            assert_eq!(prepare(&mut cache, &label, 0, 18), PreparedGlyph::Empty);
            assert_eq!(prepare(&mut cache, &label, 0, 18), PreparedGlyph::Empty);
            assert_eq!(cache.atlas.redraw.hits, 1);
        } else {
            assert!(matches!(
                prepare(&mut cache, &label, 0, 18),
                PreparedGlyph::Box { missing: false, .. }
            ));
        }
    }
    assert_eq!(
        (cache.atlas.redraw.attempts, cache.atlas.page_count),
        (0, 0)
    );
}

#[test]
fn oversized_real_outline_is_rejected_once_before_coverage_allocation() {
    let (mut fonts, _) = catalog();
    let mut bytes = FONT.to_vec();
    let (_, head) = table(FONT, b"head");
    bytes[head + 18..head + 20].copy_from_slice(&64u16.to_be_bytes());
    let face = fonts.register(Arc::from(bytes), 0).unwrap();
    let label = fonts.layout(face, "A", STYLE).unwrap();
    let mut cache = GlyphCache::default();
    for _ in 0..2 {
        assert_eq!(
            prepare(&mut cache, &label, 0, 128),
            PreparedGlyph::Rejected(atlas::Rejection::Raster(
                crate::text::RasterError::DimensionLimit
            ))
        );
    }
    assert_eq!(
        (cache.atlas.redraw.attempts, cache.atlas.page_count),
        (1, 0)
    );
}
