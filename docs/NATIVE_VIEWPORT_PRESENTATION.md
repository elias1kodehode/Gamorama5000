# Native viewport presentation

011C.1 adds opt-in direct rendering for one configured world view and one screen-space overlay. The existing application entry points continue drawing one full-client logical stream with their original per-command camera and alpha order.

## API

```rust
use std::time::Duration;
use gamorama5000_engine::{ApplicationError, InputState, TextureError, TextureRegistry, WindowConfig};
use gamorama5000_engine::presentation::{PresentationConfig, PresentationFrame};
use gamorama5000_engine::profiling::{ProfileControl, ProfileEvent};

fn run_presented(
    window: WindowConfig,
    settings: PresentationConfig,
    update: impl FnMut(Duration, &InputState, &mut PresentationFrame),
) -> Result<(), ApplicationError> { todo!() }

fn run_presented_with_textures<T>(
    window: WindowConfig,
    settings: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame),
) -> Result<(), ApplicationError> { todo!() }

// Exported by gamorama5000_engine::profiling with the profiling feature.
fn run_profiled_presented_with_textures<T>(
    window: WindowConfig,
    settings: PresentationConfig,
    initialize: impl FnOnce(&mut TextureRegistry<'_>) -> Result<T, TextureError>,
    update: impl FnMut(&mut T, Duration, &InputState, &mut PresentationFrame) -> ProfileControl,
    observe: impl FnMut(ProfileEvent) + 'static,
) -> Result<(), ApplicationError> { todo!() }
```

`PresentationConfig` contains `visibility: Visibility2d`, `camera: Camera2d` and `background: Color`. Its default is legacy logical visibility with camera position (0,0), rotation zero and zoom 1. World origin appears at the client center. The default background is opaque black, and the default panel is the whole client. Fit centers its reference extent and may leave bars, Fixed Height expands or contracts horizontal visibility, and Legacy Logical uses the panel's physical extent divided by the client scale factor.

```rust
use gamorama5000_engine::{Camera2d, Color, WindowConfig, run_presented};
use gamorama5000_engine::presentation::PresentationConfig;
use gamorama5000_engine::viewport::Visibility2d;

let settings = PresentationConfig {
    visibility: Visibility2d::Fit { reference: [800.0, 600.0] },
    camera: Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap(),
    ..Default::default()
};
run_presented(
    WindowConfig { title: "Fixed arena".into(), width: 1280, height: 720 },
    settings,
    |_, _, frame| {
        frame.world().fill_circle(400.0, 300.0, 42.0, Color::WHITE);
        frame.overlay().fill_rectangle(16.0, 16.0, 110.0, 12.0, Color::WHITE);
        if let Some(presented) = frame.last_presented() {
            let _visible_mapping = presented.mapping;
        }
    },
)?;
# Ok::<(), gamorama5000_engine::ApplicationError>(())
```

`world()` and `overlay()` borrow a `DrawLayer2d<'_>`. Each offers shape and sprite commands plus object-local transform changes. No per-command camera setters are available in these scopes. `set_view(visibility, camera)` replaces the settings for the whole retained world layer. `set_background(color)` sets the full-surface clear color, including bars. Settings persist, while geometry and transforms reset each update. The camera affects world shapes and sprites through the same reference extent. The overlay uses full-client logical coordinates from the latest observed scale, can draw in bars, and always composites after the world. A user can draw a world rectangle as the in-view background.

The two layers preserve submission order within their own command streams. Adjacent sprites sharing a texture stay in one batch within the same layer. Even identical textures require separate batches across the world/overlay boundary because viewport and scissor differ. The renderer prepares both CPU streams into its reusable buffers and issues one surface pass. Texture initialization uses the same constrained registry borrow and owner checks.

## Application-defined world panel

Call `set_world_panel(Some(PhysicalRect { origin, size }))` on
`PresentationFrame` or `PresentationDraw2d`. Both arrays use integral
physical pixels, measured from the top-left client edge with Y down.
`set_world_panel(None)` restores the full client. The setting persists
across updates and redraw command resets until replaced. The most recent
call supplies the panel for the next attempted presentation. In the split
API, update owns the layout policy and draw submits its chosen rectangle
using current `metrics()`. Update's frame is read-only in that API.
`PresentationConfig` and callback signatures are unchanged.

Choose the UI in client-logical units, then convert its anchoring edges to
physical pixels using the current `WindowMetrics`. Recompute on client size,
drawable state or DPI changes. For an app that reserves a right-hand rail,
the following uses a logical gutter of 16 and a rail allowance of 256.

