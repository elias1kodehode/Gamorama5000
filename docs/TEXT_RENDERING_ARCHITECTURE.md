# 2D text architecture

The opt-in text feature provides font admission, shaping, immutable layouts
and text drawing in native configured presentation. The sandbox forwards
the feature for its text demo. [Public API and smoke test](TEXT_CORE.md)
[Implemented CPU text API](TEXT_CORE.md)

**011D.1 research recommendation, pending review and approval.** Use Swash 0.2.10 privately for font-face access, shaping and outline coverage. Keep font ownership, layout, caching, ordered geometry and GPU composition in Gamorama5000. Start with deterministic left-to-right Latin text, a bundled static font, and on-demand grayscale coverage in bounded renderer-owned pages. The baseline is `4a57269ecb4209a2615353e1ea997c10c04e1824` with wgpu 30.0.2. Only the synthetic cache model was compiled. Library behavior is drawn from public package source and documentation. [Evidence sources and dependency evaluation](../experiments/text-rendering/SOURCES.md)

## 011D.2B implementation

Overlay ppem uses the layout em, object magnitude and observed physical
display scale. World ppem uses the magnitude of the configured camera/object
transform and the larger ratio of native viewport size to reference extent.
The native viewport dimensions include the rounding used for rendering.
For a similarity followed by an axis scale, that larger ratio gives the
maximum stretch over all directions. The text feature retains the authored
uniform scale through composition so rotation round-off cannot move an
exact boundary into the next bucket. Transform equality still compares the
linear coefficients and translation. Translation and scissor bounds do
not enter the calculation. The bucket table and examples appear below.

The rasterizer scales an admitted static outline unhinted at zero phase.
Swash can decode composite outlines and allocate points, verbs and scaler
scratch before the adapter can check the resulting 16,384-point and
8,192-coordinate-magnitude limits. Zeno can process paths and allocate
scratch while inspecting or filling them. The adapter inspects the alpha
mask dimensions before reserving coverage. It checks both additions for
the guard and the byte product, clears one tightly packed padded tile,
then renders directly into its interior with the padded row pitch.
At most 65,536 coverage bytes are active in this tile. The existing
application-controlled font trust boundary still applies.

The renderer-local cache keys on catalog/slot, glyph ID and ppem.
Each slot represents exactly one validated index-zero face. Grayscale,
unhinted outlines and zero phase are invariant across entries. A valid
glyph-zero outline has ordinary coverage and retains its missing status.
Layout finalization indexes drawable glyphs in shaping order. Configured
preparation visits that index, so whitespace and known empty outlines cost
no glyph lookup or atlas storage. The CPU cache can still record bounded
empty entries when queried directly. Missing and unavailable box descriptors generate four
nonoverlapping local rectangles. A scaled outline failure produces a
typed rejection and preserves the logical advance.

Shelf placement tries existing pages in index order, then one new page.
Each dirty tile includes its four zero guards. A candidate becomes resident
only after the upload callback accepts all its bytes. Callback failure
aborts preparation with the cursor, occupancy and entry unchanged. The CPU
tests use a memory consumer. The padded quad starts at the glyph origin
plus `(left - 1, -top - 1) * local_em / ppem` and spans the padded width
and height at that ratio. UV endpoints are the padded texel edges divided
by 512. Shaping offsets and line alignment are already in the origin.

| Bound | Production behavior |
| --- | --- |
| Four 512 × 512 append-only pages | Placement is stable for the renderer lifetime. A failed fit is remembered for that key. Smaller glyphs can still use residual space. Full raw R8 pixel payload is 1 MiB. GPU allocation overhead, backend scratch and allocator capacity are separate. |
| 256 × 256 padded glyph | Larger results become permanent dimension-limit rejections before coverage allocation. |
| 4,096 entries | Resident, empty and permanent-rejection records share this cap. New keys at capacity are rejected before rasterization. Hits remain usable. |
| 64 attempts per redraw | Failed scaling also spends an attempt. Cached outcomes and known empty outlines spend none. |
| 256 KiB accepted per redraw | The budget charges actual padded bytes. Temporary budget or fallible allocation failure permits a later retry. An over-budget candidate leaves its shelf available. |
| 8,192 drawable glyphs per configured frame | Both layers share one quota. Admission accepts or rejects a whole layout. Zero-drawable submissions need no retained command. Each retained command costs at least one drawable slot. |

