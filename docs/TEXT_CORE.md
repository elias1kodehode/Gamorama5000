# CPU text core

Enable the engine's optional `text` feature to use `gamorama5000_engine::text`.
The catalog, layout and placement functions work in a headless process.
The engine crate still resolves its ordinary graphics and windowing dependencies.

```toml
gamorama5000-engine = { path = "../crates/engine", features = ["text"] }
```

## Load, measure and place

```rust
use gamorama5000_engine::{
    assets::{AssetPath, AssetRoot},
    text::{Fonts, HorizontalAlign, TextStyle, VerticalAlign},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Run from the repository root.
    let assets = AssetRoot::open("sandbox/assets")?;
    let mut fonts = Fonts::new();
    let regular = fonts.load(&assets, AssetPath::new("fonts/noto-sans-regular.ttf")?, 0)?;
    let label = fonts.layout(regular, "Kjøp", TextStyle {
        size: 18.0,
        line_align: HorizontalAlign::Start,
    })?;
    let [width, height] = label.metrics().size();
    let anchor = label.anchor_in(
        [20.0, 16.0, 160.0, 44.0], // x, y, width, height
        HorizontalAlign::Center,
        VerticalAlign::Middle,
    )?;
    println!("{width:.3} × {height:.3} at {anchor:?}");
    Ok(())
}
```

`Fonts::load` uses managed paths and the engine's bounded file reads.
`Fonts::register(Arc<[u8]>, 0)` accepts immutable bytes already owned
by the application. The engine loads fonts only on request. `FontError`,
`LayoutError` and `PlacementError` cover the respective operations.
`TextLayout::text()` borrows the original source. `TextMetrics` exposes
size, first baseline, line count, ink bounds, glyph count, missing glyph
count and the count of unavailable outlines.

Keep a layout for a static label. Its anchor and future draw color can
change independently. A layout holds an `Arc` to its privately owned data
and its face, so cloning shares the source and positions, and a layout
outlives the catalog. A `FontHandle` is a copyable catalog/slot token for
future layout calls on its originating catalog. IDs are monotonic during
the process and slots are permanent. A face stores its immutable bytes,
validated directory offset and one stable private Swash `CacheKey`.
Temporary `FontRef` borrows use that key with reusable shaping and outline
contexts. This avoids a self-referential struct.

## Font admission

The first supported format is a single static TrueType SFNT face at index
zero with `glyf` and `loca` tables and a supported Unicode character map.
TrueType collections, variable fonts, CFF/CFF2, WOFF/WOFF2, symbol
character maps preferred by the backend, bitmap-only and color-only
faces are outside the contract. A font with compatible monochrome
outlines can carry additional tables whose rendering capabilities are unused.
Admission checks the header, table ranges, required table sizes, Unicode
character-map envelopes and ranges, horizontal metrics, and ordered glyph
offsets. It validates the selected line metrics, including OS/2 typographic
metrics when requested by the font, and checks the backend's reading of them.
Layout checks actual outline and shaping output when it processes glyphs.
Use this API for bounded application-controlled font assets. Admission
does not provide comprehensive font sanitization.