```rust
use gamorama5000_engine::{Color, presentation::PresentationFrame};
use gamorama5000_engine::viewport::PhysicalRect;

fn display(frame: &mut PresentationFrame) {
    if let Some(metrics) = frame.metrics() {
        let [w, h] = metrics.physical_size();
        let g = (16.0 * metrics.scale_factor()).ceil() as u32;
        let rail = (256.0 * metrics.scale_factor()).ceil() as u32;
        frame.set_world_panel(Some(PhysicalRect {
            origin: [g, g],
            size: [w.saturating_sub(g.saturating_add(rail)), h.saturating_sub(g.saturating_mul(2))],
        }));
        frame.world().fill_circle(0.0, 0.0, 40.0, Color::WHITE);
        let [lw, lh] = metrics.logical_size();
        frame.overlay().fill_rectangle((lw as f32 - 236.0).max(0.0), 16.0, 220.0,
            (lh as f32 - 32.0).max(0.0), Color::rgba(0.03, 0.05, 0.09, 1.0));
    }
}
```

The selected rectangle must have positive extents and lie inside the
drawable client. The engine checks the panel, projection and pixel-center
coverage during preparation. An invalid rectangle or empty coverage skips
the redraw with `WorldRenderIssue::InvalidDestination`. A missing drawable
reports `DrawableUnavailable`. An accepted panel is never clamped or
replaced by the full client. Keep a keyboard recovery option when the
window can shrink far enough to lose the panel. Fit can give fractional
content edges inside the integral panel. The camera maps world coordinates
into that content, and the overlay keeps full-client logical coordinates
independent of the panel. [Fixed target and composition](OFFSCREEN_WORLD_RENDERING.md)

## Preparation, bounds and resize

The native application observes physical size, scale and drawable state before configured updates/redraws and on window events. A changed observation invalidates the last-presented snapshot and advances the window-metrics generation. A monitor move that keeps the same size, scale and drawable state keeps the generation. Zero dimensions, minimization and occlusion suspend configured drawing. Native events still clear or preserve cursor state according to the original InputState contract.

The renderer checks actual client dimensions after acquiring a frame. It observes recovery dimensions before surface reconfiguration, and skips the acquired image if its dimensions disagree with the latest client observations. It prepares a new 011B mapping from the captured camera, policy and valid metrics. Invalid mappings, absent pixel coverage and viewport representations that fail the narrowing check suspend that redraw. The next drawable update can request a new redraw. The existing surface retry and device-error policy remains in effect.

The world pass uses the continuous physical viewport narrowed to f32 for wgpu and the mapping's integer pixel-center coverage as its scissor. Preparation rejects viewport edges whose f32 parameters move by more than 1/64 px or change the pixel-center coverage. It checks the sum of the narrowed origin and extent both before and after f32 rounding for the coverage test. Geometry divides by the captured effective reference extent in f64 before converting the resulting clip positions to f32. The overlay resets viewport and scissor to the entire attachment. GPU rasterization has its own subpixel and clip precision. Exact sample coverage of every user primitive at every edge is a distinct property from the integer scissor and mapping tests.

Fit fills its limiting axis exactly and computes the other axis as panel length times reference length divided by the limiting reference length. For 656 × 603 with an 800 × 600 reference, that gives a fitted height of 492 and continuous Y edges 55.5 and 547.5. The scissor covers rows 55 through 546. The same edges drive projection and the published inverse mapping. The order of operations preserves exact half-pixel edges where the product and quotient are representable. The renderer still rejects a genuine edge shift caused by narrowing.

## Presentation identity

`metrics()` exposes the most recently observed valid drawable metrics. `last_presented()` returns `Option<PresentedFrame>` with an identity and mapping. There is no snapshot before the first successful configured frame. A changed camera or panel under the same metrics keeps the previous mapping until another successful presentation, using the same metrics generation. Each successful present advances the frame ID. Skipped or failed acquisitions publish no ID. A prepared frame with stale metrics cannot publish. A successful submit and present refers to the application-side calls. Exact physical display timing depends on the compositor and monitor.

## Presentation-aware pointer input

Configured callbacks receive both the original `&InputState` and the configured `&mut PresentationFrame`. The existing cursor accessor, held states and transition flags retain their original behavior. The frame adds `pointer()`, `pointer_button_events()` and `dropped_pointer_button_events()`. Legacy entry points allocate no presentation input storage and keep their existing callback signatures.

`PointerObservation` contains the physical client point directly observed in a native cursor-motion event. Its logical point divides by the scale sampled for the same event. Its metrics generation and optional motion-time presentation identity describe the original observation. A button event carries the last usable observed motion from the same metrics generation. Platforms need not deliver an independent cursor sample with each button. `position()` is empty when no usable motion is known. `presentation()` independently supplies the matching last successful snapshot at button time, if one exists. Its identity can be newer than the motion-time identity, for example when the camera moves beneath a stationary pointer.

