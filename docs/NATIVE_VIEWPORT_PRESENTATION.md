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

`PresentationConfig` contains `visibility: Visibility2d`, `camera: Camera2d` and `background: Color`. Its default is legacy logical visibility with camera position (0,0), rotation zero and zoom 1. World origin appears at the client center. The default background is opaque black. The active panel is the whole client. Fit centers its reference extent and may leave bars, fixed height expands or contracts horizontal visibility, and legacy logical uses the window's logical extent with the configured camera.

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

## Preparation, bounds and resize

The native application observes physical size, scale and drawable state before configured updates/redraws and on window events. A changed observation invalidates the last-presented snapshot and advances the window-metrics generation. A monitor move that keeps the same size, scale and drawable state keeps the generation. Zero dimensions, minimization and occlusion suspend configured drawing. Native events still clear or preserve cursor state according to the original InputState contract.

The renderer checks actual client dimensions after acquiring a frame. It observes recovery dimensions before surface reconfiguration, and skips the acquired image if its dimensions disagree with the latest client observations. It prepares a new 011B mapping from the captured camera, policy and valid metrics. Invalid mappings, absent pixel coverage and viewport representations that fail the narrowing check suspend that redraw. The next drawable update can request a new redraw. The existing surface retry and device-error policy remains in effect.

The world pass uses the continuous physical viewport narrowed to f32 for wgpu and the mapping's integer pixel-center coverage as its scissor. Preparation rejects viewport edges whose f32 parameters move by more than 1/64 px or change the pixel-center coverage. It checks the sum of the narrowed origin and extent both before and after f32 rounding for the coverage test. Geometry divides by the captured effective reference extent in f64 before converting the resulting clip positions to f32. The overlay resets viewport and scissor to the entire attachment. GPU rasterization has its own subpixel and clip precision. Exact sample coverage of every user primitive at every edge is a distinct property from the integer scissor and mapping tests.

Fit fills its limiting axis exactly and computes the other axis as panel length times reference length divided by the limiting reference length. For 656 × 603 with an 800 × 600 reference, that gives a fitted height of 492 and continuous Y edges 55.5 and 547.5. The scissor covers rows 55 through 546. The same edges drive projection and the published inverse mapping. The order of operations preserves exact half-pixel edges where the product and quotient are representable. The renderer still rejects a genuine edge shift caused by narrowing.

## Presentation identity

`metrics()` exposes the most recently observed valid drawable metrics. `last_presented()` returns `Option<PresentedFrame>`; the value has `identity: PresentationIdentity` and `mapping: ViewportMapping`. There is no snapshot before the first successful configured frame. A changed camera under the same metrics can leave the last-presented mapping available until another image is successfully presented. Each successful present advances the frame ID. Skipped or failed acquisitions publish no ID. A prepared frame with stale metrics cannot publish. A successful submit and present refers to the application-side calls. Exact physical display timing depends on the compositor and monitor.

011C.2 owns event-time association, retention and picking routes. 011C.1 uses the existing logical input state and no event-to-frame history.

## Demo and owner checks

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox -- --viewport-demo
```

Use **1** for 800 × 600 fit, **2** for fixed height and **3** for configured legacy logical. Arrow keys move the camera, **Q/E** rotate, **Z/X** zoom and **R** resets it. Resize and rotate the view with a focus on the gold boundary and blue circle. The small overlay stays in the same client-logical position and may sit in the bar. The console prints size, DPI, reference extent, continuous rectangle, pixel scissor and presentation identity when these or the camera change. A bounded capture sequence can be enabled with `--viewport-demo --validation-sequence`. The sequence triggers at a 1281 × 720 physical client and exercises three policies and camera movement without relying on foreground keyboard permissions.

The production shared-texture benchmark accepts `--presented` with `--mode window --sprites shared`. It uses a 1280 × 720 fit reference, a centered unit-zoom camera and no overlay so the workload and physical projection match legacy at the controlled size. [Capture and timing procedures](../experiments/native-viewport/README.md)
