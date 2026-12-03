use super::*;
use crate::text::tests::{FONT, STYLE, catalog, table};

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.002, "{actual} vs {expected}");
}

#[test]
fn reference_metrics_for_norwegian_english_and_spaces() {
    let (mut fonts, font) = catalog();
    for (text, width) in [
        ("V\u{e6}r s\u{e5} god!", 99.378),
        ("Kj\u{f8}p", 37.746),
        ("   ", 14.04),
    ] {
        let layout = fonts.layout(font, text, STYLE).unwrap();
        let metrics = layout.metrics();
        near(metrics.size()[0], width);
        near(metrics.size()[1], 24.516);
        near(metrics.first_baseline().unwrap(), 19.242);
        assert_eq!(metrics.line_count(), 1);
        assert_eq!(metrics.missing_glyphs(), 0);
        assert_eq!(metrics.unavailable_outlines(), 0);
        assert_eq!(metrics.ink_bounds().is_none(), text.trim().is_empty());
    }
    let left = fonts.layout(font, "j", STYLE).unwrap();
    let spaced = fonts.layout(font, "j  ", STYLE).unwrap();
    assert!(left.metrics().ink_bounds().unwrap()[0] < 0.0);
    assert_eq!(left.metrics().ink_bounds(), spaced.metrics().ink_bounds());
    near(spaced.metrics().size()[0], left.metrics().size()[0] + 9.36);
    assert!(matches!(spaced.0.glyphs[1].ink, GlyphInk::Whitespace));
}

#[test]
fn ligatures_kerning_and_utf8_clusters_are_stable() {
    let (mut fonts, font) = catalog();
    let mut layout = |text| fonts.layout(font, text, STYLE).unwrap();
    let a = layout("A");
    let v = layout("V");
    let av = layout("AV");
    near(a.metrics().size()[0] + v.metrics().size()[0], 22.302);
    near(av.metrics().size()[0], 21.582);
    let ffi = layout("ffi");
    assert_eq!(ffi.0.glyphs.len(), 1);
    assert_eq!(ffi.0.glyphs[0].source, 0..3);
    let combined = layout("e\u{301}");
    let composed = layout("\u{e9}");
    assert_eq!(combined.0.glyphs[0].id, composed.0.glyphs[0].id);
    assert_eq!(combined.0.glyphs[0].source, 0..3);
    assert_eq!(combined.metrics(), composed.metrics());
    let attached = layout("x\u{30a}");
    assert_eq!(attached.0.glyphs.len(), 2);
    assert_eq!(attached.0.glyphs[1].advance, 0.0);
    near(attached.0.glyphs[1].origin[0], 9.522 - 4.824);
    near(attached.metrics().size()[0], 9.522);
    let text = "AV \u{c6}\u{d8}\u{c5}\r\nffi\tx\u{30a} \u{ab}\u{e6}\u{f8}\u{e5}\u{bb}";
    let first = layout(text);
    let second = layout(text);
    assert_eq!(first.text(), text);
    assert_eq!(first.metrics(), second.metrics());
    for (a, b) in first.0.glyphs.iter().zip(&second.0.glyphs) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.origin, b.origin);
        assert_eq!(a.source, b.source);
        assert!(!text.get(a.source.clone()).unwrap().is_empty());
    }
    assert!(Arc::ptr_eq(&first.0, &first.clone().0));
}

#[test]
fn missing_glyph_retains_font_fallback_or_a_generated_box_descriptor() {
    let (mut fonts, font) = catalog();
    let layout = fonts.layout(font, "\u{ff21}", STYLE).unwrap();
    let glyph = &layout.0.glyphs[0];
    assert_eq!(glyph.id, 0);
    assert!(matches!(glyph.ink, GlyphInk::MissingOutline(_)));
    assert!(glyph.advance > 0.0);
    assert_eq!(layout.metrics().missing_glyphs(), 1);
    assert_eq!(layout.metrics().unavailable_outlines(), 0);

    let mut data = FONT.to_vec();
    let (_, loca) = table(FONT, b"loca");
    let (_, head) = table(FONT, b"head");
    let stride = if &data[head + 50..head + 52] == b"\0\x01" {
        4
    } else {
        2
    };
    data.copy_within(loca..loca + stride, loca + stride);
    let no_notdef = fonts.register(Arc::from(data), 0).unwrap();
    let fallback = fonts.layout(no_notdef, "\u{ff21}", STYLE).unwrap();
    assert!(matches!(fallback.0.glyphs[0].ink, GlyphInk::MissingBox(_)));
    near(fallback.metrics().size()[0], 10.8);
    assert_eq!(fallback.metrics().missing_glyphs(), 1);
    assert_eq!(fallback.metrics().unavailable_outlines(), 0);
}