```rust
let current = frame.last_presented();
if let Some(pointer) = frame.pointer() {
    let logical_overlay = pointer.logical();
    let hover = pointer.pick_in(current);
    // For explicitly unrestricted dragging through this same client's
    // matching view, use its raw physical point.
    let drag_point = current
        .filter(|view| view.identity.metrics_generation == pointer.metrics_generation())
        .and_then(|view| view.mapping.physical_to_world_unrestricted(pointer.physical()));
}

for event in frame.pointer_button_events() {
    if event.button == gamorama5000_engine::MouseButton::Left && event.pressed {
        let event_time_pick = event.pick();
        let event_frame_id = event.presentation().map(|view| view.identity.frame_id);
    }
}
let lost_transitions = frame.dropped_pointer_button_events();
```

Use a current snapshot returned by the same window for hover. Its generation must match the selected observation. A later camera can change that world point while the logical overlay coordinate stays fixed. For a click, use `event.pick()` or explicitly use `event.presentation()` with `event.position()` for unrestricted conversion. A press recorded against frame A still uses A after frame B presents, even when A and B share a metrics generation. An event observed without a snapshot keeps that absence permanently. If preparation or acquisition fails under unchanged metrics, the last successful frame remains the reference. An attempt following a metrics change publishes no snapshot until a present succeeds.

Ordinary picking returns `Inside { world }`, `Bar`, `OutsidePanel` or `Unavailable` using the same half-open bounds as the native mapping. Overlay controls can use client-logical coordinates in bars. A native motion outside the panel, such as one reported during a capture, can produce `OutsidePanel`. Missing motion after departure produces `Unavailable`. These operations return coordinates and frame context. Object queries, UI capture and routing are left to the application. The snapshot is the last successful application-side presentation at engine event receipt. Hardware timestamps, monitor scanout, compositor latency and click positions between cursor samples are outside this guarantee.

The live observation clears on changes of physical size, scale or drawable state, including known minimize/restore and occlusion transitions. Returning to earlier metrics creates a new generation. Window movement, focus transitions, entry and departure clear the live observation even if the view mapping remains current. A fresh motion while focused and drawable is required. Native motion and button handling observe current client size, scale and drawable state. A queued resize or DPI notification with an intermediate value also invalidates the old snapshot. A later valid motion can supply overlay coordinates before a new frame has presented.

The frame retains the first 64 actual button transitions in native observation order between updates, including multiple alternating transitions of one button. Each entry owns its optional immutable snapshot by value. Only the latest motion is retained. At capacity additional transitions increment a saturating loss count while legacy held and transition states continue to update. The borrowed slice and loss count reset after the update callback. Applications may copy individual records to keep them under their own lifetime policy. Focus loss clears the live observation, releases legacy held buttons and keeps observed events intact. Synthetic cleanup contributes no ordinary queued release. `InputState::focus_lost()` remains available as a cancellation signal.

Configured mode allocates one reusable event vector capped at 64 records, plus one inline observation. Cursor motion updates that single value and records only a presentation identity. Transitions copy at most one mapping into the vector. Neither action allocates per event. There is no retrospective search through presented frames.

## Demo and owner checks

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox -- --viewport-demo
```

Use **1** for 800 × 600 fit, **2** for fixed height and **3** for configured legacy logical. Arrow keys move the camera, **Q/E** rotate, **Z/X** zoom and **R** resets it. Resize and rotate the view with a focus on the gold boundary and blue circle. The small overlay stays in the same client-logical position and may sit in the bar. The console prints size, DPI, reference extent, continuous rectangle, pixel scissor and presentation identity when these or the camera change. A bounded capture sequence can be enabled with `--viewport-demo --validation-sequence`. The sequence triggers at a 1281 × 720 physical client and exercises three policies and camera movement without relying on foreground keyboard permissions.

The production shared-texture benchmark accepts `--presented` with `--mode window --sprites shared`. It uses a 1280 × 720 fit reference, a centered unit-zoom camera and no overlay so the workload and physical projection match legacy at the controlled size. [Capture and timing procedures](../experiments/native-viewport/README.md)

Move the mouse over world content to see a blue cross at the last presented mapping's picked point. Left click to place a persistent gold ring. The neutral overlay square follows client-logical motion and gains a slash in bars. A bar click reports `Bar` and leaves the gold ring in place. Hold a camera control with the cursor stationary. The ring moves with the world while the overlay square stays anchored. During a camera change the blue cross is drawn in the next frame using the last successfully displayed mapping, so it may briefly differ from the overlay. Check the console's press and release lines for the metrics generation, frame ID and pick result. After leaving the window, losing focus or resizing, move the mouse again to establish a usable position. Repeat on mixed-DPI displays if available.

The focused Windows trace can be reproduced on a desktop that grants the demo foreground focus using `python -B experiments/native-viewport/picking.py target/viewport-picking` after building the sandbox in release mode. Use a fresh output directory. The runner moves and restores the desktop cursor, addresses button messages to its own window and captures composited client pixels. Hardware pointer timing and mixed-DPI transitions need manual checks.
