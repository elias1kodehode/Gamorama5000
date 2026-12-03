# Architecture

Gamorama5000 is a general-purpose game engine written in Rust. Development starts
with 2D on Windows and will expand to 3D. The design aims to keep the engine
modular, maintainable, and performance-conscious while preserving cross-platform
compatibility wherever practical.

## Current workspace

| Package | Directory | Responsibility |
| --- | --- | --- |
| `gamorama5000-engine` | `crates/engine/` | Reusable library that owns the native window, event loop, timing, input state, 2D renderer and production ECS. |
| `gamorama5000-sandbox` | `sandbox/` | Executable that demonstrates drawing primitives, drives a movable rectangle and cursor line, and reports update timing and input. |
| `gamorama5000-benchmark` | `benchmark/` | Executable that measures the existing 2D drawing and rendering paths with reproducible workloads. |
| `gamorama5000-ecs-experiment` | `experiments/ecs/` | Independent entity contract, reference model and comparison harness for the ECS architecture study. |

The root Cargo manifest groups these packages in a virtual workspace. The
sandbox and rendering benchmark depend on the local engine crate. The engine
owns the direct dependencies on winit, wgpu, and pollster. The ECS experiment
has no dependencies and no runtime callers in the workspace.
[Historical ECS comparison protocol](../experiments/ecs/PROTOCOL.md) ·
[ECS comparison protocol 2](../experiments/ecs/PROTOCOL_V2.md)

## Window and application lifecycle

The pure `viewport` module provides immutable view projection and picking for
legacy logical, fixed-aspect fit and fixed-height views. Applications supply
physical client metrics and a camera value. The module provides continuous
content bounds and pixel-center coverage. The opt-in presentation entry points
use the mapping for a native world viewport and full-client logical overlay.
The configured frame associates observed pointer transitions with a bounded
queue of immutable presented snapshots. InputState continues using its
existing logical client coordinates and remains independent of presentation.
[Viewport mapping](VIEWPORT_MAPPING.md) · [Native presentation](NATIVE_VIEWPORT_PRESENTATION.md)

Applications supply a `WindowConfig` with a title and a requested width and
height in logical pixels. These dimensions describe the client area, excluding
the title bar and borders. Display scaling and platform constraints determine
the resulting physical dimensions. The sandbox requests `Gamorama5000 Sandbox`
and 1280 × 720 logical pixels.

An application calls `run(config, update)` once per process on its main thread.
The engine starts the event loop and creates a single resizable window when
winit calls `resumed`. The operating system handles the native window controls.
A close request stops updates and tells the loop to exit, after which `run`
returns `Ok(())`. `ApplicationError` distinguishes failures in window or event
loop setup and event loop execution. Graphics errors use
`ApplicationError::GraphicsInitialization(String)` during startup and
`ApplicationError::Rendering(String)` while running.

Native window and graphics types stay internal to the engine. The application
callback receives elapsed time, a read-only input view, and mutable access to
the 2D drawing interface for the duration of the update.

## Game loop and timing

The update callback accepts a standard-library `Duration`, a shared
`&InputState`, and an exclusive `&mut Draw2d`. The `FnMut` bound allows repeated
calls and lets the closure mutate captured application state. The callback
runs on the same thread as window events, so long updates can delay work on
that thread.

The engine targets 60 updates per second using monotonic `Instant` values. It
schedules the first update one interval after the window and renderer are
ready. In winit's `about_to_wait` callback, it checks the current time and runs
at most one update when the deadline is due. Between updates, the event loop
uses `WaitUntil` to sleep until an event or the next deadline.

The engine measures elapsed time from the preceding update start, or from
startup readiness for the first update. It caps the callback's delta at 100 ms.
The schedule advances from the preceding deadline during normal operation.
When the following deadline is already due, including after a long callback,
the engine drops missed updates and sets a new deadline one interval from the
current time.
The sandbox computes updates per second using actual elapsed time and
averages the delta values delivered to the callback.

## Input state

The application integration handles native events for the retained window and
translates them to engine `Key` and `MouseButton` values. The `input.rs` module
stores state independently of winit. The engine owns its mutation and lends
the update callback a read-only view.

| Query | Meaning |
| --- | --- |
| `is_key_down`, `is_mouse_button_down` | The key or button is held at the start of the update. |
| `is_key_pressed`, `is_mouse_button_pressed` | A press arrived since the previous update. |
| `is_key_released`, `is_mouse_button_released` | A release arrived since the previous update, including a release recorded on focus loss. |
| `cursor_position` | The latest valid client-area position as `Option<(f64, f64)>`. |

