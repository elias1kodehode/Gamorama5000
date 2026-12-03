use super::*;

fn fixture() -> Face {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../evidence/011d2a1/font/NotoSans-Regular.ttf");
    Face::new(read_bounded(&path).unwrap(), 0).unwrap()
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "{a} differs from {b}");
}

fn make(text: &str, face: &Face, a: Alignment) -> layout::Layout {
    layout(
        text,
        face,
        &mut ShapeContext::new(),
        &mut Raster::default(),
        18.0,
        a,
    )
    .unwrap()
}

#[test]
fn stable_face_key_and_independent_metrics() {
    let face = fixture();
    let a = face.font();
    let b = face.font();
    assert_eq!(a.key, b.key);
    assert_ne!(a.key, fixture().font().key);
    assert!(std::ptr::eq(a.data, b.data));
    assert_eq!(a.offset, 0);
    assert_eq!(face.metrics.units_per_em, 1000);
    assert_eq!(face.metrics.glyph_count, 3884);
    close(face.metrics.ascent, 1069.0);
    close(face.metrics.descent, 293.0);
    close(face.metrics.leading, 0.0);
    assert_eq!(face.nominal('A').0, 36);
    close(face.nominal('A').1, 639.0);
}

#[test]
fn norwegian_and_hud_have_valid_glyphs_and_utf8_association() {
    let face = fixture();
    let mut context = ShapeContext::new();
    for &(name, text) in CASES {
        let run = shape(&mut context, face.font(), text, 18.0, &[]);
        assert!(!run.is_empty(), "{name}");
        assert!(run.iter().all(|g| text.get(g.source.clone()).is_some()
            && g.components.iter().all(|r| text.get(r.clone()).is_some())));
        assert_eq!(
            run.iter().filter(|g| g.id == 0).count(),
            usize::from(name == "missing")
        );
    }
    for (ch, id) in "æøåÆØÅ".chars().zip([168, 186, 167, 136, 154, 135]) {
        assert_eq!(face.nominal(ch).0, id);
    }
}

#[test]
fn pair_kerning_and_standard_ligature_are_effective() {
    let face = fixture();
    let mut context = ShapeContext::new();
    for (pair, expected_units) in [("AV", 639.0 + 600.0), ("To", 556.0 + 605.0)] {
        let plain = shape(&mut context, face.font(), pair, 18.0, &[("kern", 0)]);
        let kerned = shape(&mut context, face.font(), pair, 18.0, &[]);
        let simple = plain.iter().map(|g| g.advance).sum::<f32>();
        close(simple, expected_units * 0.018);
        assert!(kerned.iter().map(|g| g.advance).sum::<f32>() < simple);
    }
    let liga = shape(&mut context, face.font(), "ffi", 18.0, &[]);
    let plain = shape(
        &mut context,
        face.font(),
        "ffi",
        18.0,
        &[("liga", 0), ("clig", 0)],
    );
    assert!(liga.iter().any(|g| !g.components.is_empty()));
    assert!(plain.iter().all(|g| g.components.is_empty()));
}

fn coverage(face: &Face, text: &str) -> (f32, Vec<u8>) {
    let mut context = ShapeContext::new();
    let mut raster = Raster::default();
    let glyphs = shape(&mut context, face.font(), text, 40.0, &[]);
    let mut output = vec![0; 80 * 64];
    let mut pen = 0.0f32;
    for g in glyphs {
        if let Some((mask, bytes)) = raster.mask(face.font(), g.id, 40, false).unwrap() {
            let x = 12 + (pen + g.offset[0]).round() as i32 + mask.left;
            let y = 48 + g.offset[1].round() as i32 - mask.top;
            for (i, &alpha) in bytes.iter().enumerate() {
                let x = x + (i % mask.width as usize) as i32;
                let y = y + (i / mask.width as usize) as i32;
                let index = y as usize * 80 + x as usize;
                output[index] = output[index].max(alpha);
            }
        }
        pen += g.advance;
    }
    (pen, output)
}

