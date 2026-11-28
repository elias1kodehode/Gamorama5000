# Architecture

Gamorama5000 is a general-purpose game engine written in Rust. Development starts
with 2D on Windows and will expand to 3D. The design aims to keep the engine
modular, maintainable, and performance-conscious while preserving cross-platform
compatibility wherever practical.

## Current workspace

| Package | Directory | Responsibility |
| --- | --- | --- |
| `gamorama5000-engine` | `crates/engine/` | Reusable library that owns the native window, application event loop, and update timing. |
| `gamorama5000-sandbox` | `sandbox/` | Executable that configures the window and reports measured update timing. |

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
engine a place to integrate rendering and input as those milestones are
approved.

## Game loop and timing

The update callback accepts a standard-library `Duration`. The `FnMut` bound
allows repeated calls and lets the closure mutate captured application state.
The callback runs on the same thread as window events, so long updates can
delay work on that thread.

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