Pressed and released states accumulate between updates, so both queries may
return `true` for a quick tap. These states clear after the callback, and held
states persist. Native input events leave the update deadline in place.

Keys identify physical positions. The mapping covers the A–Z letter positions,
top-row digits, arrows, Space, Escape, Enter, Tab, Backspace, left and right
Shift, Control, Alt, and Super, and F1–F12. Unsupported positions such as Numpad
Enter are ignored. Operating-system repeats and synthetic keyboard events
are ignored. On focus loss, all held keys and buttons become released, and
pending transitions stay available for the next update. New gameplay presses
are ignored until focus returns.

Mouse buttons include left, right, middle, back, forward, and other numbered
buttons reported by the windowing system.

Cursor coordinates are logical pixels relative to the top-left corner of the
client area. X increases to the right and Y increases downward. The position
is unavailable before the first valid move, outside the client area, and
after a window move, resize, or scale-factor change until a fresh move event
supplies a valid position. Cursor motion can update the position while the
window is unfocused when the operating system delivers a move event.

## 2D drawing and frame lifecycle

The engine clears the drawing collection at the start of each application
update and sets the clear color to opaque black. The application uses `Draw2d`
to query the viewport, set a clear color, and submit filled shapes, outlines,
and lines. The `drawing.rs` module stores these commands with logical positions
and colors in submission order. The engine retains the latest completed scene
for native redraws. The sandbox owns the scene geometry, the cursor-directed
line, and the rectangle's movement. It normalizes the input direction before
multiplying its speed by elapsed time, so diagonal movement covers the same
distance as movement along one axis.

The default geometry uses the same logical pixels as cursor input, with the origin at
the client area's top left, positive X to the right, and positive Y downward.
At redraw time, CPU geometry generation expands the commands into triangles
and maps their vertex positions into normalized device coordinates using the
current logical width and height. The top-left corner maps to
`(-1, 1)` and the bottom-right corner to `(1, -1)`. Surface configuration uses
physical client dimensions. Keeping the latest geometry in logical coordinates
lets a resize redraw at the new viewport size while preserving logical shape
dimensions, even before another update runs.

### 2D coordinate spaces

| Space | Meaning |
| --- | --- |
| Local | Coordinates, dimensions, and strokes relative to an object's origin. |
| World | Shared coordinates after the object transform. Resizing has no effect on world positions. |
| Logical screen | Client coordinates after the camera or direct screen transform. The origin is the top left. Cursor positions use this space. |
| Physical surface | Actual drawable pixels. Window scale and logical dimensions determine this size. |
| Normalized device coordinates | GPU coordinates after projection. X spans −1 to 1 and the logical Y axis is inverted. |

Positive X points right and positive Y points down in local, world, and
logical screen space. Positive rotations are clockwise. `Transform2d`
represents its linear part as two `f64` coefficients equivalent to
multiplication by a complex number. A point is scaled and rotated before
translation. A displacement uses only the linear part.
`parent.compose(child)` applies the child first.

`Camera2d` subtracts its world position, applies its inverse rotation,
multiplies by zoom, and adds half the logical viewport size. The inverse
conversion subtracts that viewport center, divides by zoom, rotates and
adds back the world position. At zoom 1, a world unit has the length of
one logical pixel. Camera state holds no window dimensions.

Draws capture object and camera values in consecutive command ranges.
Adjacent commands using the same state share the range. The state
vector retains capacity across updates and untouched screen-space draws
use only the original command stream. At update start, the active
transform is identity and the camera is absent. At redraw, each range
combines object and camera coefficients using the current viewport. Any
screen overlay can be submitted after clearing the camera and resetting
the object transform. Primitives and sprites share this state model.

Construction and conversions reject non-finite inputs, nonpositive scales,
zoom and viewports, and unrepresentable results. Coefficients and
intermediate positions use `f64`, while primitive inputs and GPU positions
use `f32`. Extreme coordinate magnitudes and zoom factors can exceed
available precision or range. An invalid projected point discards the
entire shape and a nonrepresentable range transform skips its commands.

Applications can compose transforms for their own parent-child relationships.
Future scene systems can supply those transforms and camera values through
the same drawing boundary. A future projection implementation can be
evaluated against the current CPU and batch measurements.

