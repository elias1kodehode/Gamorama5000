#![forbid(unsafe_code)]

mod atlas;
mod face;
mod image;
mod layout;
#[cfg(test)]
mod tests;

use std::env;
use std::fs::{self, File};
use std::hint::black_box;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use swash::FontRef;
use swash::shape::ShapeContext;

use face::{Face, Raster, read_bounded, shape};
use image::Canvas;
use layout::{Alignment, bucket, layout, quad};

const CASES: &[(&str, &str)] = &[
    ("name", "Gamorama5000"),
    ("timer", "Survival time: 02:34"),
    ("coins", "Coins: 123"),
    ("greeting", "Vær så god!"),
    ("shop", "Kjøp"),
    ("norwegian", "æ ø å Æ Ø Å"),
    ("AV", "AV"),
    ("To", "To"),
    ("ffi", "ffi"),
    ("ring_composed", "å"),
    ("ring_decomposed", "a\u{030a}"),
    ("acute_composed", "é"),
    ("acute_decomposed", "e\u{0301}"),
    ("positioned_ring", "x\u{030a}"),
    ("punctuation", "  .,!?:-  "),
    ("missing", "\u{10ffff}"),
];

fn table(out: &Path, name: &str) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::new(File::create(out.join(name))?))
}

fn evidence(face: &Face, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let backend = face.font();
    let mut shaper = ShapeContext::new();
    let mut raster = Raster::default();
    let mut metrics = table(out, "metrics.tsv")?;
    writeln!(
        metrics,
        "units_per_em\tascent\tdescent\tline_gap\tglyph_count\tface_offset\tstable_key\tsame_bytes"
    )?;
    let next = face.font();
    writeln!(
        metrics,
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        face.metrics.units_per_em,
        face.metrics.ascent,
        face.metrics.descent,
        face.metrics.leading,
        face.metrics.glyph_count,
        backend.offset,
        backend.key == next.key,
        std::ptr::eq(backend.data, next.data)
    )?;
    let mut nominal = table(out, "nominal.tsv")?;
    writeln!(
        nominal,
        "scalar\tid\tadvance_units\tlsb_units\toutline_18_y_down"
    )?;
    for ch in "AVToffi jéåæøÆØÅ\u{10ffff}".chars() {
        let (id, advance, lsb) = face.nominal(ch);
        writeln!(
            nominal,
            "U+{:04X}\t{id}\t{advance}\t{lsb}\t{:?}",
            u32::from(ch),
            raster.bounds(face, id, 18.0).map_err(io::Error::other)?
        )?;
    }
    let mut cases = table(out, "shape-cases.tsv")?;
    let mut glyphs = table(out, "shaped-glyphs.tsv")?;
    writeln!(cases, "case\tprofile\ttext\tutf8\tglyphs\tadvance\tmissing")?;
    writeln!(
        glyphs,
        "case\tprofile\tid\tstart_byte\tend_byte\tcomponents\toffset_x\toffset_y_down\tadvance\tattached_mark"
    )?;
    for &(name, text) in CASES {
        let full: &[(&str, u16)] = &[];
        let no_kern = &[("kern", 0)];
        let no_liga = &[("liga", 0), ("clig", 0)];
        let extra = match name {
            "AV" | "To" => Some(("no_kern", no_kern.as_slice())),
            "ffi" => Some(("no_liga", no_liga.as_slice())),
            _ => None,
        };
        for (mode, features) in std::iter::once(("default", full)).chain(extra) {
            let shape = shape(&mut shaper, backend, text, 18.0, features);
            let advance = shape.iter().map(|g| g.advance).sum::<f32>();
            let missing = shape.iter().filter(|g| g.id == 0).count();
            writeln!(
                cases,
                "{name}\t{mode}\t{text:?}\t{:02x?}\t{}\t{advance:.6}\t{missing}",
                text.as_bytes(),
                shape.len()
            )?;
            for g in shape {
                writeln!(
                    glyphs,
                    "{name}\t{mode}\t{}\t{}\t{}\t{:?}\t{:.6}\t{:.6}\t{:.6}\t{}",
                    g.id,
                    g.source.start,
                    g.source.end,
                    g.components,
                    g.offset[0],
                    g.offset[1],
                    g.advance,
                    g.attached_mark
                )?;
            }
        }
    }

    let mut layouts = table(out, "layouts.tsv")?;
    writeln!(
        layouts,
        "case\ttext\talignment\twidth\theight\tbaselines\tline_advances\tink\tfirst_x\tmissing_box_count"
    )?;
    for (label, text, alignment) in [
        ("empty", "", Alignment::Start),
        ("spaces", "   ", Alignment::Start),
        ("padded", "  AV  ", Alignment::Start),
        ("overhang", "j", Alignment::Start),
        ("tab", "A\tV", Alignment::Start),
        ("lf", "AV\nTo\n", Alignment::Start),
        ("crlf", "AV\r\nTo\r\n", Alignment::Start),
        ("center", "A\nAAAA", Alignment::Center),
        ("end", "A\nAAAA", Alignment::End),
        ("missing", "\u{10ffff}", Alignment::Start),
        ("mark", "x\u{030a}", Alignment::Start),
    ] {
        let l = layout(text, face, &mut shaper, &mut raster, 18.0, alignment)
            .map_err(io::Error::other)?;
        writeln!(
            layouts,
            "{label}\t{text:?}\t{alignment:?}\t{:.6}\t{:.6}\t{:?}\t{:?}\t{:?}\t{:?}\t{}",
            l.advance_width,
            l.height,
            l.lines.iter().map(|line| line.baseline).collect::<Vec<_>>(),
            l.lines.iter().map(|line| line.advance).collect::<Vec<_>>(),
            l.ink,
            l.glyphs.first().map(|g| g.origin[0]),
            l.glyphs.iter().filter(|g| g.synthetic_missing).count()
        )?;
    }
    let mut masks = table(out, "masks.tsv")?;
    writeln!(
        masks,
        "scalar\tppem\tid\tleft\ttop\twidth\theight\tbytes\tcovered_px\tpartial_px\tstatus"
    )?;
    for ppem in [8, 12, 18, 24, 40, 128] {
        for ch in "AjVéåæøÆØÅ \u{030a}\u{10ffff}".chars() {
            let id = face.nominal(ch).0;
            if let Some((p, mask)) = raster
                .mask(backend, id, ppem, false)
                .map_err(io::Error::other)?
            {
                writeln!(
                    masks,
                    "U+{:04X}\t{ppem}\t{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\tmask",
                    u32::from(ch),
                    p.left,
                    p.top,
                    p.width,
                    p.height,
                    mask.len(),
                    mask.iter().filter(|&&pixel| pixel != 0).count(),
                    mask.iter()
                        .filter(|&&pixel| pixel != 0 && pixel != 255)
                        .count()
                )?;
            } else {
                writeln!(
                    masks,
                    "U+{:04X}\t{ppem}\t{id}\t0\t0\t0\t0\t0\t0\t0\tempty",
                    u32::from(ch)
                )?;
            }
        }
    }
    let held = layout(
        "Vær så god! j",
        face,
        &mut shaper,
        &mut raster,
        18.0,
        Alignment::Start,
    )
    .map_err(io::Error::other)?;
    let mut scales = table(out, "resolution.tsv")?;
    writeln!(
        scales,
        "scenario\tscale\tppem\tid\tadvance_width\theight\tbaseline\tlogical_quad"
    )?;
    for (name, scale) in [
        ("dpi100", 1.0),
        ("dpi125", 1.25),
        ("dpi150", 1.5),
        ("dpi200", 2.0),
        ("world0.75", 0.75),
        ("world1.4", 1.4),
        ("world3.25", 3.25),
        ("world16", 16.0),
    ] {
        let ppem = bucket(f64::from(held.size_em), scale).map_err(io::Error::other)?;
        for g in &held.glyphs {
            if let Some((p, _)) = raster
                .mask(backend, g.shaped.id, ppem, false)
                .map_err(io::Error::other)?
            {
                writeln!(
                    scales,
                    "{name}\t{scale}\t{ppem}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:?}",
                    g.shaped.id,
                    held.advance_width,
                    held.height,
                    held.lines[0].baseline,
                    quad(g.origin, held.size_em, ppem, p)
                )?;
            }
        }
    }
    atlas::report(&mut table(out, "atlas.csv")?, face)?;
    images(out, face, &mut shaper, &mut raster)?;
    Ok(())
}

