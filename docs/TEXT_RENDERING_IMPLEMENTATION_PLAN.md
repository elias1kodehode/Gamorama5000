# Text implementation plan

011D.2A.1 completed the isolated CPU font and raster probe. Following
the owner's production approvals, 011D.2A.2 implements the opt-in text
core and immutable layouts. 011D.2B implements the native text stage below.
UI and editor capabilities remain deferred.
[Implemented CPU text API](TEXT_CORE.md)

## 011D.2A · Validate the dependency, font and layout

1. Freeze the exact candidate experiment graph and font approval using the checklist below. Build a standalone probe with a separate lockfile and target. Preserve package SHA-256, exact licenses and notices, the actual feature/target closure, Cargo and rustc versions, and chosen font SHA-256. Leave production manifests and lockfile untouched during this checkpoint.
2. Prove basic face loading, glyph IDs and missing glyph behavior, ascender/descender/line gap, advances, kerning and mark placement with a pinned fixture. Exercise `Vær så god!`, `Kjøp`, `æ ø å Æ Ø Å`, precomposed and decomposed accents, `AV`, a documented ligature and selected absent glyphs. Use independent font expectations where practical. Capture advances, offsets, outline bounds, mask bounds and an annotated baseline image at 12, 18, 24 and 40 ppem. Record malformed container, bad index, mismatched data and size limits. Confirm a bounded outline-to-mask route before using it in the renderer.
3. If the candidate passes and the owner approves production adoption, introduce an optional `text` engine feature, an engine-owned headless text core for typed faces and positions, and the existing asset root as the file adapter. Keep a private Swash adapter with reusable shape/scale contexts. No platform font discovery. Test validation, path deduplication, ownership, exact logical layout conventions, fallback, stored font lifetime, empty lines, tabs, overhang and reproducibility without a GPU.

## 011D.2B · Integrate bounded text GPU submission