#[test]
fn corrupt_outline_has_an_explicit_outcome() {
    let (mut fonts, font) = catalog();
    let original = fonts.layout(font, "A", STYLE).unwrap();
    let glyph = usize::from(original.0.glyphs[0].id);
    let (_, loca) = table(FONT, b"loca");
    let (_, glyf) = table(FONT, b"glyf");
    let (_, head) = table(FONT, b"head");
    let mut data = FONT.to_vec();
    let read_u16 = |at| u16::from_be_bytes(FONT[at..at + 2].try_into().unwrap());
    let offset = |index| {
        if read_u16(head + 50) == 1 {
            let at = loca + index * 4;
            u32::from_be_bytes(FONT[at..at + 4].try_into().unwrap()) as usize
        } else {
            usize::from(read_u16(loca + index * 2)) * 2
        }
    };
    let start = glyf + offset(glyph);
    data[start..start + 2].copy_from_slice(&i16::MAX.to_be_bytes());
    let damaged = fonts.register(Arc::from(data.as_slice()), 0).unwrap();
    let layout = fonts.layout(damaged, "A", STYLE).unwrap();
    assert!(matches!(
        layout.0.glyphs[0].ink,
        GlyphInk::UnavailableBox(_)
    ));
    assert_eq!(layout.metrics().unavailable_outlines(), 1);
    assert_eq!(layout.metrics().missing_glyphs(), 0);
    assert_eq!(layout.metrics().size(), original.metrics().size());

    data[start..start + 2].fill(0);
    let empty = fonts.register(Arc::from(data), 0).unwrap();
    let layout = fonts.layout(empty, "A", STYLE).unwrap();
    assert!(matches!(layout.0.glyphs[0].ink, GlyphInk::EmptyOutline));
    assert_eq!(layout.metrics().ink_bounds(), None);
}

#[test]
fn unsupported_scripts_marks_and_controls_preserve_original_offsets() {
    let (mut fonts, font) = catalog();
    for ch in [
        '\u{627}',
        '\u{5d0}',
        '\u{915}',
        '\u{4e2d}',
        '\u{1f600}',
        '\u{200d}',
        '\u{034f}',
        '\u{20dd}',
        '\u{85}',
        '\u{a0}',
        '\u{7f}',
        '\u{0}',
        '\r',
    ] {
        let input = format!("\u{c6}\r\nx\tA{ch}");
        assert_eq!(
            fonts.layout(font, &input, STYLE).unwrap_err(),
            LayoutError::UnsupportedCharacter {
                byte: 7,
                character: ch
            }
        );
    }
    for text in [
        "\u{301}a",
        "1\u{301}",
        "a \u{301}",
        "a\t\u{301}",
        "a\n\u{301}",
    ] {
        assert!(matches!(
            fonts.layout(font, text, STYLE),
            Err(LayoutError::UnsupportedCharacter {
                character: '\u{301}',
                ..
            })
        ));
    }
    assert!(matches!(
        fonts.layout(font, "A\u{1f469}\u{200d}\u{1f4bb}", STYLE),
        Err(LayoutError::UnsupportedCharacter {
            byte: 1,
            character: '\u{1f469}'
        })
    ));
}

#[test]
fn empty_multiline_and_tabs_follow_logical_placement() {
    let (mut fonts, font) = catalog();
    let mut layout = |text| fonts.layout(font, text, STYLE).unwrap();
    let empty = layout("");
    assert_eq!(empty.metrics(), TextMetrics::default());
    assert_eq!(
        empty.anchor_at_baseline([0.0, 0.0]),
        Err(PlacementError::NoBaseline)
    );
    assert!(empty.0.glyphs.is_empty());
    let lf = layout("AV\n\nKj\u{f8}p\n");
    let crlf = layout("AV\r\n\r\nKj\u{f8}p\r\n");
    assert_eq!(lf.metrics(), crlf.metrics());
    assert_eq!(lf.metrics().line_count(), 4);
    assert!(lf.0.lines[1].glyphs.is_empty());
    assert!(lf.0.lines[3].glyphs.is_empty());
    near(lf.metrics().size()[1], 4.0 * 24.516);
    near(crlf.0.lines[2].baseline, 19.242 + 2.0 * 24.516);
    let v = layout("V").metrics().size()[0];
    let tabbed = layout("A\tV");
    near(tabbed.0.glyphs[1].origin[0], 18.72);
    near(tabbed.metrics().size()[0], 18.72 + v);
    near(layout("    \t").metrics().size()[0], 37.44);
    near(layout("\t\t").metrics().size()[0], 37.44);
}

