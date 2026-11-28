# Architecture

Gamorama5000 is a general-purpose game engine written in Rust. Development starts
with 2D on Windows and will expand to 3D. The design aims to keep the engine
modular, maintainable, and performance-conscious while preserving cross-platform
compatibility wherever practical.

## Current workspace

| Package | Directory | Responsibility |
| --- | --- | --- |
| `gamorama5000-engine` | `crates/engine/` | Reusable library that owns the native window, event loop, update timing, input state, and graphics pipeline. |
| `gamorama5000-sandbox` | `sandbox/` | Executable that opens the engine window, displays its sample triangle, and reports update timing and input. |

The root Cargo manifest groups both packages in a virtual workspace. The sandbox
has a local path dependency on the engine. The engine owns the direct dependencies
on winit, wgpu, and pollster.

## Window and application lifecycle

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
callback continues to receive elapsed time and a read-only input view.

## Game loop and timing

The update callback accepts a standard-library `Duration` and a shared
`&InputState`. The `FnMut` bound allows repeated calls and lets the closure
mutate captured application state. The callback runs on the same thread as
window events, so long updates can delay work on that thread.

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

## GPU initialization and triangle

The engine shares one `Arc<Window>` between application state and the wgpu
surface. The owned window handle lets wgpu's safe surface constructor keep the
native window alive for as long as it needs it. The private renderer chooses a
graphics adapter compatible with the surface, requests a device and command
queue, and creates the render pipeline. Pollster waits for asynchronous GPU
setup inside the synchronous startup handler. The renderer implementation is
in `rendering.rs` and its shader is in `shaders/triangle.wgsl`.
[wgpu API](https://docs.rs/wgpu/30.0.2/wgpu/) · [pollster API](https://docs.rs/pollster/1.0.3/pollster/)

On `RedrawRequested`, the renderer acquires a surface texture, clears it to a
dark color, draws three vertices, and submits the frame for presentation. The
WGSL vertex shader uses `vertex_index` to select a fixed position and color
for each vertex. The fragment shader outputs the color interpolated from the
three vertices. [WGSL specification](https://gpuweb.github.io/gpuweb/wgsl/)

The surface uses the latest physical client size, and changes are applied on
the next drawable redraw. Zero dimensions skip configuration and drawing.
The engine skips redraws while the window is minimized or occluded and requests
a redraw after startup, resize, a display scale change, or the end of reported
occlusion. Surface configuration uses adapter-supported settings and rebuilds
the pipeline if the target format changes. Native redraw and the game update
have separate event-loop paths.

An outdated surface is reconfigured and a lost surface is recreated when its
device is still usable. Both recovery paths attempt acquisition once more in
the same redraw. The renderer presents a suboptimal texture and refreshes the
configuration on a later redraw. A timeout, another outdated result after
reconfiguration, or a new loss during that attempt can defer the frame to an
existing update deadline. The renderer allows up to three scheduled retries.
An occluded acquisition skips drawing until a later native redraw. Surface
loss after recreation, exhausted retries, validation failure, or a captured
device error stops the event loop and returns a rendering error.

## Planned systems

The project plans to build its own rendering engine, entity component system,
physics engine, scene management, asset management, and editor. Low-level
libraries for window management, GPU communication, mathematics, audio, or
editor UI can be considered when a milestone needs them. Introducing any
external dependency requires approval.

Games must be able to run independently of the future editor. The sandbox is
the development application for upcoming runtime work. System design and
interfaces will be defined when their milestones are approved.

See the [provisional roadmap](ROADMAP.md) and [decision log](DECISIONS.md).