A completed update requests a redraw while the window is drawable. The engine
also requests redraws after startup, resize, a display scale change, or the end
of reported occlusion. Rendering runs on `RedrawRequested` with the retained
scene. The update callback and input transition clearing run on the existing
update deadline. The renderer counts frames after submission and presentation
calls complete without a reported error. Its rate measures the application
side of presentation. Wgpu does not provide per-frame compositor or display
feedback. The sandbox counts updates independently.

## Drawing primitives

The private `drawing/geometry.rs` module expands each shape into the same
triangle list in submission order. A filled circle triangulates a fan around
its center. An outlined circle uses the specified radius as its outer radius
and subtracts the thickness for its inner radius. Two triangles per segment
connect the corresponding inner and outer points. Both radii use the same
angles and the final segment reuses the first points to close each loop.
Thickness at least equal to the radius uses the filled-circle geometry.

The circle segment count uses the logical screen radius after object scaling
and camera zoom. It targets a maximum deviation of 0.25 logical pixels
between an arc and its chord. For radius `r` and `n` equal segments, the
deviation is `2r × sin²(π / (2n))`. Inverting this in `f64` gives a half-angle
of `2 × asin(sqrt(min(1, 0.25 / (2r))))`. The sine form stays accurate when the
angle is small. The geometry module rounds `π / half-angle` up and clamps it
to 8–256 segments. Very large circles can exceed the target at the segment cap,
and DPI scaling increases the deviation in physical pixels. Edges use the
existing single-sample triangle rasterizer.

A rectangle outline uses full-width top and bottom strips, with left and right
strips between them. Their triangle interiors are disjoint, so a translucent
stroke blends once at the corners. The outline becomes a fill when the stroke
consumes the interior. For a line with endpoint difference `[dx, dy]`, the
unit perpendicular is `[-dy, dx] / hypot(dx, dy)`. Offsetting each endpoint by
half the thickness in both perpendicular directions gives four corners. Those
corners form two triangles with flat caps at the given endpoints.

Non-finite inputs, invalid sizes, and zero-length lines are skipped. Wider
intermediate calculations help keep geometry finite at extreme input values.
The geometry module appends directly to the reusable CPU vertex vector and
removes any partial shape if one of its vertices cannot be represented safely.
Untextured primitives share the same shader, vertex format, and GPU buffer.

Each `Draw2d` instance lazily caches intermediate unit-circle directions by
segment count. Fills and rings share these directions across frames. The first
projected rim points close the final segment exactly. Positions, radii, colors
and projection are evaluated for each command and viewport.

## GPU initialization and rendering