### Native resources and ordering

The renderer checks that the adapter supports filterable R8Unorm for
sampling and COPY_DST. It lazily creates 512-square, single-mip pages and
binds them with a linear clamp-to-edge sampler. Tightly packed
`Queue::write_texture` rows include both guards; the 256-byte row alignment
rule for buffer-to-texture copies does not apply to this API. The engine
issues no full-page initialization upload. wgpu is responsible for
initializing unwritten subresources and may perform internal clears and
repacking. The 256 KiB redraw budget covers dirty initialized tile bytes
accepted by the CPU atlas. Successful queue-write bytes are tracked
separately. Neither value measures driver allocation or actual bus traffic.

Queue writes enter the existing queue before dependent draw encoding.
Resource creation and writes run within checked GPU error scopes. Failed
writes leave the proposed tile unpublished and propagate a render error.
The underlying application texture registry keeps its original resource
lifecycle. Glyph pages and the cache live on the renderer and drop with it.
Surface resize and recreation keep pages while retaining the same device.
A changed surface format rebuilds the coverage pipeline.

Retained text commands share immutable layouts and carry the local anchor
and tint. Transform spans capture the object transform in command order.
The renderer joins the existing ordered primitive and sprite traversal.
Adjacent coverage batches can merge only on the same page and layer.
Fallback rectangles use the primitive pipeline at their glyph's position
in the stream. World text follows the camera and uses the world scissor.
Overlay text follows full-client logical coordinates and draws above world
content and bars. Native configured presentation exposes the text API.
Legacy `Draw2d` has its existing primitive and sprite operations.

The coverage fragment returns
`vec4(tint.rgb, tint.a * textureSample(mask, sampler, uv).r)`.
R8Unorm coverage is linear. Existing straight-alpha source-over blending
applies coverage and tint alpha once. The pass shares the existing target
and textured vertex buffer with sprites.

### Counters and failure policy

With `text,profiling`, `RenderSample::text` includes per-redraw submission,
cache, raster, glyph, successful write, page creation, vertex and batch
counters. Empty outlines in retained layouts are counted without traversal.
Missing counts cover emitted glyph-zero and generated missing-box
outcomes. Raster failures include unavailable source outlines and permanent
adapter rejections. A cache hit can return either a resident or remembered
rejection. Page count, metadata entry count and padded occupied area are
lifetime totals for the live renderer. Layout creation is separate from
renderer preparation. Raster, atlas upload CPU time and text geometry are
subsets of the renderer's CPU preparation interval.

Budget-deferred glyphs are omitted for that redraw and can be retried.
Permanent rejections omit coverage, preserve advances and avoid repeat
raster work. Font fallback boxes still produce geometry when requested.
The first implementation has append-only shelves. Content that exceeds
the cache over its renderer lifetime can encounter permanent omissions.

The sections below preserve the original 011D.1 design and probe context.

## Responsibilities and boundaries

| Stage | Proposed owner | Contract |
| --- | --- | --- |
| File loading and validation | Existing asset root + engine text adapter + Swash | Resolve and read bounded immutable bytes. Check container and face index, parse supported outline face, validate metrics and budget. |
| Face selection | Application + CPU font catalog | Explicit registered font and index, with one face per layout initially. |
| Character mapping | Swash | Interpret the face's cmap to find nominal font-local glyph IDs. |
| Shaping | Swash through a private adapter | Apply script, direction, language defaults and OpenType substitutions and positioning to a run. Return glyph IDs, advances, offsets and source ranges. |
| Layout and measurement | Engine text core | Split explicit lines, accumulate pen positions, choose baselines and alignment, calculate logical metrics, retain one immutable positioned-glyph list. |
| Rasterization | Swash through a private scaler adapter | Convert glyph IDs into alpha coverage and bitmap placement at the selected physical em size. |
| Glyph cache | Renderer CPU state | Match glyph keys to resident placements. Reuse bounded scratch. Distinguish empty glyphs from misses. |
| Atlas allocation and uploads | Renderer | Pack padded masks and upload dirty subrectangles into private texture pages. |
| Text geometry | Drawing command preparation | Use the immutable positioned glyphs and current render-time atlas placement to expand ordered quads. Apply the same transforms as sprites. |
| GPU composition | Existing renderer | Bind page and mask pipeline in the existing pass at the submission position and with the layer's viewport and scissor. |

