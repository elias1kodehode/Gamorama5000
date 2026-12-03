# 011D.2A.1 isolated font validation

## Recommendation

**Adopt with restrictions, subject to a separate production approval.** Swash 0.2.10 supports the proposed Latin HUD and labels using one explicit static TrueType face, unhinted grayscale outline coverage, and private reusable backend contexts. Keep the engine-owned layout, CPU face identity and ordered renderer atlas. The isolated license exception covers only this experiment.

For the subsequent decision, propose optional engine feature `text` with registry `swash = "=0.2.10"`, `default-features = false` and `features = ["std", "render"]`. Evaluate the exact merged production graph and the Unicode notice exception separately. Retain one 8 MiB file limit, separate catalog budget, and the proposed initial 512 × 512 page and glyph limits. Keep externally sourced files application-controlled. Use a typed unsupported/invalid font result for admission, a visual missing glyph when available, and separate reporting for glyph/atlas errors discovered after admission. No new public backend types are needed.

## Reproduce locally

The standalone package has its own workspace root and lockfile. These commands are for a fresh probe output directory after authorized retrieval of the exact fixture and registry archives. Keep the ZIP, .ttf, packages and executable local.

```powershell
# Initial registry preparation is only needed once.
python -B experiments/text-rendering/font-validation/retrieve.py
python -B experiments/text-rendering/font-validation/fixture.py
$probe = 'experiments/text-rendering/font-validation/Cargo.toml'
$env:CARGO_HOME = (Resolve-Path 'target/011d2a1/cargo-home').Path
$env:CARGO_TARGET_DIR = (Resolve-Path 'target/011d2a1').Path + '\build'
cargo metadata --manifest-path $probe --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc
cargo tree --manifest-path $probe --locked --offline --target x86_64-pc-windows-msvc -e features
cargo fmt --manifest-path $probe -- --check
cargo check --manifest-path $probe --locked --offline --all-targets
cargo clippy --manifest-path $probe --locked --offline --all-targets -- -D warnings
cargo test --manifest-path $probe --locked --offline
cargo build --manifest-path $probe --locked --offline --release
python -B experiments/text-rendering/font-validation/run.py
```

`fixture.py` expects the original upstream ZIP at `evidence/011d2a1/font/NotoSans-v2.015.zip`. Tests read the extracted fixture at runtime. `run.py` expects fresh `evidence/011d2a1/results` and `target/011d2a1/execution` paths so it preserves previous runs. It checks bytes against the recorded fixture SHA-256 and records commands, run statuses and the executable hash. It produces raw measurements and composited PNGs, then keeps altered font specimens only in the disposable target directory. Archive assembly selects only evidence allowed by the owner.

## Resolved graph and license record

Cargo accepted the exact 12 registry packages from the approved reference graph on x86-64 Windows. Twelve archive SHA-256 values match the official index and isolated lock. Six versions and checksums also match production. New to the experiment are Swash 0.2.10, Skrifa 0.42.1, Read Fonts 0.39.2, Font Types 0.11.3, Yazi 0.2.1 and Zeno 0.3.3. Reused are bytemuck 1.25.2, bytemuck_derive 1.12.1, proc-macro2 1.0.107, quote 1.0.47, syn 3.0.10 and unicode-ident 1.0.27. Bytemuck derives through the expected host proc-macro chain. Neither core_maths nor libm appears in the isolated lock or resolution. Isolated features and platform edges are measured Cargo observations. A production merge remains a prediction pending its own approval and validation.

The selected code branch is MIT for each of the 12 packages. The inventory preserves all packaged code licenses, notices and declared alternatives. The exact unicode-ident pin additionally requires its packaged Unicode-3.0 terms. For Swash 0.2.10 revision `7773843df0d63cd468db61a29c152b5e7a99d4ab`, the checksum-verified file `src/text/unicode_data.rs` identifies its source as Unicode Character Database 13.0.0. The package ships MIT and Apache software texts without a separate Unicode data notice.