Only the exact unmodified approved fixture ships at
`sandbox/assets/fonts/noto-sans-regular.ttf`. It is Noto Sans Regular
2.015, static TrueType, face zero, 621,572 bytes, upstream revision
`c4a321e123e4d4ff315f57f4e0adf294fe3a95be`, member
`NotoSans/hinted/ttf/NotoSans-Regular.ttf`. SHA-256
`478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823`.
Distribute it with the original copyright and SIL OFL-1.1 notice. The
test binary embeds the fixture for deterministic tests. Application
binaries and the engine library do not embed it. [Release](https://github.com/notofonts/latin-greek-cyrillic/releases/tag/NotoSans-v2.015) ·
[Paired OFL notice](../sandbox/assets/fonts/noto-sans-ofl.txt) ·
[Software dependency licensing](DEPENDENCY_LICENSING.md#011d2a2-text-dependencies)

## Text and missing glyphs

Accepted input is shaped left to right using Swash's Latin OpenType
shaping, default kerning and standard ligatures. The exact admission
rules use Swash's Unicode 13.0.0-derived properties.

- Latin-script scalars in the five Unicode letter categories, including
  English, Norwegian and accented Latin letters.
- An inherited nonspacing mark in U+0300–U+036F immediately after an
  eligible Latin base or another eligible mark in the same sequence.
  U+034F COMBINING GRAPHEME JOINER is excluded.
- ASCII digits and punctuation, U+0020 space, and
  `¡ ¿ « » ‘ ’ “ ” ‐ ‑ – — … · £ €`.
- LF, CRLF and tabs. Bare CR, other whitespace and controls,
  unsupported scripts and emoji produce an error at the original byte offset.

The shaper can substitute a precomposed glyph or reposition a separate mark.
Each output glyph retains its associated UTF-8 byte range. Ranges may
repeat or cover several characters for a ligature. They have no grapheme
editing or caret contract. Tabs advance to the next stop in a grid spaced
four nominal space advances apart. A font without a usable space advance
uses 0.6 em per space. Tabs split shaping runs, which prevents kerning across
their boundaries.

Whitespace retains advance with no drawable ink. A valid empty or
degenerate outline has no ink. A shaped glyph with ID zero records missing
coverage and uses the face's drawable glyph zero if it has a positive
advance. Otherwise the layout stores a first-party fallback box descriptor
with 0.6 em advance. The box extends from the glyph origin up 0.75 em to
the baseline and across the fallback width. A failed nonzero outline
produces a separate unavailable-outline diagnostic and a box descriptor
while retaining the shaped advance, including zero for an attached mark.
Some malformed and valid empty composite outlines may be indistinguishable.
An explicit zero-contour glyph is treated as blank. Invalid positions or
invalid source ranges from the backend fail the layout as a whole.
The diagnostics count output glyphs. Backend substitution may satisfy a
sequence even if an individual input scalar has no standalone glyph.

## Coordinates and limits

Logical size is positive local units per em, in the inclusive range 1–256.
Coordinates are Y-down. The first baseline is the scaled ascent. The
line interval is ascent plus descent plus the line gap clamped to zero
or above. Descent is a positive depth or zero. The layout height ends at
the final baseline plus descent. Width is the largest line advance,
including leading/trailing space and tabs. Ink is optional and uses
`[left, top, right, bottom]` relative to the layout origin. It includes
positioned ideal outline or fallback extents, preserves negative bearings,
and can exceed the width or height. DPI, transforms and future hinting
do not enter this logical measurement.

Line alignment offsets shorter lines within the maximum advance.
`anchor_in([x, y, width, height], horizontal, vertical)` aligns the
advance box and returns the layout origin. Negative dimensions and
nonfinite values are invalid. A too-small rectangle can produce an
anchor outside the rectangle. Placement provides no clipping or
scaling. `anchor_at_baseline([x, y])` uses the first baseline and the
layout left edge before line alignment. Empty input has zero lines,
dimensions and glyphs, with no baseline or ink. Explicit blank lines,
including trailing ones, keep their baseline spacing.

| Limit | Accounting |
| --- | --- |
| 8 MiB per font file | Bounds the asset read before allocation based on file length. In-memory input is checked at registration. |
| 32 MiB admitted bytes per catalog | Same canonical path or same registered backing allocation contributes once per face. Equal contents in separate allocations count separately. Deduplication is per catalog. |
| 32 faces per catalog | Failed loads do not publish slots or change byte counts. No unloading or hot reload. |
| 16 KiB UTF-8, 64 lines, 4,096 glyphs per layout | Source and lines are bounded before shaping. Output is checked while accumulating positioned glyphs across fragments. |

Caps apply to admitted payloads and individual layouts. The temporary
asset read and conversion to shared bytes, backend caches/scratch,
allocator overhead and any faces or layouts retained by the application
have separate memory costs. The backend can allocate internal scratch
while decoding a glyph before the adapter checks the resulting outline.
Ordinary allocation limitations of `Arc` and third-party code still apply.

## Future rendering boundary

A future renderer will consume the same stored face identity, layout size,
positions, source ranges, advances and glyph outcomes used for measurement.
An ordered text command would retain a layout and supply anchor, transform
and tint. Rasterization can then choose a physical size using DPI and the
render transform, use the face's private stable backend key, and skip
blank glyphs. The first-party fallback box is a CPU layout descriptor.
Coverage masks, glyph atlases, draw commands, wrapping, automatic font
fallback, bidi and UI are deferred.