`asset root → text core → layout value → drawing → renderer` describes data flow. The text core depends on bounded file access or supplied bytes and a backend adapter. It can shape and measure headlessly. Drawing consumes the engine layout type. The renderer consumes drawing and the private raster adapter. The asset core, input, timing, camera and viewport modules keep their existing dependency directions. No winit, wgpu or Swash types enter the public text API. Review new edges with the H005 checker and verify them in source. [H005 proposed policy](ARCHITECTURE_DEPENDENCY_POLICY.md)

## What is already present

- `Draw2d` retains primitives and sprite commands with a shared submission index and transform spans. `append_layer` walks that order and emits ranges by adjacent compatible batch. `SpriteVertex` already supplies clip XY, UV and linear RGBA in 32 bytes. The renderer sets viewport and scissor for world batches and restores full-client state for overlay batches, in one pass. [Draw2d](../crates/engine/src/drawing.rs) · [Ordered sprites](../crates/engine/src/drawing/sprites.rs) · [Encoding](../crates/engine/src/rendering.rs)
- The GPU `TextureRegistry` is a startup borrow. It copies tightly packed straight-alpha sRGB RGBA8, validates budgets and returns opaque owner/index handles for app-lifetime immutable textures. The underlying texture has COPY_DST for upload. There is no subsequent public replacement, write or eviction API. A glyph atlas has a different mutation and lifetime contract. [Texture registry](../crates/engine/src/texture.rs)
- `AssetRoot` provides validated paths and bounded reads. The PNG cache demonstrates canonical-path deduplication and graphics ownership checks. Use its asset policy without putting GPU state or font-specific layout into the asset core. [Asset management](ASSET_MANAGEMENT.md)
- Configured `PresentationFrame` already separates world and overlay, with a validated projection feeding rendering and picking. The drawing layers accept object transformations. Overlay controls can use the logical event position, even in a bar. World labels share the current world clip. [Native viewport and input](NATIVE_VIEWPORT_PRESENTATION.md)

## Alternatives

| Approach | Immediate fit and ownership | Cost and future use | Decision |
| --- | --- | --- | --- |
| A. `ab_glyph` 0.2.32 or `fontdue` 0.9.5 with a simple char loop | Small integration, engine owns placement and atlases. Good for controlled counters. | Weak mark positioning and script growth. Pair kerning alone cannot implement OpenType positioning. `ab_glyph` is already locked on another platform. | Reject as exposed text contract. Useful isolated raster baselines if a quality issue needs comparison. |
| B. Specialized shaper and rasterizer under first-party layout and composition | Fits bounded Latin HUDs and build-time bundled fonts. Swash provides both roles from the same borrowed face. | Fontations transitive graph and adapter validation have real costs. Leaves script runs, fallback and editor policy under engine control. | **Recommend Swash 0.2.10.** The split `rustybuzz` 0.20.1 + `ab_glyph` pair is plausible but introduces an archived shaper and two metric/raster adapters. |
| C. `cosmic-text` 0.19.0 with engine GPU submission | Broader bidi, fallback and multiline facilities. Portable CPU integration with controlled font database. | Font discovery, layout and caching overlap ownership desired by the engine. More natural for an editor-grade test than the first HUD. | Defer. Re-evaluate for paragraph/fallback requirements. |
| D. `glyphon` 0.12.0 | Accepts wgpu 30 by manifest and uses a caller-supplied pass. Fast route to a demo. | Owns text preparation, atlas and pipeline, forcing adaptation for ordering and both layer projections. Brings Cosmic Text and duplicate caching/allocation policy. | Reject for the initial renderer. |

These are capability and integration judgments. The assignment measured no library throughput or visual quality comparisons. [Exact versions, features and terms](../experiments/text-rendering/SOURCES.md)

## Font ownership and admission

Use an application-owned `Fonts` catalog with a synchronous `load(&AssetRoot, AssetPath, face_index)` adapter and a bounded byte-registration entry for generated or packaged data. It uses the same canonicalization as other assets. Cache by canonical native path and face index with backing bytes shared for faces of the same file. Distinct in-memory registrations receive distinct identity unless explicitly shared. File replacement and hot reload are outside the first contract.

