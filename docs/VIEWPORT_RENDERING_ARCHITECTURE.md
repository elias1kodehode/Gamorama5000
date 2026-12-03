# Viewport and rendering architecture

**011A proposal for owner review** · Baseline `7c73295d77ef83c84d21355ee5aebcaecdd699ae`, Windows, 2 December 2026.

## Recommendation

Give an application three controls: the world region its camera can see, the number of pixels used to draw that region, and the coordinate system of its UI. Prepare one immutable mapping from those choices and the actual window metrics. Give the renderer and input conversion the same mapping. For the first playable, a fixed-aspect view drawn directly into a physical surface rectangle is sufficient. An 800 × 600 arena can therefore keep its boundaries on a 16:9 monitor and still use the full pixel density available in its view. A low-resolution world and crisp menus require a different rendering path, with an intermediate world texture and a native overlay.

Preserve the existing full-window logical-pixel mode as the compatibility default. Propose fixed-aspect fit first and fixed-height expansion as the first alternative for games that want more horizontal visibility. Implement the pure calculations and picking contract before changing native presentation. Defer general render graphs, multi-window orchestration, automatic resolution adjustment and 3D until there is a consumer. The experiments, including their limits and measured results, are in [the experiment results](../experiments/viewport-rendering/RESULTS.md). The [implementation plan](VIEWPORT_RENDERING_IMPLEMENTATION_PLAN.md) identifies the first-playable gate.

## Current production contract