#[test]
fn line_and_rectangle_alignment_do_not_change_advances() {
    let (mut fonts, font) = catalog();
    let mut measure = |alignment| {
        fonts
            .layout(
                font,
                "A\nAAAA",
                TextStyle {
                    line_align: alignment,
                    ..STYLE
                },
            )
            .unwrap()
    };
    let start = measure(HorizontalAlign::Start);
    let center = measure(HorizontalAlign::Center);
    let end = measure(HorizontalAlign::End);
    let [width, height] = start.metrics().size();
    let offset = width - start.0.lines[0].advance as f32;
    near(start.0.glyphs[0].origin[0], 0.0);
    near(center.0.glyphs[0].origin[0], offset / 2.0);
    near(end.0.glyphs[0].origin[0], offset);
    assert_eq!(start.metrics().size(), end.metrics().size());
    let middle = start
        .anchor_in(
            [20.0, 16.0, 10.0, 20.0],
            HorizontalAlign::Center,
            VerticalAlign::Middle,
        )
        .unwrap();
    near(middle[0], 20.0 + (10.0 - width) / 2.0);
    near(middle[1], 16.0 + (20.0 - height) / 2.0);
    let bottom = start
        .anchor_in(
            [20.0, 16.0, 10.0, 20.0],
            HorizontalAlign::End,
            VerticalAlign::Bottom,
        )
        .unwrap();
    near(bottom[0], 30.0 - width);
    near(bottom[1], 36.0 - height);
    assert_eq!(
        start
            .anchor_in(
                [20.0, 16.0, 0.0, 0.0],
                HorizontalAlign::Start,
                VerticalAlign::Top
            )
            .unwrap(),
        [20.0, 16.0]
    );
    near(
        start.anchor_at_baseline([5.0, 30.0]).unwrap()[1],
        30.0 - 19.242,
    );
    assert_eq!(
        start.anchor_at_baseline([0.0, f32::NAN]),
        Err(PlacementError::InvalidAnchor)
    );
    for rect in [[0.0, 0.0, -1.0, 0.0], [f32::INFINITY, 0.0, 1.0, 1.0]] {
        assert_eq!(
            start.anchor_in(rect, HorizontalAlign::Start, VerticalAlign::Top),
            Err(PlacementError::InvalidRectangle)
        );
    }
    assert_eq!(
        start.anchor_in(
            [f32::MAX, 0.0, f32::MAX, 1.0],
            HorizontalAlign::End,
            VerticalAlign::Top
        ),
        Err(PlacementError::Unrepresentable)
    );
}

#[test]
fn limits_check_source_bytes_lines_and_shaped_glyphs_separately() {
    let (mut fonts, font) = catalog();
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, 256.01] {
        assert_eq!(
            fonts
                .layout(font, "A", TextStyle { size, ..STYLE })
                .unwrap_err(),
            LayoutError::InvalidSize
        );
    }
    for size in [1.0, 256.0] {
        assert!(fonts.layout(font, "A", TextStyle { size, ..STYLE }).is_ok());
    }
    let mut layout = |text: &str| fonts.layout(font, text, STYLE);
    assert_eq!(
        layout(&"\t".repeat(MAX_INPUT))
            .unwrap()
            .metrics()
            .glyph_count(),
        0
    );
    assert_eq!(
        layout(&"\t".repeat(MAX_INPUT + 1)).unwrap_err(),
        LayoutError::InputLimit
    );
    assert_eq!(
        layout(&"\n".repeat(MAX_LINES - 1))
            .unwrap()
            .metrics()
            .line_count(),
        MAX_LINES
    );
    assert_eq!(
        layout(&"\n".repeat(MAX_LINES)).unwrap_err(),
        LayoutError::LineLimit
    );
    assert_eq!(
        layout(&"ffi".repeat(MAX_GLYPHS))
            .unwrap()
            .metrics()
            .glyph_count(),
        MAX_GLYPHS
    );
    assert_eq!(
        layout(&format!("{}\tB", "ffi".repeat(MAX_GLYPHS))).unwrap_err(),
        LayoutError::GlyphLimit
    );
    assert_eq!(
        layout(&"A".repeat(MAX_GLYPHS + 1)).unwrap_err(),
        LayoutError::GlyphLimit
    );
    assert!(layout("Kj\u{f8}p").is_ok());
}