The catalog assigns validated owner/slot handles. No slot reuse or unloading in 011D.2. A handle from another catalog returns a typed error. Layout snapshots own an `Arc` to the face, which in turn owns immutable bytes. Swash borrows a `FontRef` constructed with the validated directory offset and stable private CacheKey, following its documented ownership pattern. Avoid a self-referential Rust struct or recreating the backend key on every layout. The atlas holds an engine face identity and placement, without pinning released CPU bytes through cache references. Future removal can invalidate handles by generation and let existing layouts finish with their face snapshot. Reload gives a new identity so it never aliases old masks. [Swash FontRef](https://docs.rs/swash/0.2.10/swash/struct.FontRef.html)

Start with byte-backed static TrueType (.ttf, glyf outlines), plus explicit collection selection for static TrueType faces if the collection probe passes. Noncollection files allow face zero only. Record file and face identity separately. CFF/CFF2 OTF, WOFF/WOFF2, variable axes, embedded bitmaps and color glyphs are separate acceptance tasks. An extension or extension spelling alone cannot validate an outline. Set proposed starting limits of 8 MiB per file, 32 MiB aggregate file bytes and 32 registered faces per catalog. Reject invalid indices, unsupported table combinations or nonsensical metrics before publication. Use recoverable fallible reservations where available. Check finite extents, bitmap dimension/area before raster output allocation where possible, then verify returned placement, byte length and padded size before upload. Swash can defer some malformed-table failures to lookup and rendering. Bounded application-controlled assets are the first supported trust boundary. A byte cap alone supplies neither full font sanitization nor a hard bound on third-party scratch allocations.

The owner approved the exact static Noto Sans Regular v2.015 face for
repository use and redistribution with its paired OFL notice. The
production headless tests verify Norwegian widths, combining behavior and
missing glyphs without using installed fonts. Applications explicitly
register their own faces using the asset root or owned bytes.
[Fixture provenance and release notice](TEXT_CORE.md#font-admission)

## Layout, measurement and the initial Unicode contract

Rust strings contain UTF-8 bytes. A `char` is a Unicode scalar, while an extended grapheme cluster approximates a user-perceived character. For example, `å` and `a\u{030A}` are different byte/scalar sequences that should look equivalent in a supported face. A glyph ID indexes one font face's glyph table. A positioned glyph adds pen offset, advance, line and a link to the source byte range. Shaping can combine `f` and `i` into one glyph, return multiple glyphs for a cluster, position a zero-advance mark over its base, and select contextual forms. Byte offsets are useful for source association. The shaping clusters have no editing/caret guarantee. A scalar loop that calls cmap and applies pair kerning cannot implement general substitutions, mark attachment, run order or fallback. [Unicode text segmentation](https://www.unicode.org/reports/tr29/) · [OpenType positioning](https://learn.microsoft.com/en-us/typography/opentype/spec/gpos) · [Swash shaping](https://docs.rs/swash/0.2.10/swash/shape/index.html)

The first contract shapes left-to-right Latin runs with basic font kerning and mark positioning. Cover English, `æ ø å Æ Ø Å`, accented Latin and decomposed sequences such as `a\u{030A}` and `e\u{0301}`, using equivalent source fixtures. Allow the common punctuation, digits, spaces and inherited marks needed by those runs. Verify standard ligatures that the chosen face supplies and use default font features. Keep inputs as UTF-8 without changing caller bytes or requiring normalization. Preserve original byte ranges in the layout. Unsupported script/control input returns an explicit error for the first feature; publish the admission examples. When a supported character has no glyph, use glyph 0 (.notdef) if it has valid metrics and drawable ink. Otherwise use a first-party box with an advance of 0.6 em. Whitespace remains intentional empty ink. Preserve a glyph-miss count for diagnostics. A decomposed cluster must go through the shaper before deciding that a component is missing.

Swash documents Arabic and Indic shaping, cluster data, and support for embedded and color glyphs. Bidirectional paragraph analysis and visual ordering require separate UAX #9 processing and run itemization. CJK also needs suitable fonts, width/breaking conventions and a larger glyph working set. Emoji needs sequence handling and possibly color composition. Multi-font fallback requires cluster-aware face coverage and shaping per run. Future editing and selection need grapheme boundaries, logical/visual mappings, caret rules and IME integration. A later implementation can expand the private positioned-glyph runs with direction and per-run face ownership while preserving layout measurement and draw entry points. [Unicode bidi](https://www.unicode.org/reports/tr9/) · [Unicode normalization](https://www.unicode.org/reports/tr15/) · [Swash capability reference](https://docs.rs/crate/swash/0.2.10)

### Units and edge cases

- Font size means local units per em. A design metric becomes a local metric after multiplying by `size / units_per_em`. Use consistent face metrics and convert Y-up glyph offsets to the engine's Y-down coordinates at the adapter. Define the baseline as the horizontal pen line. The ascender is the positive height above it. Convert the descender to a nonnegative depth below it. The line gap is the font's recommended extra spacing, clamped to zero when negative under this policy. Reject degenerate metrics such as zero units-per-em. [OpenType head](https://learn.microsoft.com/en-us/typography/opentype/spec/head) · [OpenType hhea](https://learn.microsoft.com/en-us/typography/opentype/spec/hhea)
- Baseline of line zero is `ascent` from the layout top. Later baselines are separated by `ascent + descent + gap`. Height for nonempty input ends at the final baseline plus descent. An advance moves the pen and includes the shaper's spacing adjustment. A bearing or glyph offset locates the ink relative to the pen. Use outline bounds plus offsets for an optional logical ink union. A glyph can extend left of the origin or below the last line. For a synthetic line with advance 32, leftmost ink −2 and rightmost ink 28, align using width 32 and report ink range [−2, 28] separately. Fractional placement and the bitmap guard can change which physical pixels receive coverage.
- Layout width is the maximum shaped line advance including final whitespace. The layout rectangle supplies alignment and menu sizing. Horizontal alignment uses each line's advance, with start/center/end offsets relative to the measured width or a caller-provided containing rectangle. Vertical top/middle/bottom placement uses the layout height, while an explicit baseline origin is derived from the first-baseline offset. Geometry reads the same glyph positions used for measurement. A minimum-size hit target or insets belong to UI.
- Accept LF and CRLF as explicit separators and include a trailing blank line. Reject bare CR and unsupported control characters. Empty input has zero lines, zero advance, zero size and no ink. Spaces keep advance with no atlas work. Tabs advance to the next four-space stop from the line's left edge. Shape the fragments separated by a tab independently so kerning does not cross it. Automatic bidi, wrapping and ellipsis are deferred. Layouts own positions, line metrics, missing-glyph outcome and source ranges independently of DPI, color and GPU state.

## Raster choice and projected size

| Technique | Strength and trade-off |
| --- | --- |
| Grayscale coverage bitmap | Direct coverage at a selected pixel density. One byte per texel, conventional linear filtering, simple compositing. Good for small HUD text at native density. Upscaling a cached size can blur and large titles use more atlas area. A rotation or fractional position resamples the coverage. |
| Single-channel signed distance field | One channel can support a useful range of display scales and outline effects. Needs distance generation, padding for the field range and shader reconstruction. Roundoff at small sizes and sharp-corner errors make it a weaker first HUD choice. |
| Multi-channel signed distance field | Can retain sharp corners across a wider scale range. Needs edge coloring, linear-sampled RGB and more GPU storage, plus derivative/range-aware shader logic. Standard 8-bit storage can require RGBA8 on this backend. Spacing and small-text quality still need validation. |

Start with grayscale coverage, zero subpixel phase in the cache, continuous quad placement, and no hinting until small-size comparison shows a material problem. Keep outline layout stable across phase, zoom, hint and coverage changes. At redraw choose the effective physical pixels-per-em (ppem) from the prepared mapping. Overlay target = local em × object scale × OS scale. World target = local em × object scale × camera zoom × maximum physical pixels per reference unit, using the prepared content rectangle and reference extent. Rotation changes the projected axes without changing scale for a uniform transform. A maximum-axis policy conservatively handles tiny differences from rounded native viewport dimensions. Fit bars and clipping remain owned by the existing world pass. The overlay camera remains independent of the world camera and uses native client resolution. App-level UI scaling, if introduced, is a logical-size policy, separate from OS DPI and internal render resolution.

Use the smallest bucket at or above target in `[8, 10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128]`, clamped at the ends. Reject invalid scale inputs. The 18-unit overlay picks 18, 24 and 40 ppem at 1×, 1.25× and 2× DPI. World zoom within a bucket shares masks. The ppem cap trades sharpness for bounded cost at extreme zoom or title sizes. Convert the bitmap rectangle and bearing to local units by `local_em / bucket`, then apply the transform, with advances left untouched. Never reposition the logical label when a bucket changes. Check edge softness and phase at native sizes before claiming quality. A later SDF mode can change the private raster key and shader, with the same positioned layout and placement API. [Swash scaler](https://docs.rs/swash/0.2.10/swash/scale/index.html) · [Original MSDF implementation](https://github.com/Chlumsky/msdfgen)

## Renderer atlas, ordering and lifetime

Use private shared renderer atlas pages with `R8Unorm`, one mip, a linear clamp sampler and one zero-coverage guard texel around each stored mask. Upload the initialized guard with the bitmap and include the guard in the projected quad so bilinear coverage can taper outside the ink. UVs address this padded rectangle consistently with pixel centers. Start with append-only shelf packing, which has limited fragmentation management but stable addresses and simple rollback. Skyline packing can improve utilization if measured. General free lists, repacking, per-glyph LRU and texture arrays introduce identity/lifetime work and can wait.

Proposed limits are four lazily created 512 × 512 pages, 4,096 cache entries including empty-glyph records, individual bitmaps no larger than 256 × 256 padded, up to 64 new nonempty masks or 256 KiB of dirty texel payload per redraw, and a bounded glyph/work queue of 8,192 drawable glyphs per configured frame. Cap each layout at 16 KiB UTF-8, 64 lines and 4,096 positioned glyphs, checking shaping output as it is assembled. The 64-miss work bound should also count failed raster attempts, even when they produce no upload. Validate layout/caps before appending, and limit resize-triggered retries. Adjust constants against actual game fixtures after approval. These are separate from the app texture store's limits. Retain buffers with explicit caps and validate against device limits. Parsed backend internals, staging and allocator overhead need separate measurement.

Cache key is stable face identity including its index and resource generation, glyph ID, physical ppem and raster mode/settings. A future mode adds normalized variation coordinates or quantized subpixel phase when they affect the image. Color, label anchor, frame ID and world/HUD category do not affect an alpha mask. Unicode character keys would conflate fonts, contextual glyphs, ligatures, sizes and transform choices. Store empty ink metadata without reserving atlas pixels. A miss produces checked raster bytes and integer placement. Incremental uploads go through `Queue::write_texture` before encoding the pass and submit. Use tight checked rows with the correct texel format and avoid a source-texture upload for each occurrence. Direct queue writes and encoder copy commands have different row-pitch constraints. [wgpu texture copy layout](https://docs.rs/wgpu/30.0.2/wgpu/struct.TexelCopyBufferLayout.html)

| Page configuration | R8 payload | RGBA8 payload |
| --- | ---: | ---: |
| 512 × 512 | 256 KiB | 1 MiB |
| 4 × 512 × 512 | 1 MiB | 4 MiB |
| 1024 × 1024 | 1 MiB | 4 MiB |
| 4 × 1024 × 1024 | 4 MiB | 16 MiB |

These are width × height × texel bytes for base-level pixel payload, excluding driver allocation granularity, row padding, views/bind groups and upload scratch. An immutable RGBA8 atlas is adequate for a fixed prebuilt glyph set. Supporting cache misses as arbitrary updates through application textures would change their lifecycle and validation rules. Keep mutable pages private. Share the textured vertex buffer/layout and bind group schema where practical. Add a coverage pipeline or fragment entry point because the sprite shader samples RGBA and multiplies tint. The proposed mask output is `vec4(linear_tint.rgb, linear_tint.a * mask.r)` with the existing straight-source alpha blending. Its source RGB is multiplied by alpha exactly once in blending. For example, a red tint of alpha 0.5 and mask coverage 0.4 mixes red at 0.2 with destination RGB at 0.8. Coverage is linear, with no sRGB decode. Aim for an sRGB target as the engine already prefers. Check output on the supported target formats. A premultiplied shader would require the corresponding blend state. [Current sprite shader](../crates/engine/src/shaders/sprite_2d.wgsl)

Store layout plus anchor/tint/transform at the text command's ordered index. Resolve atlas placements at render preparation against the mapping actually used for that redraw. Extend batch identity with the coverage pipeline and page. Emit existing textured quads. Merge adjacent compatible draws within a layer, splitting when a sprite, primitive, atlas page or layer changes. Keep glyph order even within a single text command when page assignments alternate. Never sort translucent commands by atlas page. One label on one page normally costs one coverage batch. Each drawable glyph emits six 32-byte vertices with the current format, so a 32-glyph label adds 6,144 logical upload bytes before other geometry or buffer padding.

Retained commands and reusable layouts carry no atlas UVs or page handles. Rebuild frame-local vertices after a metrics change or cache miss. Publish a tile only after its upload is staged under the renderer's error policy. Preserve existing resident glyphs at capacity. Use a reserved fallback box or controlled omission on capacity failure, preserve advances, and report bounded diagnostic counters separately for exhaustion and pending fill. Retry only per the admission budget and avoid permanent-miss churn after a page pool is full. Initially pages are append-only until renderer shutdown, with a possible explicit whole-cache reset at a future safe frame boundary. Any later eviction must pin referenced placements through encoding and ensure queue-ordered replacement after prior submissions or use a fresh page generation. Device recovery can invalidate the atlas wholesale and regenerate from CPU layout/face snapshots. This path does not require offscreen rendering or changes to presentation picking.

## Workload costs and evidence

Parsing is a one-time bounded file and face operation. Layout cost follows text and shaping complexity, so hold one immutable layout for static labels. Recreate the numeric timer only when its visible value changes. That still shapes changing strings, while stable digits should become resident masks. Menus can keep layouts across frames, changing anchors and colors without reshaping. A moderate editor view increases layout count, distinct profiles, page switches and glyph working set, eventually motivating reuse of layout records, page eviction and broader text layout. Drive those changes with measured misses and draw runs.

Each cache hit is a CPU lookup followed by quad generation. A cold miss does outline scaling, rasterization, placement and a staged upload. GPU cost depends on vertex count, draw/bind boundaries and shaded pixels, including overdraw from glyph quads. Keep parse, shape, raster miss, cache hit, texel upload bytes/timing, geometry and render measurements separate. CPU queue submission timing cannot measure GPU execution.

The dependency-free model exercises synthetic rectangles with one-pixel padding and the proposed size buckets. A 120-frame static label reused all 960 glyph requests with zero modeled uploads. The 120 timer strings inserted 12 masks and reused 948 masks. Switching from 18 ppem to 24 and 40 added distinct cache entries. For the deliberately diverse input, the four-page cap rejected 360 of 1,024 requests while every later HUD glyph remained available. It demonstrates the mechanics and packing/fragmentation trade-off for the fixture. Actual font coverage, raster quality, CPU/GPU performance and application-scale occupancy remain unmeasured. [Model and counts](../experiments/text-rendering/README.md)

## 011D.2A.1 isolated font findings

The Noto Sans Regular 2.015 fixture confirmed the initial Latin and Norwegian contract with Swash 0.2.10. Swash reports descent as a positive magnitude for this face. The adapter should validate signed font-table metrics before Swash access and establish one Y-down normalization for shaped Y offsets and bitmap placement. In the measured path, an above-baseline bitmap has positive `Placement::top`, so the local quad's top is its glyph origin Y minus that value scaled by local em divided by raster ppem.

Use Swash's outline scaler with its re-exported Zeno mask builder. The probe checked the outline coordinates and complexity after scaling, queried mask dimensions with `inspect`, checked the padded budget and filled a bounded alpha buffer through `render_into`. The convenient Swash `Render` helper resizes its own output internally. Keep file and directory admission separate from glyph-time validation. Several malformed files produced an apparently valid raw face with unusable metrics or masks. The admitted malformed contour still failed outline extraction. This evidence supports the current application-controlled asset boundary and explicit glyph fallback.

The real HUD and menu scenarios across five raster buckets fit one 512 × 512 page and occupied 30.645% of its R8 payload in the model. Keep the proposed limits pending native evidence. The isolated approval includes a scoped exception for this Swash version's Unicode-derived data. Production adoption and any font redistribution remain separate owner decisions. [CPU probe and reproduction](../experiments/text-rendering/font-validation/README.md)