The approved intermediate checkpoint implemented CPU bucket selection,
coverage, geometry and atlas admission. After continuation approval, the
native renderer gained lazy coverage pages, budgeted dirty uploads, ordered
mixed batches and configured world and overlay drawing. The sandbox demo
and capture harness use ordinary configured presentation.
[Production contract](TEXT_RENDERING_ARCHITECTURE.md#011d2b-implementation) ·
[Demo and owner smoke test](TEXT_CORE.md#native-demo-and-owner-smoke-test)

1. Add the private coverage cache and bounded upload path. Begin with append-only pages, checked geometry, and resident glyph/limit behavior from the architecture proposal. Use one set of frame-local atlas references and the current surface format and device. Track normal redraw, resize, recovery and device resource identity in tests.
2. Add `draw_layout` to the existing configured layer wrapper. Capture text in the same ordered sequence as shapes and sprites. Keep the update and render APIs and native presentation behavior compatible. Extend the existing textured buffer path using a coverage shader and per-page bind group. Verify adjacency merging, interleaved translucent order, a page switch, world scissor, overlay placement and disjoint cache identity.
3. Extend the viewport demo with a timer/currency label, contrasting colored menu labels and a world label. Collect focused Windows images across zoom, rotation, letterboxing and available DPI. Include small HUD sizes, `Å` and decomposed marks, camera-independent overlay and world clip, plus stable layout dimensions across size-bucket changes. Preserve automated locked offline format/check/Clippy/test results on both feature configurations and H005 audit findings. Keep counters for uploads, rasterization misses, hits, drops, bytes and draw runs. Collect a short optimized cold/warm comparison of one label, the visible timer and several menu labels, with OS/adapter, font checksum, build, workload, iterations, isolated CPU stage boundaries and GPU observations if directly available.

The subdivision lets the owner evaluate the shaping and license contract before renderer changes. If font metrics or corruption handling proves inadequate, review replacement adapters at that checkpoint with the same ownership boundary.

### Owner decision for an isolated probe

| Item | Proposed experiment scope |
| --- | --- |
| Direct dependency | Registry `swash = "=0.2.10"`, `default-features = false`, `features = ["std", "render"]`; enable outline-to-alpha paths through the implied `scale`. |
| Transitive reference pins | `skrifa 0.42.1`, `read-fonts 0.39.2`, `font-types 0.11.3`, `yazi 0.2.1`, `zeno 0.3.3` from the published Swash lock. Preserve compatible already-locked versions for shared dependencies where applicable. The source graph and conditional `core_maths 0.1.1 → libm` path require verification. |
| Source and license | Crates.io Swash release and Fontations, Yazi and Zeno package sources. Software permits a MIT branch for the known new code. Verify Unicode-derived data provenance and notices separately. If its terms fall outside approved policy, request a scoped exception. |
| Fixture | Unmodified regular static TrueType from Noto Sans v2.015 release. Approve retrieval and experiment use separately from redistribution or bundling. Preserve the OFL-1.1 notice and identify the exact archive member. |
| Network | Expected for registry metadata and package retrieval and the tagged font archive if the exact authorized files are unavailable locally. Source browsing for 011D.1 has already been completed. |
| Intended use | An isolated CPU font/shape/mask probe. No production lockfile changes. No candidate additions beyond the approved graph. Resolve to reviewable metadata and stop on deviations before build. |

These pins describe the proposed review baseline and do not represent a Cargo resolution from Gamorama5000. Approve the probe, graph/terms and font in explicit scope. Production adoption requires another approval of exact active packages, checksums, features and licensing. [Dependency and provenance evidence](../experiments/text-rendering/SOURCES.md)

## Illustrative Rust API

The layout and placement calls below use the production CPU API. The
configured frame's `draw_layout` methods and `TextDrawError` illustrate a
proposed future integration. A layout can outlive its catalog because it
owns a shared immutable face. Register or load once and keep a layout for
static copy. `TextStyle` selects local em size and per-line alignment.

```rust,ignore
use gamorama5000_engine::{
    assets::{AssetPath, AssetRoot},
    presentation::PresentationFrame,
    text::{Fonts, HorizontalAlign, TextStyle, VerticalAlign},
    Color,
};

let assets = AssetRoot::open("assets")?;
let mut fonts = Fonts::new();
let font = fonts.load(&assets, AssetPath::new("fonts/noto-sans-regular.ttf")?, 0)?;
// Alternatively, use fonts.register(owned_font_bytes, 0) for approved bytes.
let shop = fonts.layout(font, "Kjøp", TextStyle {
    size: 18.0,
    line_align: HorizontalAlign::Center,
})?;
let shop_size = shop.metrics().size();
let world_label = fonts.layout(font, "Start", TextStyle {
    size: 14.0,
    line_align: HorizontalAlign::Start,
})?;
let shop_anchor = shop.anchor_in(
    [20.0, 16.0, 160.0, 44.0], // x, y, width, height in client-logical units
    HorizontalAlign::Center,
    VerticalAlign::Middle,
)?;
// Within the ordinary configured update callback, reuse both layouts.
let mut draw_labels = |frame: &mut PresentationFrame| {
    frame.world().draw_layout(&world_label, [100.0, 180.0], Color::WHITE)?;
    frame.overlay().draw_layout(&shop, shop_anchor, Color::WHITE)?;
    Ok::<(), gamorama5000_engine::text::TextDrawError>(())
};
```

`metrics()` supplies logical layout size, first-baseline offset and optional ink bounds from that same immutable layout. For a changing timer, rebuild only when the displayed value changes. Each draw owns a cheap clone of the layout snapshot through command retention. The app sees synchronous input and capacity errors while an individual raster or upload failure discovered during rendering follows the documented fallback and diagnostic policy.

## Gate before 011D.3

The text renderer needs trustworthy measurement, explicit placement and alignment, predictable glyph fallback, bounded storage, and ordered native overlay rendering. A label should be drawable outside UI. The initial UI can compose labels with rectangles and simple panel geometry. Use the same client-logical rectangles for placement and hit checks with `frame.pointer_button_events()`, taking `event.position()?.logical()` and accounting for unavailable positions, overflow and focus loss. A bar can host a shop button. Keep world picking independent of overlay hit checks. The UI design decides interaction order and capture policy.

The planned UI scope is HUD labels, buttons, panels, start/game-over screens and a shop menu. Word wrap, paragraph bidi, automatic fallback, advanced line breaking, interactive editing, grapheme carets, IME, emoji, variable axes, outlines/MSDF, hot reload, offscreen rendering, styling languages and retained widget trees are deferred. The next approved stage can use the measurement and draw contract without taking ownership of font resources or the renderer.
