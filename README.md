# Gamorama5000

Gamorama5000 is a general-purpose 2D and 3D game engine project written in Rust. Development starts with 2D on Windows and aims to keep the engine portable. Games will run independently of the planned editor.

The project also explores AI-assisted development. The project owner directs the project and approves significant architectural changes.

The workspace contains a reusable engine library and a sandbox executable that demonstrates native window management and timed application updates. The engine uses winit for window creation and event dispatch. The sandbox uses the engine's public API.

## Build and run

Use a stable Rust toolchain that supports Rust 2024, with Cargo, rustfmt, and Clippy. On Windows, the MSVC Rust target also needs the Microsoft C++ build tools and a Windows SDK to link executables.

Run these commands from the workspace root.

```powershell
cargo build --workspace
cargo run -p gamorama5000-sandbox
```

The sandbox opens a resizable window titled `Gamorama5000 Sandbox` and requests an initial client area of 1280 × 720 logical pixels. The terminal reports the measured update rate and average update delta about once per second.

## Application updates

Call `run(config, update)` from the main thread. The engine calls `update` with a `std::time::Duration` representing the elapsed time since the preceding update began, capped at 100 ms. The first update measures from window readiness. The callback can capture and change application state.

Existing callers can replace `run(config)` with `run(config, |_| {})` to open a window with an empty update callback.

## Development checks

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Manual Windows smoke check

Run the sandbox from PowerShell on a display with room for the requested client area and the window frame.

1. Check that the title bar reads `Gamorama5000 Sandbox`.
2. Check the initial client area before resizing. At 100% Windows display scaling, 1280 × 720 logical pixels correspond to 1280 × 720 physical pixels inside the frame and below the title bar.
3. Let the sandbox run for several seconds. Check that the terminal prints an update rate and average delta about once per second. Under light load, expect values around 60 updates per second and 16.7 ms per update. Operating system scheduling and system load can affect these measurements.
4. Drag a window edge to resize it. Minimize, restore, maximize, and restore the window using its title-bar controls.
5. Close the window and verify that PowerShell returns to the prompt and `$LASTEXITCODE` is `0`.

## Project documents

- [Development instructions](AGENTS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Provisional roadmap](docs/ROADMAP.md)
- [Architectural decisions](docs/DECISIONS.md)
