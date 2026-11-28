# Architecture

Gamorama5000 is a general-purpose game engine written in Rust. Development starts
with 2D on Windows and will expand to 3D. The design aims to keep the engine
modular, maintainable, and performance-conscious while preserving cross-platform
compatibility wherever practical.

## Current workspace

| Package | Directory | Responsibility |
| --- | --- | --- |
| `gamorama5000-engine` | `crates/engine/` | Reusable library that owns the native window and application event loop. |
| `gamorama5000-sandbox` | `sandbox/` | Executable that configures and runs the engine's window lifecycle. |

The root Cargo manifest groups both packages in a virtual workspace. The sandbox
has a local path dependency on the engine. The engine is the only package with a
direct dependency on winit.

## Window and application lifecycle

Applications supply a `WindowConfig` with a title and a requested width and
height in logical pixels. These dimensions describe the client area, excluding
the title bar and borders. Display scaling and platform constraints determine
the resulting physical dimensions. The sandbox requests `Gamorama5000 Sandbox`
and 1280 × 720 logical pixels.

An application calls `run(config)` once per process on its main thread. The
engine starts the event loop and retains a single resizable window created when
winit calls `resumed`. The operating system handles the native window controls,
and the event loop waits for events while idle. A close request tells the loop
to exit, after which `run` returns `Ok(())`. `ApplicationError` identifies
failures in event loop creation, window creation, or event loop execution.

Winit types and handlers are internal to the engine. The event loop gives the
engine a place to integrate rendering, input, and timing as those milestones
are approved.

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
