use super::*;
use std::path::Path;

pub(crate) const FONT: &[u8] =
    include_bytes!("../../../../sandbox/assets/fonts/noto-sans-regular.ttf");
pub(crate) const STYLE: TextStyle = TextStyle {
    size: 18.0,
    line_align: HorizontalAlign::Start,
};

pub(crate) fn catalog() -> (Fonts, FontHandle) {
    let mut fonts = Fonts::new();
    let font = fonts.register(Arc::from(FONT), 0).unwrap();
    (fonts, font)
}

pub(crate) fn table(bytes: &[u8], tag: &[u8; 4]) -> (usize, usize) {
    let count = usize::from(u16::from_be_bytes(bytes[4..6].try_into().unwrap()));
    let entry = (0..count)
        .map(|index| 12 + index * 16)
        .find(|&index| &bytes[index..index + 4] == tag)
        .unwrap();
    let offset = u32::from_be_bytes(bytes[entry + 8..entry + 12].try_into().unwrap()) as usize;
    (entry, offset)
}

#[test]
fn identity_deduplication_and_catalog_ownership() {
    let mut fonts = Fonts::new();
    let bytes: Arc<[u8]> = Arc::from(FONT);
    let first = fonts.register(Arc::clone(&bytes), 0).unwrap();
    let first_key = Arc::clone(&fonts.entries[0].face);
    let layout = fonts.layout(first, "AV", STYLE).unwrap();
    assert_eq!(fonts.register(Arc::clone(&bytes), 0).unwrap(), first);
    assert_eq!(fonts.bytes, FONT.len());
    let second = fonts.register(Arc::from(FONT), 0).unwrap();
    assert_ne!(first, second);
    assert_eq!(fonts.bytes, 2 * FONT.len());
    assert!(fonts.entries[0].face.same_cache_identity(&first_key));
    assert!(
        !fonts.entries[0]
            .face
            .same_cache_identity(&fonts.entries[1].face)
    );
    assert!(matches!(
        fonts.register(bytes, 1),
        Err(FontError::InvalidFaceIndex { index: 1 })
    ));
    let (mut other, other_font) = catalog();
    assert_ne!(first, other_font);
    assert_eq!(
        other.layout(first, "AV", STYLE).unwrap_err(),
        LayoutError::ForeignFont
    );
    drop(fonts);
    assert_eq!(layout.text(), "AV");
    assert_eq!(layout.metrics().glyph_count(), 2);
    assert_eq!(Arc::strong_count(&first_key), 2);
}

#[test]
fn canonical_asset_load_and_failed_asset_leave_catalog_consistent() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sandbox/assets");
    let root = AssetRoot::open(&path).unwrap();
    let alias = AssetRoot::open(path.join(".")).unwrap();
    let name = AssetPath::new("fonts/noto-sans-regular.ttf").unwrap();
    let mut fonts = Fonts::new();
    let face = fonts.load(&root, name, 0).unwrap();
    assert_eq!(fonts.load(&alias, name, 0).unwrap(), face);
    assert!(matches!(
        fonts.load(&root, AssetPath::new("missing.ttf").unwrap(), 0),
        Err(FontError::Asset(_))
    ));
    assert!(matches!(
        fonts.load(&root, name, 1),
        Err(FontError::InvalidFaceIndex { index: 1 })
    ));
    assert_eq!(fonts.bytes, FONT.len());
}

#[cfg(feature = "builtin-font")]
#[test]
fn builtin_font_loads_deduplicates_and_layouts_without_filesystem() {
    let (mut fonts, font) = Fonts::with_builtin().expect("builtin font should load");
    // Repeated calls on the same catalog return the same handle and do not double-count bytes.
    assert_eq!(fonts.load_builtin().expect("deduplicated builtin"), font);
    assert_eq!(fonts.bytes, BUILTIN_FONT_BYTES.len());

    let layout = fonts
        .layout(
            font,
            "PLAY 0123",
            TextStyle {
                size: 20.0,
                line_align: HorizontalAlign::Center,
            },
        )
        .expect("builtin font layout should succeed");
    assert_eq!(layout.text(), "PLAY 0123");
    assert_eq!(layout.metrics().glyph_count(), 9);
    assert_eq!(layout.metrics().missing_glyphs(), 0);
    assert!(layout.metrics().size()[0] > 0.0);
    assert!(layout.metrics().size()[1] > 0.0);
}

