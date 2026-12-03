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

## Renderer preparation

The private raster adapter borrows the face from the layout and reuses its
Swash cache key. Each renderer cache owns its scaling context, outline,
raster scratch and one reusable coverage tile. The application can drop
the catalog after shaping. Cached entries store numeric identity and
placement. Only a retained layout or catalog keeps the font bytes alive.

The renderer uses each positioned origin directly. Layouts retain a compact
index of drawable glyphs. Measuring and anchoring remain in logical units.
[Atlas, geometry and diagnostics](TEXT_RENDERING_ARCHITECTURE.md#011d2b-implementation)

## Drawing retained layouts

`DrawLayer2d::draw_layout` is available in configured world and overlay
layers. The anchor is the top-left layout origin in the active object
coordinates. Use `anchor_at_baseline` for baseline placement or `anchor_in`
to align in a rectangle.

```rust
use gamorama5000_engine::presentation::{PresentationFrame, TextDrawError};
use gamorama5000_engine::text::TextLayout;
use gamorama5000_engine::Color;

fn draw(frame: &mut PresentationFrame, title: &TextLayout, marker: &TextLayout)
    -> Result<(), TextDrawError>
{
    frame.world().draw_layout(marker, [400.0, 300.0], Color::WHITE)?;
    frame.overlay().draw_layout(title, [16.0, 12.0], Color::WHITE)?;
    Ok(())
}
```

Create static layouts during initialization and submit references on each
update. Rebuild changing labels when their text changes. A submission
retains a shared layout and consumes its drawable count from the frame's
8,192-glyph quota. Invalid anchors or over-budget submissions return a
typed error and append nothing. Blank layouts retain no command.

## Native demo and owner smoke test

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --text-demo
```

Check the title, the changing survival time and gold balance, and the
Norwegian letters and accents. The two accented forms should agree.
The missing Latin character uses the fixture's glyph-zero design.
Use arrows to pan, Q and E to rotate, Z and X to zoom, and R to reset.
The centered blue label moves with the camera while the HUD stays at
the top left. After resetting the camera, widen the window to see the
gold world label clipped at the viewport edge. The gold overlay phrase
blends over the blue sprite, and the translucent rectangle overlays both.

The automated Windows run adds `--validation-sequence`. It captures
initial, moved-camera and resized frames. The separate optimized run
uses `--measure` with features `text,profiling`. [Reproduction scripts](../experiments/native-text)
