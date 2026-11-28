# Gamorama5000

Gamorama5000 is a general-purpose 2D and 3D game engine project written in Rust. Development starts with 2D on Windows and aims to keep the engine portable. Games will run independently of the planned editor.

The project also explores AI-assisted development. The project owner directs the project and approves significant architectural changes.

The workspace contains a reusable engine library and a sandbox executable that demonstrates native window management, timed application updates, and gameplay input. The engine uses winit for window creation and event dispatch. The sandbox uses the engine's public API.

## Build and run

Use a stable Rust toolchain that supports Rust 2024, with Cargo, rustfmt, and Clippy. On Windows, the MSVC Rust target also needs the Microsoft C++ build tools and a Windows SDK to link executables.

Run these commands from the workspace root.

```powershell
cargo build --workspace
cargo run -p gamorama5000-sandbox
```

The sandbox opens a resizable window titled `Gamorama5000 Sandbox` and requests an initial client area of 1280 × 720 logical pixels. The terminal reports presses and releases for W, A, S, D, Space, and the left, right, and middle mouse buttons. About once per second it reports the measured update rate and average update delta, along with any held demo controls and the cursor position when available.

## Application updates

Call `run(config, |dt, input| { /* update application state */ })` from the main thread. The `std::time::Duration` represents elapsed time since the preceding update began, capped at 100 ms. The first update measures from window readiness. The callback can change its own captured state and query the shared `&InputState` for held keys and buttons, presses and releases since the previous update, and the current cursor position.

Existing callbacks with one argument can add a second argument named `_` if they only use the delta. Use `run(config, |_, _| {})` for an empty update callback.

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
4. Focus the sandbox window. Press and hold W for several seconds, then release it. Check for one press and one release in the terminal and a held-input report during the hold. Try holding W and D together, then releasing them individually.
5. Press and release each of the left, right, and middle mouse buttons inside the window. Move the cursor around the client area and check the periodic coordinate report. Move it outside and wait for the next report to show that the position is unavailable.
6. With the window focused, hold W until its press is reported, then use Alt+Tab while holding W. Check for a W release when focus is lost. Release W while the other window is focused, return to the sandbox, then press and release W afresh. Check that the new press and release are reported normally.
7. Drag a window edge to resize it. Minimize, restore, maximize, and restore the window using its title-bar controls.
8. Close the window and verify that PowerShell returns to the prompt and `$LASTEXITCODE` is `0`.

## Project documents

- [Development instructions](AGENTS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Provisional roadmap](docs/ROADMAP.md)
- [Architectural decisions](docs/DECISIONS.md)