The engine shares one `Arc<Window>` between application state and the wgpu
surface. The owned window handle lets wgpu's safe surface constructor keep the
native window alive for as long as it needs it. The private renderer chooses a
graphics adapter compatible with the surface, requests a device and command
queue, and creates the render pipeline. Pollster waits for asynchronous GPU
setup inside the synchronous startup handler. The renderer implementation is
in `rendering.rs` and its shader is `shaders/geometry_2d.wgsl`.
[wgpu API](https://docs.rs/wgpu/30.0.2/wgpu/) · [pollster API](https://docs.rs/pollster/1.0.3/pollster/)

The renderer packs each vertex as six four-byte arrays in X, Y, R, G, B, A
order. It reuses a vector of the packed records and flattens a borrowed slice
of that vector to a contiguous byte view. The renderer uploads that view to
one reusable GPU vertex buffer. The buffer
grows geometrically as needed, up to the device limit. The vertex shader reads
the position and color attributes and the fragment shader writes the
interpolated color. An untextured frame clears the surface and draws all
nonempty geometry in one call before submission and presentation.
[WGSL specification](https://gpuweb.github.io/gpuweb/wgsl/)

`Color::rgba` takes normalized linear-light RGB in the sRGB gamut and straight
alpha. Each channel is clamped from 0 to 1, with NaN mapped to zero. Color
values blend using standard source-over blending in submission order. The
renderer premultiplies the clear color for the blend target and uses the
surface's default alpha compositing mode for presentation. It prefers an sRGB
surface format for output encoding and uses an available linear format when
sRGB is unavailable. The linear fallback can change displayed brightness on a
compositor that expects encoded sRGB.
[wgpu surface color spaces](https://docs.rs/wgpu/30.0.2/wgpu/#surface-color-spaces-and-hdr-output)

The surface uses the latest physical client size, and changes are applied on
the next drawable redraw. Zero dimensions skip configuration and drawing.
The engine skips drawing while the window is minimized or occluded. Surface
configuration uses adapter-supported settings and rebuilds the pipeline if the
target format changes.

An outdated surface is reconfigured and a lost surface is recreated when its
device is still usable. Both recovery paths attempt acquisition once more in
the same redraw. The renderer presents a suboptimal texture and refreshes the
configuration on a later redraw. Timeouts and repeated outdated acquisitions
skip the current frame, with the next attempt paced by the normal update
deadline while the window is drawable. If reconfiguration reveals a lost
surface, the renderer replaces it and resumes acquisition on a later redraw.
An occluded acquisition skips drawing. Surface loss after recreation,
validation failure, or a captured device error stops the event loop and
returns a rendering error.

## Immutable textures and sprites

`run_with_textures` lends a `TextureRegistry` to the initializer after
device creation. The initializer's returned state is available mutably
to each update. The renderer owns textures and bind groups for the whole
application. A `TextureHandle` is a copyable opaque value containing an
application identity, texture index, and dimensions. The identity rejects
handles from other applications. Retained submissions resolve their
handles against the same store. Resize, minimize and surface recreation
keep the device and texture store. A surface format change rebuilds the
pipelines against the existing texture bind-group layout.

`create_rgba8` validates device dimension limits, checks row and image
size arithmetic and exact byte length, and caps the application at 4,096
textures and 256 MiB of RGBA8 payload. Device error scopes capture creation
and upload errors. `Queue::write_texture` accepts a tight width × 4 byte
stride, including narrow or odd widths. The 256-byte alignment used for
encoder buffer-to-texture copies is unnecessary here. Each immutable
texture uses one `Rgba8UnormSrgb` mip level. The store shares a nearest and
a linear sampler with clamp-to-edge addressing.

Divide source X edges by image width and Y edges by height to get UVs.
The top-left UV is (0, 0), with V increasing down. Two triangles cover
the destination quad. Each corner uses the captured object and camera
state with the current redraw viewport. UVs stay attached to the corners.

The sprite shader samples linear RGB from the sRGB texture. It multiplies
RGB by the linear tint and straight alpha by tint opacity. Source-over
blending preserves earlier layers at transparent texels. Linear sampling
can mix colors from neighboring atlas cells and transparent texels.
Repeated-edge padding and edge-colored transparent pixels can help.

The sprite stream stores position XY, UV and tint RGBA in 32 bytes per
vertex. The primitive stream retains its 24-byte records and serializer.
Mixed redraws merge primitive and sprite submissions by command index
alongside drawing-state spans. Consecutive compatible geometry coalesces.
Changing pipeline or texture starts another batch. Filtering belongs to
the texture. Source region, transform and tint are vertex data and do not
force a split. One render pass consumes the ordered batch list and reused
vertex buffers. The primitive-only path bypasses mixed batch construction.

Image decoders can supply RGBA8 pixels through the current registration
interface if approved. A later asset manager can add scene-specific
lifetimes, decoding, and other upload policies.

## Rendering benchmark

The benchmark crate depends on the engine with its opt-in `profiling` feature.
CPU mode reuses the production `Draw2d` command collection, geometry expansion,
and vertex encoder with a fixed logical viewport. Window mode measures the
normal deadline-based update and native redraw paths from the application
thread. The engine exposes measurements to a benchmark observer through the
feature, and the benchmark owns workload generation, bounded samples,
statistics, and report output. Native reports track planned termination,
measured update and presentation samples, and controlled-comparison validity
independently. [Benchmark methodology](BENCHMARKING.md)

## Entity component system

The production ECS stores entities in archetypes with contiguous typed
columns. It supports tuple spawning, point access, structural migration,
despawn, typed callback queries and explicitly flushed deferred commands. Query preparation
resolves runtime component IDs once and binds typed columns per matching
archetype. The subsystem is independent of the window, input, timing and
renderer. The application owns command buffers and chooses when to apply them.
[Production ECS architecture](ECS_ARCHITECTURE.md)

### Particle sandbox frame flow

The sandbox owns a World and defines Position, Velocity, Appearance, Age
and a half-life marker. Its movement and lifetime functions can also run
in a headless test. The window and event loop provide input and elapsed
time. The sandbox decides how to move components, defer structural edits
and draw the resulting entities.

```mermaid
flowchart TD
    A["Engine callback: input and delta time"] --> B["Sandbox controls and camera"]
    B --> C["Sandbox movement and lifetime queries"]
    C --> D["Queue spawns, despawns and marker insertions"]
    D --> E["Explicit flush, inspect each outcome"]
    E --> F["Read renderable rows, submit draw commands"]
    F --> G["On redraw, engine expands, batches and uploads geometry"]
    G --> H["Submit graphics work and present"]
```

The renderer consumes draw commands through its existing API. Physics,
scheduling and scene management remain separate future systems. The demo
reports simulation, flush and drawing submission as CPU phases, alongside
the engine's optional CPU redraw measurements. [Production baseline](ECS_BASELINE.md)

## Authored scenes and runtime instances

The `scene` module separates authored documents from runtime instances.
Documents enforce scene-local IDs, a persistent last-issued ID, stable keys,
nonzero schema versions and collection limits. Checked documents keep
records in canonical order. The application owns opaque payloads through
the document. Typed scene codecs validate supported schemas and provide
the ECS reconstruction boundary.

`instantiate` preflights every schema, creates a fresh World, reserves
bindings and registers component types. It creates all runtime entities
before decoding and inserting components, so references can resolve
forward, backward, cyclically or to empty authored rows. The completed
`SceneInstance` owns the World and a sorted forward mapping. Public
lookup confirms that the original handle remains live. The application
validates its resources and controls activation and reset.

The optional `scene-json` feature adds strict version-1 reading,
deterministic authored output and adjacent temporary-file replacement.
It works with the same checked document and codec APIs. Saving receives
the authored document directly, so simulation mutations stay in its
runtime instance. The selectable sandbox arena is the first application
of this boundary. It stages and validates candidates before swapping
live state, keeps the accepted authored document for reset and save,
and retains its camera and texture resources across reconstruction.
[Scene architecture](SCENE_ARCHITECTURE.md)

## Assets and audio

010B.1 adds canonical asset roots, checked portable logical paths,
bounded regular-file reads and typed asset errors. Optional static PNG
loading publishes only after complete decode and successful upload.
The owner-checked cache stores the original handles and metadata.
The renderer remains the only GPU texture owner. Application preload
catalogs resolve authored keys at activation boundaries.
[Asset management](ASSET_MANAGEMENT.md) ?
[Dependency licensing](DEPENDENCY_LICENSING.md)

010B.2 adds one optional application-side `AudioSystem` per native session.
Its bounded sound store shares immutable PCM with independently controlled
Kira voices. The renderer-drop witness for each voice separates a transport
state change from safe reclamation. Native mixing runs independently of game
updates. App-side maintenance collects retired voices and samples. A bounded
closing slot holds an abandoned native session until teardown is confirmed.
Optional file decoding reuses canonical asset paths and runs synchronously
at explicit load boundaries. [Production audio](AUDIO.md)

010B.3 routes effects and music through two fixed child tracks. The
master controls the combined output and has no direct voice capacity.
Both child handles stay with the backend owner through confirmed
shutdown. Optional listener-relative attenuation and stereo pan use
world coordinates. The sandbox derives playback requests from committed
physics events and owns scene loops separately from global music.
Physics, scene and audio remain independently usable. [Routing and spatial API](AUDIO.md#routing-and-static-music)

010C adds a sandbox-side audio laboratory for coordinated stereo,
spatial, resource and contact-event experiments. The engine provides a
read-only occupied count by sound class. Experimental formulas and
fixture ownership stay in the sandbox. [Audio laboratory](AUDIO_LAB.md)

010C.1 observes native stream phase and typed completion separately from
renderer release. Admission checks current native availability. After
confirmed terminal teardown, the audio owner invalidates old voices and
retains live assets and requested settings. The bounded abandonment
slot preserves pending or unconfirmed ownership. [Native health](AUDIO_BACKEND_HEALTH.md)

## Planned systems

The project plans to build its own rendering engine, entity component system,
physics engine, scene management, asset management, and editor. Low-level
libraries for window management, GPU communication, mathematics, audio, or
editor UI can be considered when a milestone needs them. Introducing any
external dependency requires approval.

Games must be able to run independently of the future editor. The sandbox is
the development application for upcoming runtime work. System design and
interfaces will be defined when their milestones are approved.

The 2D physics investigation proposes a headless fixed-step subsystem
and explicit scene, ECS and rendering integration boundaries.
[Proposed physics architecture and feasibility](PHYSICS_ARCHITECTURE.md)

See the [provisional roadmap](ROADMAP.md) and [decision log](DECISIONS.md).
