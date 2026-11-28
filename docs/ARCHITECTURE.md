# Architecture

Gamorama5000 is a general-purpose game engine written in Rust. Development starts
with 2D on Windows and will expand to 3D. The design aims to keep the engine
modular, maintainable, and performance-conscious while preserving cross-platform
compatibility wherever practical.

## Current workspace

| Package | Directory | Responsibility |
| --- | --- | --- |
| `gamorama5000-engine` | `crates/engine/` | Reusable library that owns the native window, application event loop, update timing, and input state. |
| `gamorama5000-sandbox` | `sandbox/` | Executable that configures the window and reports measured update timing and input. |

The root Cargo manifest groups both packages in a virtual workspace. The sandbox
has a local path dependency on the engine. The engine is the only package with a
direct dependency on winit.

## Window and application lifecycle

Applications supply a `WindowConfig` with a title and a requested width and
height in logical pixels. These dimensions describe the client area, excluding
the title bar and borders. Display scaling and platform constraints determine
the resulting physical dimensions. The sandbox requests `Gamorama5000 Sandbox`
and 1280 × 720 logical pixels.

An application calls `run(config, update)` once per process on its main thread.
The engine starts the event loop and retains a single resizable window created
when winit calls `resumed`. The operating system handles the native window
controls. A close request stops updates and tells the loop to exit, after which
`run` returns `Ok(())`. `ApplicationError` identifies failures in event loop
creation, window creation, or event loop execution.

Winit types and handlers are internal to the engine. The event loop gives the
engine a place to integrate rendering in a later milestone.

## Game loop and timing

The update callback accepts a standard-library `Duration` and a shared
`&InputState`. The `FnMut` bound allows repeated calls and lets the closure
mutate captured application state. The callback runs on the same thread as
window events, so long updates can delay work on that thread.

The engine targets 60 updates per second using monotonic `Instant` values.
It schedules the first update one interval after window creation. In winit's
`about_to_wait` callback, it checks the current time and runs at most one
update when the deadline is due. Between updates, the event loop uses
`WaitUntil` to sleep until an event or the next deadline.

The engine measures elapsed time from the preceding update start, or from
window readiness for the first update. It caps the callback's delta at 100 ms.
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