fn images(
    out: &Path,
    face: &Face,
    shaper: &mut ShapeContext,
    raster: &mut Raster,
) -> io::Result<()> {
    let mut canvas = Canvas::new(1220, 410);
    let sample = layout(
        "Vær så god! — Kjøp 02:34",
        face,
        shaper,
        raster,
        18.0,
        Alignment::Start,
    )
    .map_err(io::Error::other)?;
    for (ppem, zoom, y) in [(12, 3, 53), (18, 3, 133), (24, 3, 229), (40, 2, 353)] {
        let label = layout(
            &format!("{ppem} ppem  /  {zoom}x view"),
            face,
            shaper,
            raster,
            16.0,
            Alignment::Start,
        )
        .map_err(io::Error::other)?;
        canvas.text(&label, face, raster, 16, [25, y - 20], 1)?;
        canvas.baseline(180, 1155, y);
        canvas.text(&sample, face, raster, ppem, [180, y], zoom)?;
    }
    canvas.write(&out.join("raster-sizes.ppm"))?;

    let mut canvas = Canvas::new(990, 438);
    for (i, (label, sample)) in [
        ("Precomposed", "å   é"),
        ("Decomposed", "a\u{030A}   e\u{0301}"),
        ("Positioned ring", "x\u{030A}   j   ffi"),
        ("Norwegian", "æ ø å Æ Ø Å"),
        ("Absent scalar", "\u{10ffff}"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 70 + i as i32 * 83;
        let caption = layout(label, face, shaper, raster, 16.0, Alignment::Start)
            .map_err(io::Error::other)?;
        let text = layout(sample, face, shaper, raster, 18.0, Alignment::Start)
            .map_err(io::Error::other)?;
        canvas.text(&caption, face, raster, 16, [25, y - 20], 1)?;
        canvas.baseline(183, 950, y);
        canvas.text(&text, face, raster, 24, [183, y], 2)?;
    }
    canvas.write(&out.join("marks-and-baselines.ppm"))
}

fn timings(bytes: Arc<[u8]>, face: &Face, out: &Path) -> io::Result<()> {
    let mut out = BufWriter::new(File::create(out)?);
    writeln!(
        out,
        "stage,repeat,iterations,warmup,total_ns,ns_per_iteration"
    )?;
    let texts = [
        "Gamorama5000",
        "Survival time: 02:34",
        "Coins: 123",
        "Vær så god!",
        "Kjøp",
        "Coins: 888",
        "Coins: 999",
        "Survival time: 02:59",
    ];
    let ids = "Gamorama5000Kjøp"
        .chars()
        .map(|ch| face.nominal(ch).0)
        .collect::<Vec<_>>();
    let mut shaper = ShapeContext::new();
    let mut raster = Raster::default();
    let flight = [
        ("validate_face", 10000),
        ("shape_fresh", 5000),
        ("shape_reused", 5000),
        ("mask_fresh", 4000),
        ("mask_reused", 4000),
    ];
    for (label, iterations) in flight {
        let mut run = |i: usize| {
            let text = texts[i % texts.len()];
            let id = ids[i % ids.len()];
            match label {
                "validate_face" => {
                    black_box(Face::new(black_box(Arc::clone(&bytes)), 0).unwrap());
                }
                "shape_fresh" => {
                    black_box(shape(
                        &mut ShapeContext::new(),
                        face.font(),
                        black_box(text),
                        18.0,
                        &[],
                    ));
                }
                "shape_reused" => {
                    black_box(shape(&mut shaper, face.font(), black_box(text), 18.0, &[]));
                }
                "mask_fresh" => {
                    black_box(
                        Raster::default()
                            .mask(face.font(), black_box(id), 18, false)
                            .unwrap()
                            .unwrap(),
                    );
                }
                "mask_reused" => {
                    black_box(
                        raster
                            .mask(face.font(), black_box(id), 18, false)
                            .unwrap()
                            .unwrap(),
                    );
                }
                _ => unreachable!(),
            }
        };
        let warmup = 512;
        for i in 0..warmup {
            run(i);
        }
        for repeat in 0..3 {
            let start = Instant::now();
            for i in 0..iterations {
                run(i);
            }
            let ns = start.elapsed().as_nanos();
            writeln!(
                out,
                "{label},{repeat},{iterations},{warmup},{ns},{:.3}",
                ns as f64 / iterations as f64
            )?;
        }
    }
    Ok(())
}

fn probe(path: &Path, index: usize) {
    let bytes = match read_bounded(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            println!("admission={error}\nbackend=not_called");
            return;
        }
    };
    match Face::new(Arc::clone(&bytes), index) {
        Ok(_) => println!("admission=accepted"),
        Err(error) => println!("admission={error}"),
    }
    let Some(raw) = FontRef::from_index(&bytes, index) else {
        println!("backend_face=rejected");
        return;
    };
    println!("backend_face=accepted");
    let m = raw.metrics(&[]);
    println!(
        "backend_metrics=em:{},glyphs:{}",
        m.units_per_em, m.glyph_count
    );
    let raw_gid = raw.charmap().map('A');
    let result = shape(&mut ShapeContext::new(), raw, "AV", 18.0, &[]);
    println!(
        "backend_shape={:?}",
        result.iter().map(|g| (g.id, g.advance)).collect::<Vec<_>>()
    );
    let mut raster = Raster::default();
    match raster.mask(raw, raw_gid, 18, false) {
        Ok(Some((p, data))) => println!("backend_mask={}x{},{}", p.width, p.height, data.len()),
        Ok(None) => println!("backend_mask=empty_or_missing_outline"),
        Err(error) => println!("backend_mask={error}"),
    }
}

fn main() -> io::Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [mode, input, destination] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: <evidence|bench|probe> <font path> <output path or face index>",
        ));
    };
    let path = Path::new(input);
    if mode == "probe" {
        let index = destination
            .to_str()
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| io::Error::other("invalid face index"))?;
        probe(path, index);
        return Ok(());
    }
    let bytes = read_bounded(path).map_err(io::Error::other)?;
    let face = Face::new(Arc::clone(&bytes), 0).map_err(io::Error::other)?;
    match mode.to_str() {
        Some("evidence") => evidence(&face, Path::new(destination)),
        Some("bench") => timings(bytes, &face, Path::new(destination)),
        _ => Err(io::Error::other("unknown mode")),
    }
}