#[test]
fn failed_registrations_leave_limits_and_slots_unchanged() {
    let mut fonts = Fonts::new();
    assert!(matches!(
        fonts.register(Arc::from([]), 0),
        Err(FontError::InvalidFont(_))
    ));
    assert!(fonts.id.is_none());
    assert_eq!(fonts.bytes, 0);
    assert!(matches!(
        fonts.register(vec![0; MAX_FONT_BYTES + 1].into(), 0),
        Err(FontError::FileLimit)
    ));
    let first = fonts.register(Arc::from(FONT), 0).unwrap();
    assert_eq!(first.slot, 0);
    for index in 1..MAX_FONT_FACES {
        let handle = fonts.register(Arc::from(FONT), 0).unwrap();
        assert_eq!(usize::from(handle.slot), index);
    }
    let admitted = Arc::clone(&fonts.entries[0].face.bytes);
    assert_eq!(fonts.register(admitted, 0).unwrap(), first);
    assert!(matches!(
        fonts.register(Arc::from(FONT), 0),
        Err(FontError::FaceLimit)
    ));
    assert_eq!(fonts.bytes, MAX_FONT_FACES * FONT.len());
}

#[test]
fn file_reads_and_registration_enforce_tighter_byte_budget() {
    let dir = std::env::temp_dir().join(format!("gamorama-text-bounds-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("size.ttf");
    let mut fonts = Fonts::new();
    {
        let large = std::fs::File::create(&file).unwrap();
        large.set_len(MAX_FONT_BYTES as u64 + 1).unwrap();
    }
    let root = AssetRoot::open(&dir).unwrap();
    let path = AssetPath::new("size.ttf").unwrap();
    let file_result = fonts.load(&root, path, 0);
    let mut valid = FONT.to_vec();
    valid.resize(MAX_FONT_BYTES, 0);
    for _ in 0..(MAX_CATALOG_BYTES / MAX_FONT_BYTES) {
        fonts.register(Arc::from(valid.as_slice()), 0).unwrap();
    }
    let aggregate_result = fonts.load(&root, path, 0);
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert!(matches!(file_result, Err(FontError::FileLimit)));
    assert!(matches!(aggregate_result, Err(FontError::ByteLimit)));
    assert!(matches!(
        fonts.register(Arc::from(FONT), 0),
        Err(FontError::ByteLimit)
    ));
    assert_eq!(fonts.bytes, MAX_CATALOG_BYTES);
    assert_eq!(fonts.entries.len(), 4);
}

#[test]
fn invalid_table_directory_and_required_outline_tables() {
    let invalid = |font: &[u8]| {
        assert!(matches!(
            Face::new(Arc::from(font), 0),
            Err(FontError::InvalidFont(_))
        ));
    };
    invalid(&FONT[..6]);
    invalid(&FONT[..22]);
    invalid(&FONT[..FONT.len() / 2]);
    let (glyf_entry, _) = table(FONT, b"glyf");
    let mut data = FONT.to_vec();
    data[glyf_entry..glyf_entry + 4].copy_from_slice(b"xxxx");
    invalid(&data);
    let (head_entry, head) = table(FONT, b"head");
    for bytes in [4u32.to_be_bytes(), u32::MAX.to_be_bytes()] {
        let mut data = FONT.to_vec();
        data[head_entry + 8..head_entry + 12].copy_from_slice(&bytes);
        invalid(&data);
    }
    let mut data = FONT.to_vec();
    data[head_entry + 12..head_entry + 16].copy_from_slice(&53u32.to_be_bytes());
    invalid(&data);
    let mut data = FONT.to_vec();
    data[head + 18..head + 20].fill(0);
    invalid(&data);
    let (_, loca) = table(FONT, b"loca");
    data.copy_from_slice(FONT);
    data[loca..loca + 4].fill(255);
    invalid(&data);
}

#[test]
fn malformed_cmap_length_and_glyph_range_are_rejected_before_shaping() {
    let (_, cmap) = table(FONT, b"cmap");
    let records = usize::from(u16::from_be_bytes(
        FONT[cmap + 2..cmap + 4].try_into().unwrap(),
    ));
    let find = |format: u16| {
        (0..records)
            .map(|i| {
                let at = cmap + 8 + 8 * i;
                cmap + u32::from_be_bytes(FONT[at..at + 4].try_into().unwrap()) as usize
            })
            .find(|&at| FONT[at..at + 2] == format.to_be_bytes())
            .unwrap()
    };
    let bmp = find(4);
    let full = find(12);
    for (start, bad) in [
        (bmp + 2, &[0, 8][..]),
        (full + 4, &[0, 0, 0, 16][..]),
        (full + 24, &[255; 4][..]),
    ] {
        let mut data = FONT.to_vec();
        data[start..start + bad.len()].copy_from_slice(bad);
        assert!(matches!(
            Face::new(Arc::from(data), 0),
            Err(FontError::InvalidFont(_))
        ));
    }
}

#[test]
fn selected_typographic_metrics_and_hhea_fallback_are_checked() {
    let (_, os2) = table(FONT, b"OS/2");
    let (_, hhea) = table(FONT, b"hhea");
    let mut data = FONT.to_vec();
    data[os2 + 63] |= 0x80;
    data[os2 + 68..os2 + 70].fill(0);
    assert!(matches!(
        Face::new(Arc::from(data.as_slice()), 0),
        Err(FontError::InvalidFont(_))
    ));
    data.copy_from_slice(FONT);
    data[os2 + 63] |= 0x80;
    data[os2 + 70..os2 + 72].copy_from_slice(&i16::MIN.to_be_bytes());
    assert!(matches!(
        Face::new(Arc::from(data.as_slice()), 0),
        Err(FontError::InvalidFont(_))
    ));
    data[os2 + 63] &= 0x7f;
    assert!(Face::new(Arc::from(data.as_slice()), 0).is_ok());
    data[hhea + 6..hhea + 8].copy_from_slice(&1i16.to_be_bytes());
    assert!(matches!(
        Face::new(Arc::from(data), 0),
        Err(FontError::InvalidFont(_))
    ));
}

#[test]
fn unsupported_font_capabilities_are_typed() {
    for header in [b"OTTO", b"ttcf", b"wOFF", b"wOF2"] {
        let mut data = [0; 12];
        data[..4].copy_from_slice(header);
        assert!(matches!(
            Face::new(Arc::from(data), 0),
            Err(FontError::UnsupportedFormat)
        ));
    }
    let (entry, _) = table(FONT, b"glyf");
    let mut data = FONT.to_vec();
    data[entry..entry + 4].copy_from_slice(b"fvar");
    assert!(matches!(
        Face::new(Arc::from(data), 0),
        Err(FontError::UnsupportedFormat)
    ));
}

#[test]
#[ignore = "focused optimized production CPU measurement"]
fn performance() {
    use std::hint::black_box;
    use std::time::Instant;

    let (mut fonts, font) = catalog();
    let hud = "Score: 12345";
    let retained = fonts.layout(font, hud, STYLE).unwrap();
    let face = Arc::clone(&fonts.entries[0].face);
    let scale = STYLE.size / f32::from(face.units_per_em);
    let mut contexts = Contexts::default();
    let mut shaped = Vec::new();
    let mut changing = String::with_capacity(32);
    let batches = 5;
    let iterations = 10_000;
    for index in 0..512 {
        black_box(fonts.layout(font, hud, STYLE).unwrap());
        contexts
            .shape(&face, hud, STYLE.size, 4096, &mut shaped)
            .unwrap();
        for glyph in &shaped {
            if &hud[glyph.source.clone()] != " " {
                black_box(contexts.glyph_ink(&face, glyph.id, scale));
            }
        }
        changing.clear();
        fmt::write(&mut changing, format_args!("Kj\u{f8}p: {:04} kr", index)).unwrap();
        black_box(fonts.layout(font, &changing, STYLE).unwrap());
    }
    println!("workload,batch,iterations,elapsed_ns,mean_ns");
    for batch in 1..=batches {
        let start = Instant::now();
        for _ in 0..iterations {
            black_box(fonts.layout(font, black_box(hud), STYLE).unwrap());
        }
        let fixed = start.elapsed();
        let start = Instant::now();
        for index in 0..iterations {
            changing.clear();
            fmt::write(&mut changing, format_args!("Kj\u{f8}p: {:04} kr", index)).unwrap();
            black_box(fonts.layout(font, black_box(&changing), STYLE).unwrap());
        }
        let changing_time = start.elapsed();
        let start = Instant::now();
        for _ in 0..iterations {
            contexts
                .shape(&face, black_box(hud), STYLE.size, 4096, &mut shaped)
                .unwrap();
            black_box(&shaped);
        }
        let shaping = start.elapsed();
        let start = Instant::now();
        for _ in 0..iterations {
            for glyph in black_box(&shaped) {
                if &hud[glyph.source.clone()] != " " {
                    black_box(contexts.glyph_ink(&face, glyph.id, scale));
                }
            }
        }
        let outline_ink = start.elapsed();
        let clone_iterations = iterations * 20;
        let start = Instant::now();
        for _ in 0..clone_iterations {
            black_box(black_box(&retained).clone());
        }
        let clone = start.elapsed();
        for (name, elapsed, count) in [
            ("repeated-hud", fixed, iterations),
            (
                "changing-currency-including-format",
                changing_time,
                iterations,
            ),
            ("hud-shape-and-collect-only", shaping, iterations),
            ("hud-outline-ink-only", outline_ink, iterations),
            ("clone-and-drop", clone, clone_iterations),
        ] {
            println!(
                "{name},{batch},{count},{},{:.2}",
                elapsed.as_nanos(),
                elapsed.as_nanos() as f64 / f64::from(count)
            );
        }
    }
}