The Unicode 13.0.0 data reference and historical data header refer to Unicode's terms of use. `Unicode-DFS-2016-reference.txt` preserves the historical license form, and `Unicode-3.0.txt` preserves the current Unicode data grant published by Unicode. Both provide broad data use with copyright and permission notice retention and restrictions on use of the copyright holder's name. Current terms identify Unicode License v3 for Unicode Data Files subject to release-specific terms. The Swash package does not independently identify the exact historical license text or list every generator input. The experiment preserves both notice references, the verified source marker and the current copyright and permission terms. The owner granted a narrowly scoped exception for the embedded tables in this exact version and revision. [Unicode 13 UCD reference](https://www.unicode.org/reports/tr44/tr44-26.html) · [Archived property-file attribution](https://raw.githubusercontent.com/unicode-org/unicodetools/main/unicodetools/data/ucd/13.0.0-Update/PropList.txt) · [Unicode-DFS-2016](https://spdx.org/licenses/Unicode-DFS-2016.html) · [Current data terms](https://www.unicode.org/copyright.html)

The approved Noto Sans v2.015 release member was `NotoSans/hinted/ttf/NotoSans-Regular.ttf`, 621,572 bytes, face index 0 and SHA-256 `478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823`. The internal version is 2.015 with a ttfautohint annotation. Tables include glyf and loca and lack variable or CFF outlines. The release archive SHA-256 and same-archive OFL notice are in the provenance record. The font remains OFL-1.1 with The Noto Project Authors copyright. Bundling, modification, reserved-name terms and redistribution remain separate asset decisions. [Tagged source and archive](https://github.com/notofonts/latin-greek-cyrillic/releases/tag/NotoSans-v2.015) · [Upstream OFL text](https://github.com/notofonts/latin-greek-cyrillic/blob/c4a321e123e4d4ff315f57f4e0adf294fe3a95be/OFL.txt)

## Shaping, measurement and rasterization

An independent Python sfnt reader confirmed 1,000 units/em and 3,884 glyphs. Both hhea and OS/2 report a 1,069 ascender, −293 signed descender and zero gap. Swash reports a positive descent magnitude of 293. Rebuilding `FontRef` from borrowed immutable bytes and the saved face offset and `CacheKey` preserves identity. Loading the same bytes as a distinct resource produces a different key. `Arc<[u8]>` owns shareable immutable bytes, and the temporary `FontRef<'_>` borrows them only while shaping or scaling. There is no borrow stored inside its owner.

| Case at 18 logical units/em | Observation |
| --- | --- |
| Gamorama5000 / Survival time: 02:34 / Coins: 123 | Advances 136.206 / 164.430 / 87.048, with all glyphs present. |
| Vær så god! / Kjøp / æ ø å Æ Ø Å | Advances 99.378 / 37.746 / 101.358, with all glyphs present. |
| AV / To | Kerning reduced advance from 22.302 to 21.582 and from 20.898 to 19.638 respectively. |
| ffi | One ligature glyph (ID 1656) with source ranges 0..1, 1..2, 2..3. Disabling standard ligatures produced three glyphs with the same total advance, 17.028. |
| å and é with precomposed and decomposed input | Equal advances within each pair and byte-identical composed coverage at 40 ppem in the deterministic test. |
| x plus ring | Separate attached glyph 2670, horizontal offset −4.824, zero advance and ink higher than unmarked x. |
| Absent U+10FFFF | Independent cmap reader returned glyph zero. Shaping emitted glyph zero with advance 10.8 and drawable .notdef coverage. |

The TSV files carry the original UTF-8 bytes, valid cluster and component source ranges, glyph IDs, pen advances, mark information and signed offsets. The tests also cover single-face logical alignment and explicit line handling. At 18 units/em, the first baseline is 19.242 and one logical line is 24.516 high. Three spaces advance 14.04 without ink. `j` advances 4.644 while its logical ink extends 0.984375 units left of the layout origin. LF and CRLF give the same ink and line heights including a final blank line. A tab advances to the next multiple of four space advances. The probe passes a Latin, left-to-right run to the shaper. These results do not establish Unicode paragraph, bidi, fallback, or editing behavior.

Unhinted grayscale rendered at 8, 12, 18, 24, 40 and 128 ppem with zero mask phase. At 18 ppem `A` produced a 12 × 13 mask with 156 bytes and top bearing 13. `j` had a negative left bearing of −1 and 5 × 19 coverage. A space had no outline coverage. The checked bitmap path obtains outline points through Swash and scales them with the same reusable backend context. The re-exported Zeno `Mask::inspect` preflights final integer extents before the adapter allocates or resizes the coverage buffer. No independent direct Zeno dependency is required. Mathematically, `quad_y = glyph_origin_y - mask.top × local_em / raster_ppem`.

The same immutable “Vær så god! j” layout retained advance 108.702, height 24.516 and first baseline 19.242 across the tested DPI/zoom cases. At densities 100%, 125%, 150% and 200% the chosen raster sizes were 18, 24, 28 and 40 ppem. World-scale analogues at 0.75, 1.4, 3.25 and 16 selected 14, 28, 64 and 128 ppem. Only raster bearings and mask extents changed. Invalid or nonfinite scales rejected. The PNGs display actual coverage with annotated baselines and integer placement for illustration. Magnification makes sampled pixels visible. The 12 ppem example was legible in this preview. Hinting and final native GPU sampling remain unresolved rather than preemptively changing the policy.

## Malformed inputs and limits

One reference case and ten malformed cases ran in separate optimized subprocesses with a four-second deadline each. No tested process timed out, panicked or exited abnormally. The 8 MiB input check fired before Swash. Empty input and invalid index returned no raw face. Short headers and directory, invalid table offsets, truncated head, zero units/em and missing glyf sometimes passed raw face construction. Some yielded zero or unusable metrics and extreme shaped advances. A zero-em probe reached the bitmap dimension guard. The malformed contour admitted through the table envelope still returned missing outline coverage for its affected glyph.

The probe validates bounds for the container before backend access and extents immediately before mask allocation. Outline complexity and coordinates can only be checked after the outline is scaled in this path. Internal parser/context allocation and pathological CPU cost are outside these guards. The test corpus and subprocess deadlines do not establish parser security or a hard operating-system memory limit. For production, explicitly validate every signed metric used by the adapter, including selected OS/2 typographic metrics, and test representative table offset, glyph and dimension failures. Limit asset inputs to controlled application files and avoid treating a successful face parse as validation of every glyph.

## Real-glyph atlas and timing

The adapted 011D.1 shelf model used four allowed 512 × 512 R8 pages, one-pixel guards and real raster dimensions. A first HUD string needed 12 masks and one empty entry. The repeated static HUD made 2,400 requests, all hits, with zero modeled upload bytes. The 120-value timer added nine masks (1,664 padded bytes), and the currency sequence added four (622 bytes). Menus and Norwegian strings across the five tested size buckets brought the cache to 153 keys of which five were empty. One page had 30.645% padded occupancy and zero rejected glyphs. The prior synthetic static scenario measured different labels and sizes, but showed the same warm-cache reuse. Its stress stage consumed four pages and hit capacity, which remains separate from the real HUD load. These are modeled page bytes plus occupancy, not GPU memory or upload timings.

The final optimized timing run used Rust and Cargo 1.100.1 on Windows 10.0.26300.0 and an Intel Core i9-12900KF. The font was checksum-verified. Each stage used 512 warm-up iterations and three timed batches. The shaping stages cycle short HUD strings including a changing time/currency value. Raster stages cycle 18 ppem glyphs. `black_box` guards work inputs and outputs. File IO, output and process startup are outside the timed sections. Face validation includes the bounded table checks and Swash metrics on already-owned bytes. Shape timings include allocation of returned glyph records. Fresh versus reused timings also capture the cost of constructing the relevant contexts and caches.

| CPU stage | Iterations per batch | Median batch mean | Range of batch means |
| --- | ---: | ---: | ---: |
| Validate face and read metrics | 10,000 | 88.630 ns | 88.240–88.950 ns |
| Shape, fresh context | 5,000 | 26.324 μs | 26.078–26.360 μs |
| Shape, reused context | 5,000 | 1.556 μs | 1.504–1.580 μs |
| Rasterize, fresh context | 4,000 | 2.600 μs | 2.539–2.730 μs |
| Rasterize, reused context | 4,000 | 1.659 μs | 1.575–1.697 μs |

Reusing contexts is supported by these measurements for this small workload. The times do not include a native renderer, texture transfer or GPU execution. The atlas measured hit counts and modeled traffic, with no isolated cache-hit timing. Two release evidence runs produced ten byte-identical result files before conversion to PNG. Strict Clippy, formatting, locked compilation, eight tests and the optimized build passed.