#[test]
fn composed_and_decomposed_accents_agree_in_coverage() {
    let face = fixture();
    for (composed, decomposed) in [("å", "a\u{030A}"), ("é", "e\u{0301}")] {
        let (p, pixels) = coverage(&face, composed);
        let (q, other) = coverage(&face, decomposed);
        close(p, q);
        assert!(pixels.iter().any(|&v| v != 0));
        assert_eq!(pixels, other);
    }
    let l = make("x\u{030a}", &face, Alignment::Start);
    let bare = make("x", &face, Alignment::Start);
    assert!(l.ink.unwrap()[1] < bare.ink.unwrap()[1]);
    close(l.advance_width, bare.advance_width);
}

#[test]
fn empty_whitespace_and_negative_bearings_are_distinct() {
    let face = fixture();
    let empty = make("", &face, Alignment::Start);
    assert!(empty.lines.is_empty() && empty.ink.is_none());
    close(empty.height, 0.0);
    close(empty.advance_width, 0.0);
    let spaces = make("   ", &face, Alignment::Start);
    assert!(spaces.ink.is_none());
    close(spaces.advance_width, 3.0 * 260.0 * 0.018);
    let trimmed = make("AV", &face, Alignment::Start);
    let padded = make("  AV  ", &face, Alignment::Start);
    close(
        padded.advance_width - trimmed.advance_width,
        4.0 * 260.0 * 0.018,
    );
    assert!(make("j", &face, Alignment::Start).ink.unwrap()[0] < 0.0);
}

#[test]
fn explicit_lines_tabs_and_alignment_follow_measurement() {
    let face = fixture();
    let lf = make("AV\nTo\n", &face, Alignment::Start);
    let crlf = make("AV\r\nTo\r\n", &face, Alignment::Start);
    assert_eq!(lf.lines.len(), 3);
    close(lf.lines[0].baseline, 1069.0 * 0.018);
    close(lf.lines[1].baseline - lf.lines[0].baseline, 1362.0 * 0.018);
    close(lf.height, 3.0 * 1362.0 * 0.018);
    close(lf.height, crlf.height);
    assert_eq!(lf.ink, crlf.ink);
    assert_eq!(crlf.glyphs[2].shaped.source.start, 4);
    let tab = make("A\tV", &face, Alignment::Start);
    close(tab.glyphs[1].origin[0], 4.0 * 260.0 * 0.018);
    close(tab.advance_width, (4.0 * 260.0 + 600.0) * 0.018);
    let center = make("A\nAAAA", &face, Alignment::Center);
    let end = make("A\nAAAA", &face, Alignment::End);
    close(center.glyphs[0].origin[0] * 2.0, end.glyphs[0].origin[0]);
    close(
        end.glyphs[0].origin[0],
        end.advance_width - end.lines[0].advance,
    );
    assert!(
        layout(
            "x\r",
            &face,
            &mut ShapeContext::new(),
            &mut Raster::default(),
            18.0,
            Alignment::Start
        )
        .is_err()
    );
}

#[test]
fn mask_placement_and_logical_quads_match_the_expected_direction() {
    let face = fixture();
    let l = make("jA \u{10ffff}", &face, Alignment::Start);
    let mut raster = Raster::default();
    for ppem in [12, 18, 24, 40, 128] {
        for g in &l.glyphs {
            let mask = raster.mask(face.font(), g.shaped.id, ppem, false).unwrap();
            if g.shaped.id == 3 {
                assert!(mask.is_none());
                continue;
            }
            let (p, bytes) = mask.unwrap();
            assert_eq!(p.width as usize * p.height as usize, bytes.len());
            assert!(bytes.iter().any(|&value| value > 0));
            let resolved = quad(g.origin, l.size_em, ppem, p);
            close(
                (g.origin[1] - resolved[1]) * ppem as f32 / l.size_em,
                p.top as f32,
            );
            if g.shaped.id == 77 {
                assert!(p.left < 0);
            }
        }
    }
}

#[test]
fn projected_size_rejects_invalid_scales_and_has_bounded_buckets() {
    for (scale, expected) in [
        (1.0, 18),
        (1.25, 24),
        (1.5, 28),
        (2.0, 40),
        (3.25, 64),
        (16.0, 128),
    ] {
        assert_eq!(bucket(18.0, scale), Ok(expected));
    }
    for invalid in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
        assert!(bucket(18.0, invalid).is_err());
    }
    assert!(bucket(-18.0, -1.0).is_err());
}
