# Fixed-resolution world rendering

Configured presentation defaults to Direct. Use a validated fixed target
to rasterize the world on a smaller grid while drawing the overlay at
native resolution. The application owns its settings. The renderer owns
the attachments, samplers and pipelines.

```rust
use gamorama5000_engine::{Camera2d, Color};
use gamorama5000_engine::presentation::{
    CompositePlacement, CompositeSampling, FixedWorldTarget, PresentationFrame,
    WorldRenderMode, WorldRenderSettingsError,
};
use gamorama5000_engine::viewport::Visibility2d;

fn use_half_resolution(
    frame: &mut PresentationFrame,
    camera: Camera2d,
) -> Result<(), WorldRenderSettingsError> {
    frame.set_view(Visibility2d::Fit { reference: [800.0, 600.0] }, camera);
    let target = FixedWorldTarget::new(
        [400, 300],
        CompositeSampling::Nearest,
        CompositePlacement::ContinuousFit,
        Color::rgba(0.035, 0.065, 0.110, 1.0),
    )?;
    frame.set_world_rendering(WorldRenderMode::Fixed(target))
}
```

`set_world_rendering` applies at the next redraw of the retained
commands. Invalid settings leave the accepted mode intact. Existing
`PresentationConfig`, `set_view`, `world`, `overlay` and run entry
points keep their signatures. The setter works independently of the
optional text feature. A subsequent `set_view` that makes the fixed
mode incompatible suspends presentation until the settings agree.
Set the destination separately with `set_world_panel(Some(rect))`, or
use `None` for the full client. This rectangle is in physical client
pixels. It chooses the placement region and leaves the fixed target's
dimensions in texels. Validation and persistence match the [native panel
contract](NATIVE_VIEWPORT_PRESENTATION.md#application-defined-world-panel).

## Placement, input and color

Fixed mode requires `Fit` and equal finite positive reference units per
target texel on both axes. The target affects raster density while the
camera, visible reference and world coordinates stay the same. Legacy
logical and fixed-height visibility use Direct.

| Placement | Sampling | Result |
| --- | --- | --- |
| `ContinuousFit` | Nearest or linear | The same continuous destination as Direct. Fractional upscaling and downscaling are available. |
| `IntegerFit` | Nearest | Largest positive integer magnification that fits the physical panel. Floor the centered origin and leave leftover odd pixels on the right or bottom. Report `TooSmall` when the target cannot fit. |

The integer mapping preserves the outer panel. Pixels inside the panel
and outside the snapped content remain bars. A pixel outside the selected
panel is `OutsidePanel` even if it is inside the native client. A successful mapping
shares its destination with the composite viewport, pixel-center scissor,
world picking, and content-relative UI. Inverse picking stays continuous.
Nearest magnification repeats rendered texels at integral placement.
Camera motion, rotation and sprite filtering still affect the rendered
source grid.

The world pass clears a single-sample, single-mip `Rgba8UnormSrgb`
attachment with opaque alpha. World primitives, sprites and text retain
the normal linear-light straight-alpha source-over blending. The composite
samples the sRGB attachment into linear RGB and replaces the destination.
The sRGB surface encodes the output. The surface pass clears the bars
and draws the overlay after the composite. Both passes use one encoder and
submission. Direct draws the existing batches in its single surface pass.
Fixed mode checks adapter and device attachment, blend and sampling support
and requires an sRGB surface. The existing non-sRGB Direct path keeps its
prior behavior.

World text chooses its ppem bucket from the internal attachment density,
object scale and camera zoom. Overlay text uses the client scale. Both
passes share glyph state and redraw budgets, and neither changes logical
layout metrics. Overlay UI stays in native client-logical coordinates.

## Allocation and skips

Target textures use `RENDER_ATTACHMENT | TEXTURE_BINDING` with one mip,
sample and layer. Maximum extent is 4096 per axis, further constrained
by the device. The renderer accounts for one active target plus one
candidate or retired target under a 128 MiB raw payload cap. Each texel
accounts for four bytes. Two maximum-size targets reserve the full cap.
Driver memory, row or allocation alignment, staging, texture metadata,
surface images, immutable assets and the glyph atlas are separate.

Camera, panel placement or size, viewport size, overlay changes and composite filtering reuse a
compatible target. A replacement is staged with both sampler bindings
and compatible pipelines. An unsuccessful candidate leaves the previous
target intact. After publication the old slot is charged until the
renderer observes the queue completion callback registered after its
last submitted use. While the retired slot is occupied the active key
can draw and a different key is deferred. Nonblocking polls drive
retirement. Candidate creation and GPU error-scope resolution add CPU cost
on changes. Selecting Direct uses the surface path immediately and
schedules the unused attachment for retirement as soon as the slot is free.

`world_render_report()` exposes the most recent configured redraw attempt,
its mode, continuous requested and actual displayed destination, and
attachment statistics. `active_bytes` and `retired_bytes` are live raw
payload, including an unused target awaiting a retirement slot.
`peak_reserved_bytes` includes a candidate reservation even on failure.
Allocation, reuse, replacement, retirement, completion, rejection and skip
counts are cumulative for the renderer. Reuse counts compatible
pre-acquisition checks. The last-use ordinals count offscreen submissions
and identify the retirement's final use. The profiling API measures CPU
stage time, vertex and batch counts, render passes and composite draws.

Fixed policy checks and recoverable allocation skips run before
swapchain acquisition. This permits keyboard recovery after arbitrarily
many skipped redraws. A permanent graphics rejection is remembered for
the same size and surface-format context. A changed eligible request
or a redraw in Direct clears it. An occupied retirement slot allows a
later retry when completion is observed. A skipped redraw submits no
replacement image and publishes no new successful world mapping. An
earlier successful snapshot follows the existing surface and metrics
validity rules. Recorded pointer events keep their original snapshots.
Device loss follows the existing terminal policy.

## Owner smoke test

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --offscreen-demo
```

- Press **1** for Direct, **2** for 800 × 600, **3** for 400 × 300, and
  **4** for 200 × 150. Press **N** or **L** to compare continuous nearest
  and linear sampling. **I** selects strict nearest integer fit.
- Inspect the checker, overlap patches, thin lines and world label.
  The native HUD retains its density. Use the arrows to pan, **Q/E**
  to rotate, **Z/X** to zoom, and **R** to reset the camera.
- Click the arena to place a marker. Open **Menu** and try another world
  click. Close the modal and verify that the click left the marker in
  place.
- Resize with a fixed target selected and check the allocation count.
  If integer fit reports an unusable client, press **1** for Direct
  or **N** to allow fractional fit. **V** toggles an incompatible
  fixed-height policy for a recovery check. Press **V** again or **1**
  to recover.

The native and measurement procedures, environment and results are in the
validation guide. [Reproduction and performance](../experiments/native-offscreen/README.md)