The application creates a winit window from a logical size request. On resume it constructs a surface-compatible adapter and renderer. It admits an update on a monotonic deadline, obtains the current physical size and scale factor, then starts a logical-sized `Draw2d` frame. A native redraw can occur without an update. Rendering re-reads physical size and scale, checks surface configuration and regenerates vertices for the retained commands at this newer logical size. Camera and transform state is captured at submission. A HUD position calculated by the application during the last update stays at its submitted coordinates until the next update. [Application lifecycle](../crates/engine/src/application.rs#L271) · [Current render path](../crates/engine/src/rendering.rs#L203) · [Drawing state](../crates/engine/src/drawing.rs#L40)

Native cursor motion is physical, bounded to the client area, converted to logical coordinates and stored as a latest position. Resize, DPI change, window movement and cursor departure invalidate that position. `InputState` has no association between a press edge and the location or camera visible at that edge. Combining a late mouse sample with a newly moved camera or a new letterbox rectangle can pick the wrong object. App update, redraw and event-time sampling currently have separate observations of the window. [Cursor and window events](../crates/engine/src/application.rs#L400) · [Input API](../crates/engine/src/input.rs#L105)

The renderer expands shapes and sprite corners on the CPU, emits clip-space positions in the existing packed vertex formats, preserves adjacent compatible batches, submits a command buffer, then presents. The whole client area supplies one aspect. Width and height normalize independently to NDC, but a logical square is still square because the native surface uses the same aspect. The direct path owns no sampled intermediate world image. Transform calculations can use f64, with f32 viewport dimensions and final vertices. Radius-based tessellation currently uses a logical-pixel error target. If level of detail is specified in physical or target pixels in a future mode, use the maximum projected axis scale for stretch and keep the existing 8–256 segment limits visible. Preserve the legacy quality rule in compatibility mode. [Geometry projection](../crates/engine/src/drawing/geometry.rs#L338) · [Renderer submission](../crates/engine/src/rendering.rs#L396) · [Full source trace](../experiments/viewport-rendering/PRODUCTION_PIPELINE.md)

For example, a 1200 × 900 physical window at 1.5× is 800 × 600 logical. An object translated to (130,80) with its camera at (100,80), zero angle and zoom 2 puts local origin at (460,300) logical, (+0.15,0) NDC and (690,450) client pixels. Native input there gives (460,300) logical. Inverting with the camera and viewport that drew the object returns (130,80). This is a continuous-coordinate derivation. Samples occupy pixel centers, and f32 upload can round the result.

## Spaces, units and ownership

| Space | Origin, axes, range and precision | Owner and conversions |
| --- | --- | --- |
| Physics | Game-defined world origin, meters, +Y up, counterclockwise radians, finite f64 | Physics world owns authoritative poses. Runtime presentation multiplies position/length by units per meter, negates Y and angle. |
| Game world | Arbitrary origin, world units, +X right, +Y down, clockwise radians, finite f64 for mapping | Application owns content and camera pose. World may be larger than every view. |
| Object local | Shape origin, distances in local units, downwards Y, finite | Draw command captures object scale, rotation and translation. A displacement omits translation. |
| Camera | Camera position is origin, rotated local axes, distances in world units before zoom | Pure camera math subtracts the center and applies inverse rotation. |
| Virtual viewport | Top-left of camera rectangle, reference units, X right and Y down. Visible domain can be a subset on fill | Pure mapping and `Camera2d` determine the extent. Keep continuous positions in f64. |
| Logical client | Top-left client corner, logical units, downwards Y, dimensions equal physical size / OS scale | Winit integration snapshots metrics. Existing pointer/HUD clients use this space. |
| Physical client | Same origin and axes, physical pixels, integer dimensions, continuous pointer positions | Native window owns extent. Proposed presentation snapshot owns the panel offset and content rectangle. |
| Render target | Top-left raster edge, texels, integer width and height, center of pixel i at i+0.5 | Renderer owns attachment. Mapping owns CPU-only dimensions. UVs run from edge 0 to edge 1. |
| NDC | X right, Y up, XY normally visible within [−1,1], depth in [0,1] for WebGPU, final f32 | Geometry/projection and pass viewport. Clipping discards outside fragments. |
| UI | Top-left of an explicit window or view anchor, UI units, Y down, half-open layout rectangles | UI layout chooses logical, reference or physical sizing plus user scale and margins. Hit testing uses the same layout. |
| Pointer | Native event supplies continuous client pixels. Capture window ID, metrics generation and event position | Input translation keeps the original event space. Routing derives logical, view, target and world points for the selected view. |

Use small concrete types at public conversion boundaries (physical point, logical point, pixel size and physical rectangle). A mapping snapshot with named conversion methods makes the view ID, dimensions and policy explicit. Fail construction for nonfinite input, degenerate extent, invalid zoom/scale or target-limit violations. Untagged pairs are adequate inside arithmetic or existing `Camera2d` APIs. A public type per axis, unit-generic matrix hierarchy and implicit mutable transform stack would add migration cost without solving which snapshot should be used.

## Forward and inverse mapping

Use component-wise multiplication and division below. Let the virtual camera rectangle have dimensions **E**, let **C** be the camera center, zoom **z > 0**, and let **R(a)** be the standard rotation matrix. With downward Y, a positive angle appears clockwise.

```text
world w       = translation + R(object_angle) × (object_scale × local)
camera q      = R(-camera_angle) × (w - C)
viewport v    = E/2 + z × q
client p      = O + v × S
target t      = v × T/E                 (full virtual image in a T-sized attachment)
ndc           = (2t.x/T.x - 1, 1 - 2t.y/T.y)
logical l     = p / dpi
inverse v     = (p - O) / S
inverse world = C + R(camera_angle) × ((v - E/2) / z)
```

**O** is the physical top-left corner of the virtual image, including any panel offset. **S** is its physical pixels per reference unit. **T** is internal raster size, independent of **E**. In direct rendering project through the physical *clipped destination* for the actual GPU viewport. In fill the virtual image can extend beyond the panel, including a negative O. Remap clip positions relative to the panel or crop UVs during composition. Keep the GPU viewport and integer scissor within the attachment. Direct and offscreen paths must give the same continuous client position for the same view.

For a panel at (40,20) of size 1280 × 720 and reference 800 × 600, fit gives S=(1.2,1.2), extent 960 × 720 and O=(200,20). Center (400,300) maps to (680,380), or (544,304) logical at 1.25× DPI. The same point is (160,120) in a 320 × 240 target. A click at (100,380) falls in the left bar. Fill instead gives S=(1.6,1.6), O=(40,−100) and visible reference Y of [75,525). Stretch gives S=(1.6,1.2). A reference circle becomes an ellipse only in that last policy.

Use half-open view and panel rectangles so shared borders belong to at most one sibling. Round only at rasterization or integer layout. For a floating content interval [a,b), eligible pixel centers i+0.5 give integer bounds [ceil(a−0.5),ceil(b−0.5)). Clamp those bounds to the attachment. Pixel-grid modes explicitly allocate integral destination rectangles and use the same rectangle for inverse mapping. Preserve continuous camera calculations even when a presentation mode snaps its output. Cropping, finite precision, sample quantization and clipping discard information. Picking inverts projected coordinates; it cannot recover an original texel color, occluded object or offscreen fragment from a framebuffer pixel.

## World visibility choices

Let P be available physical panel width/height, B the authored reference extent and a=P.w/P.h. Center each camera rectangle on the camera. The resulting visible world extent at zero rotation equals the visible virtual extent divided by z; rotation turns this rectangle in world space. A fixed arena may deliberately restrict camera movement or zoom in gameplay.

| Choice | E, S and visible area | Resize, input, UI and use |
| --- | --- | --- |
| Fixed-aspect fit | E=B, uniform S=min(P/B), center scaled B. Full reference extent visible. | Bars grow on mismatched axes. World picks reject bars. Anchor gameplay HUD inside content, or app menus to the whole window. Small implementation. Fixed arenas and fair competitive visibility. |
| Fixed-aspect fill | E=B, uniform S=max(P/B), center scaled B. Visible extent=P/S. | Crop top/bottom on wide screens, sides on narrow screens. Pick only surviving content. HUD belongs to a safe rect inside the panel. Useful for background art. Losing hazards at the edge makes this risky for arenas. Needs crop-aware projection. |
| Stretch | E=B, S=P/B independently. Full B visible. | No bars or crop. Invert each axis. Distorts shapes, line widths and perceived travel speed. Useful for designed distortion or tools. Low mapping cost. Keep UI on its own axes. |
| Fixed height / expand X | E=(B.h×a,B.h), uniform S=P.h/B.h. | More world at the sides on ultrawide, less in portrait. Full panel is pickable. Useful for exploration/platformers. Camera bounds, enemy activation and advantage from seeing farther require gameplay decisions. |
| Fixed width / expand Y | E=(B.w,B.w/a), uniform S=P.w/B.w. | More vertical world in portrait, less on ultrawide. Useful for vertical traversal. HUD anchors stay independent. Same mapping cost as fixed height. |
| Camera-defined | Caller chooses E, aspect and zoom. Compose with an explicit fit or crop to panel. Legacy mode takes E=P/dpi with one reference unit per logical pixel. | Useful for scene inspectors, explicit framing and application-controlled zoom. Do not infer how to reconcile conflicting aspects. More API choices. |

For an 800 × 600 base in a 2520 × 1080 window, fixed-height exposes 1400 × 600 before zoom. A 600 × 1000 portrait panel exposes 360 × 600. The same fixed arena with fit remains 800 × 600 in both. Define any gameplay advantage floor/ceiling in the camera or game policy. Resizing a window must never resize colliders or trigger gameplay based on render visibility by default.

### Independent policy combinations

| World policy | Native direct | Fixed sampled target | Relative sampled target | Independent UI |
| --- | --- | --- | --- | --- |
| Fit / camera-defined fit | Native content pixels, bars cleared separately | Sample full camera image into the fit rect. Strict integer scale requires a compatible target aspect and integer fit | Scale content pixel extent with a bounded factor | Window-logical UI or reference UI inside the content |
| Fill | Crop projection to panel | Crop corresponding UV subrectangle | Size for the visible crop or explicitly render the full virtual image | Panel-safe region, even when reference edges are invisible |
| Stretch | Independent viewport axes | Nonuniform composition intentional | Same distortion policy | Use a uniform UI scale unless UI intentionally stretches |
| Fixed height / fixed width | Whole panel | Choose a target matching the expanded aspect, or explicitly accept independent target-axis sampling density | Scale both active axes, limit the long dimension | Full-window HUD or per-view panels |
| Pixel-art integer fit | Direct is viable for grid-aligned sprites at exact magnification, with arbitrary world primitives still rasterized at surface density | Fixed internal canvas, integer physical rectangle, nearest composite | Dynamic target changes the pixel grid. Exclude this combination from the first strict pixel preset | Native text over world, or explicitly authored bitmap UI in target |

Native and relative targets require valid physical extent. A fixed target can remain allocated while minimized, within the budget, but rendering and picking suspend. Do not silently stretch an aspect-mismatched fixed image under an isotropic policy. The general mapping can rasterize virtual E into T with differing densities and undo that scale on composition. This preserves shape proportions continuously while giving unequal sampling quality. A strict square-pixel preset should reject this configuration. Dynamic resolution with feedback control needs timings and hysteresis and is deferred.

## Camera, window events and picking

Keep the existing camera math independent of window, GPU and native event types. A camera-owned viewport ties camera reuse to one target. A viewport containing a camera value works for a single view, but a mutable viewport shared by input and renderer can change between their operations. Prefer an application-supplied view description, prepared by integration against a window metrics snapshot. The description can be copied with camera parameters and a target-independent visible extent. The renderer consumes prepared state and alone owns GPU attachments. Existing per-command camera capture remains available in the legacy path. In a configured view, one explicit camera defines the pickable world. Extra per-command cameras would need a caller-selected mapping for picking.

Observe client physical size and scale from the same window at the start of prepare. Treat resize, scale, move, maximize, fullscreen transitions and restoration as opportunities to invalidate metrics, query again and coalesce redundant events. A size-change and scale-change event may arrive separately. Never combine an old pointer converted under scale 1.25 with a view prepared under 1.5. Reject nonpositive or nonfinite scale and suspend on zero extents. At tiny positive sizes expose a deterministic empty/too-small result if integer placement cannot fit. A resize changes the camera center in pixels while its world position remains fixed. Surface recovery can discover a newer size after acquisition failure. Reprepare from the recovered metrics before encoding.

Maintain **prepared** and **last successfully presented** snapshots per native window. Publish the latter only after successful submission and application-side presentation. This is a proxy for the last submitted image; compositor buffering prevents exact scanout knowledge. Hover or preview layout may opt into the prepared snapshot. For a press or release record its physical point, window and presentation generation at event time; use that generation and its camera for picking. Bound event/snapshot retention. If resize has invalidated the metrics, or a saved generation is no longer available, return unavailable and wait for a fresh match. The first frame also has no presented mapping. Latest cursor position and edge flags alone are insufficient for an editor click when the cursor moves again before update.

Route UI first by ownership and z-order, then select the topmost eligible view whose panel and visible content contain the point. Pointer capture during a drag belongs to its original control/view. Outside content, ordinary world picking returns no hit. An explicit unclipped coordinate is valuable for drag panning and gizmos. An explicit clamp can be valuable for sliders. Neither is the default action for a click in a bar. Retain separate outcomes for unavailable mapping, outside panel, in a bar, and inside. A panel-local UV can map to target texels for a texture tool even without a camera. Multiple windows require a window identity in each event and independent generations.

Two Windows displays were enumerated, with reported screen bounds 2560 × 1440 and 1920 × 1080. The production baseline window was 1280 × 720 physical and logical at scale 1, using the RTX 5070/Vulkan and Fifo. Windows reported driver 32.0.16.1074 and primary mode 143 Hz. Synthetic conversion at 1, 1.25, 1.5, 1.75 and 2 tests arithmetic. Actual monitor moves, DPI notifications and native limitations are reported with the experiment results. A high display refresh alone does not increase the engine's 60 Hz update cadence.

## Rendering and resource design

| Path | Passes and attachments | Uses and costs |
| --- | --- | --- |
| Direct surface | Clear surface to bar/background color. Draw world with bounded viewport/scissor, reset to UI viewport for overlay. A per-view clear inside a shared pass uses a rectangle draw because attachment load clear affects the whole attachment. | Zero world target bytes and no composite draw. Good first-playable path for fit and native output. Source-order batching remains within each layer. |
| Fixed intermediate | Render world into a single-sample color attachment, store it, then sample it in a surface pass with a fullscreen triangle or indexed-free quad limited to destination. | Predictable raster grid. One extra pass, sampled texture read and composite draw. Fixed target can survive window-only resize. Suitable for pixel art and thumbnails. |
| Variable intermediate | Recompute bounded target extent from visible destination pixels and requested scale. Stage replacement before switching generations. | Controls shading density, supports future post-processing. Size changes can cause allocation and driver synchronization. Coalesce resize bursts and count failed/skipped replacements. |
| Hybrid | Render world offscreen. Composite once and draw HUD at surface density in that same surface pass when compatible. | Crisp overlay independent of camera/target scale. Keep UI ordered after world. An additional UI texture/pass is justified only by independent effects, caching or embedding. |

Select a renderable sampleable color format supported by the actual device/adapter for the requested combination. A typical LDR choice is RGBA8 sRGB with `RENDER_ATTACHMENT | TEXTURE_BINDING`. Readback adds `COPY_SRC` only when needed. Surface usage can remain rendering-only. Use a non-comparison, clamp-to-edge sampler; nearest and linear composite samplers are separate from sprite asset samplers. Finish the world pass before sampling its target. Use one encoder/submission where practical. Immutable bind groups cache target view plus sampler. Track the surface format and match pipeline color attachments, rebuilding incompatible pipelines after reconfiguration.

The working shader color space is linear. An sRGB texture decodes RGB on sampling, a write to an sRGB attachment encodes it, and a second sample decodes it for composition. Alpha is linear. Perform a single appropriate transfer into the chosen output format, verify non-sRGB fallback with reference patches and the native surface color-space contract, and avoid an extra manual gamma step on sRGB. For the first path use opaque world clear and replacement composition. Ordinary world primitives/sprites supply straight alpha to the existing source-over blend. If later compositing a transparent world layer, source-over accumulated onto transparent black yields associated RGB. Use premultiplied-alpha composition, preserve transparent borders and test filtered translucent edges. Reapplying straight-alpha blending would darken edges. Filtering straight-alpha sprite artwork with arbitrary RGB under zero alpha is a separate asset concern. [Format and render-pass semantics](https://www.w3.org/TR/2026/CRD-webgpu-20261116/)

MSAA requires a supported color-format sample count, matching pipeline sample count and resolve support. Render to multisampled attachment plus a single-sample resolve texture for filtering. Depth/stencil attachments, if used, match target extent/sample count. Query capabilities before enabling them. Single-sample opaque LDR is the smallest first implementation. Future lighting, tonemapping and 3D post-processing may require linear float formats, additional attachment traffic and different output transforms. Those choices can remain inside renderer policy.

### Bounds and replacement

Keep surface/configuration, per-view target/view, sampler, bind group, composite pipeline, and future resolve/depth images in the renderer. The application holds validated settings and opaque owner-checked IDs only when persistent resources are exposed. Camera and mapping hold values and dimensions. Derive a target key from device generation, pixel extent, format, sample count and usage. Reuse resources while the key matches; a camera move or UI scale change alone needs no allocation. Drop the acquired surface frame before reconfiguration. On surface loss recreate/reconfigure the surface and recheck format, preserving still-compatible targets. Current device-loss policy is terminal. A future device recovery invalidates all device-owned handles together.

Check device limits, adapter format features, nonzero finite scaled size, checked integer conversion, checked byte multiplication/addition and a **separate presentation budget** before allocation. Include old and candidate targets, per-view counts, samples, depth, resolve and outstanding retirements at peak. The existing immutable texture budget is 256 MiB for up to 4096 registered images. It answers a different lifetime question. As an initial *proposal*, allow one internal color target and a 128 MiB aggregate presentation payload cap, subject to owner approval and platform experience. Reserve before creation, capture validation/OOM, and switch only after successful creation of textures, views and bindings. On recoverable failure keep the previous complete set if it can be correctly mapped, else skip/report once or fall back to direct only with caller authorization. Track retirement by submission completion for strict budget reuse. Wgpu retains GPU references while in flight; dropping an application handle alone cannot guarantee immediate driver reclamation. Avoid blocking the render loop on every resize.

| Pixel size | One RGBA8 target (bytes) | MiB | 4× color + single resolve (MiB) |
| --- | ---: | ---: | ---: |
| 320 × 180 | 230,400 | 0.22 | 1.10 |
| 640 × 360 | 921,600 | 0.88 | 4.39 |
| 800 × 600 | 1,920,000 | 1.83 | 9.16 |
| 1280 × 720 | 3,686,400 | 3.52 | 17.58 |
| 1920 × 1080 | 8,294,400 | 7.91 | 39.55 |
| 2560 × 1440 | 14,745,600 | 14.06 | 70.31 |
| 3840 × 2160 | 33,177,600 | 31.64 | 158.20 |

Payload estimates use width × height × 4 × samples and one mip. A matching depth32 attachment adds that many bytes per sample again. A 4K MSAA+resolve request alone exceeds the illustrative cap. Driver alignment, memory compression, swapchain images, staging buffers and backend overhead require separate observations.

## Pixel art and UI

Integer display of T inside panel P uses k=floor(min(P/T)). For k≥1 use k×T physical pixels and floor the centered origin to an integer. An odd leftover gives the extra pixel to the right/bottom. For 320 × 180 in 1281 × 721, k=4 and the extra column and row remain bars. Exact integer rectangles and nearest filtering preserve rendered target pixels. For k=0 require an explicit choice: suspend with `TooSmall`, allow fractional downscale with a specified filter, or crop at 1× with input clipped to the visible window. Recommend `TooSmall` as the strict preset default with a caller-supplied resize message. Fractional DPI is applied before choosing k in physical pixels.

Source-texel preservation additionally requires compatible source sampler, placement, rotation and magnification. Snapping sprite edges to the internal grid affects sprite motion; snapping just the composed image leaves subpixel camera rasterization in the world target. Camera snapping can stabilize a scrolling grid but causes stepped motion. Apply snapping after optional interpolation and only to presentation values. Native text and one-pixel HUD lines can snap independently in physical output pixels. Noninteger nearest scaling creates unequal texel runs; linear filtering smooths transitions and can blur pixel art. Downsampling detailed content may need proper prefiltering. A nearest sample alone cannot preserve all source texels when reducing resolution.

Anchor HUD elements to the active content or full logical client by explicit choice. Apply safe margins and user UI scale once. A logical 12-unit inset at 1.5× DPI and user scale 1.25 occupies 22.5 physical pixels. Pixel-align thin lines at layout/raster boundaries. Reference-scaled UI uses its own fit/reference mapping, with a separate inverse for menus. World labels use the world mapping, then optionally draw glyphs at native density at the projected anchor. Screen menus take input before the world beneath them. Use explicit world and overlay command ranges when opting into composition. The original `clear_camera()` continues to describe logical draws in legacy submission order; interpreting it as a UI-layer boundary would reorder existing translucent commands. A survival timer, currency counter and a few labeled menu/shop actions need text metrics, bounded layout, anchors, clipping and hit rectangles. A complete widget tree or third-party font library requires its own decision.

## Fixed stepping and drawing time

The runtime scheduler already reports the fractional remainder in billionths of a tick. A presentation adapter can retain two **committed** endpoints per live binding. After each successful tick, shift current to previous and capture the new pose. Given alpha = remainder / 1,000,000,000, display previous + alpha × (current − previous). Use shortest signed angular difference modulo 2π with an explicit deterministic half-turn tie. Very high angular velocity can make endpoints ambiguous; exact multi-turn reconstruction requires additional authored information. Convert Y and angle consistently once.

Latest-state presentation has minimal added latency but repeats positions on zero-tick frames. Interpolation costs up to roughly one tick of display delay relative to the continuous trajectory; it interpolates within known endpoints. Extrapolation predicts through the remainder, but impacts, collisions and input reversals can create overshoot. Application-controlled smoothing can serve camera follow or network correction with different lag. Keep authoritative queries, contacts and event publication on committed physics. None of these display modes edits an authoritative pose.

Keep capture in the runtime integration or a small optional adapter there; the core solver and ECS need no presentation dependencies. ECS presentation components are useful for discovery, but a copied component alone cannot validate body/entity ownership. Application-held pairs work for a few decorative objects, yet today's public callback is before the tick and the runtime publishes only after all ticks. A caller cannot reliably recover the penultimate committed pose after several ticks. A captured display pose also remains fixed across extra redraws of a retained command buffer. A separately approved draw opportunity or per-redraw pose binding is required for genuinely smoother high-refresh presentation.

On spawn, teleport or scene activation initialize both endpoints to the new pose. Remove history on despawn, owner mismatch, rebind or generation change. Freeze the last visible sample or explicitly display the current pose while paused. Reseed on resume to prevent a backwards jump. A paused manual step should display the newly committed pose. On step failure or budget discard, propose collapsing history to the most recent committed pose while preserving successful steps, accepted edits and their event publication. Keep the scheduler's recorded remainder. Resume interpolation when two new consecutive endpoints are available. On frequency or time-scale changes reset or explicitly translate the interpolation epoch. [Production scheduler](../crates/engine/src/physics/runtime/schedule.rs#L98) · [Production publication](../crates/engine/src/physics/runtime/mod.rs#L590) · [Godot interpolation precedent](https://docs.godotengine.org/en/stable/tutorials/physics/interpolation/using_physics_interpolation.html)

## Alternatives and dependency direction

| Architecture | Correctness and API | Cost, migration and growth |
| --- | --- | --- |
| A. Extend the existing logical viewport and camera | Small direct-render change. Reusing a single size for layout, view, picking and target makes DPI/crop semantics hard to test. | Cheap first fit, little extra memory. Separate UI, low-resolution art and panel picking would need another redesign. |
| B. Explicit pure mapping and view configuration | One shared inverse, owner-checked presentation generations and independent UI layout. Existing camera methods and run APIs can remain. Test numerical behavior headlessly. | Low migration risk with a legacy adapter. Direct output stays cheap. Offscreen functionality can be added at a measured seam. Recommended starting point. |
| C. Center presentation on render targets | A sampled canvas makes reference pixels and composite effects straightforward. Independent UI still needs a separate coordinate space. | Extra pass, reads, allocations, sampling and resize lifetime. Good opt-in implementation for low-res worlds, lighting and previews. Native full-resolution worlds gain little from a mandatory copy. |
| D. Generalized multi-view/render-destination framework | Could route multiple cameras, surfaces and panels consistently. More explicit description and resource lifetime semantics. | More setup and test combinations, scheduling, ownership and ordering questions during resize. Carry panel offset and identity now; defer general allocation and compositing until a second real view. |

```mermaid
flowchart TD
    Game["Game / editor"] --> App["Application integration"]
    App --> Map["Pure view mapping + Camera2d"]
    App --> Renderer["Renderer / target pool"]
    App --> Input["Input state"]
    App --> Runtime["Physics runtime / optional pose history"]
    Runtime --> ECS["ECS world"]
    Runtime --> Physics["Physics core"]
    Renderer --> Map
    Renderer --> GPU["wgpu"]
    Window["winit events"] --> App
```

Arrows for module dependencies point toward the consumed module; the final window arrow shows event delivery. Keep pure math below native window and renderer. Input can retain native-neutral physical/logical data and leave view selection with the application adapter. A profiling observer can consume plain preparation durations, pass counts, allocated bytes and target changes without importing a renderer from the mapping layer. Scene documents can describe reference extents without owning live devices. No production crate separation is necessary. [H005 findings](ARCHITECTURE_AUDIT.md)

A docked panel can supply a subrectangle of one window, its own camera, and a z-ordered input region. Split screens and minimaps can later supply more descriptors; composite views in application order. Independently clipped overlays support grids and gizmos. Render-to-texture enables preview thumbnails and game preview resolution selection. An opaque target reference would need device ownership, generation checks and protection against sampling an attachment being written. Multiple windows add distinct surfaces, input focus, presentation generations and possibly devices. Defer that resource model. A future 3D camera can use the same destination rect, target extent and input normalization; orthographic or perspective matrices, depth, near/far handling and inverse-projection picking rays belong to a 3D projection layer. A 2D pixel maps to a ray or depth-assisted point in perspective, so avoid a universal API promising one world point for all views.

## Proposed public surface

These sketches describe intended contracts and do not compile against the current engine. Place choices in an opt-in entry point. Keep legacy `run`, `run_profiled`, `run_with_textures` and existing drawing calls unchanged. Application initialization sets configuration and the renderer prepares resources once the native window exists. Give texture-enabled applications the same initialization borrow. A resize can publish new metrics without counting as an update.

```rust
struct PresentationConfig {
    visibility: Visibility2d,         // LegacyLogical, Fit { reference }, FixedHeight { height }
    resolution: WorldResolution,     // Native initially; later Fixed or Scale
    placement: Placement,            // Continuous, or IntegerFit { when_too_small }
    sampling: Sampling,              // nearest or linear when compositing
    ui: UiLayout,                    // units, anchor region, user scale
}

fn run_presented(
    window: WindowConfig,
    config: PresentationConfig,
    update: impl FnMut(Duration, &InputState, &mut PresentedFrame<'_>),
) -> Result<(), ApplicationError>;

impl ViewMapping {
    fn world_to_client(&self, world: WorldPoint) -> Option<PhysicalPoint>;
    fn pick(&self, client: PhysicalPoint) -> Pick2d;  // Outside, Bar, Inside, Unavailable
    fn target_position(&self, client: PhysicalPoint) -> Option<TargetPoint>;
    fn ui_position(&self, client: PhysicalPoint) -> Option<UiPoint>;
}
```

The frame can expose `metrics()` with physical size, logical size, scale and a generation, `last_presented()` for confirmed application-side presentation, and explicit world/overlay drawing scopes. Camera changes to future commands capture a value. Picking a retained image uses its captured camera. In the simple view API select one pick camera before recording world commands. Future event-latched picks use an explicit press record. An optional interpolation adapter consumes `ScheduleReport` and publishes a presentation sample independent of the window. The mapping layer never needs a physics world.

| Example application configuration | API intent |
| --- | --- |
| Fixed arena | `fit([800,600]).native().window_ui()`. Supply the camera centered on the arena, e.g. (400,300) for authored coordinates [0,800] × [0,600]. |
| Platformer or exploration | `fixed_height(600).native().content_ui()`. The camera follows the player and horizontal visibility follows the panel aspect. |
| Pixel art | `fit([320,180]).fixed_target([320,180]).integer_fit(TooSmall).nearest().window_ui()`. Explicit below-target outcome. |
| Native HUD over a low-res world | `fit([800,600]).fixed_target([400,300]).linear().window_ui().user_scale(1.25)`. Render world first, then timer at a logical corner. |
| Future scene panel | `view.in_panel(physical_rect).camera(editor_camera)`. Use panel-local input and a separate preview camera when needed. |

The physical arena dimensions, forces and collisions remain authored in meters. Choose an application-specific units-per-meter presentation scale. A decorative margin can consume the whole window, the 4:3 world rect or a reference UI border according to the art design. Coins and harpoons use authoritative positions and contacts, while a flashing HUD, survival timer, shop text and input routing use UI units. Window aspect must not change survival difficulty or the reach of the player. Lighting can use a later intermediate path if its visual design requires it. Authorizing the fit/picking API, strict below-target behavior, UI anchor defaults, transient budget and interpolation latency policy are distinct owner decisions.
