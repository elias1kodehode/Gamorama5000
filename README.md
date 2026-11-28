# Gamorama5000

Gamorama5000 is a general-purpose 2D and 3D game engine project written in Rust. Development starts with 2D on Windows and aims to keep the engine portable. Games will run independently of the planned editor.

The project also explores AI-assisted development. The project owner directs the project and approves significant architectural changes.

The workspace contains a reusable engine library and a sandbox executable that demonstrates native window management, timed application updates, gameplay input, and a first GPU-rendered triangle. The sandbox uses the engine's public API.

## Build and run

Use a current stable Rust toolchain with Cargo, rustfmt, and Clippy. On Windows, the MSVC Rust target also needs the Microsoft C++ build tools and a Windows SDK to link executables.

Run these commands from the workspace root.

```powershell
cargo build --workspace
cargo run -p gamorama5000-sandbox
```

The sandbox opens a resizable window titled `Gamorama5000 Sandbox` and requests an initial client area of 1280 × 720 logical pixels. It displays a triangle with red, green, and blue corners on a dark background. Native graphics startup requires a compatible GPU adapter and driver. The terminal identifies the selected adapter at startup and reports input transitions and timing statistics while the sandbox runs.

The keyboard demonstration uses W, A, S, D, and Space. The mouse demonstration uses the left, right, and middle buttons. About once per second the terminal reports the measured update rate and average update delta, along with any held demo controls and the cursor position when available.

## Application updates

Call `run(config, |dt, input| { /* update application state */ })` from the main thread. The `std::time::Duration` represents elapsed time since the preceding update began, capped at 100 ms. The first update measures from the point when the window and renderer are ready. The callback can change its own captured state and query the shared `&InputState` for held keys and buttons, presses and releases since the previous update, and the current cursor position.

Existing callbacks with one argument can add a second argument named `_` if they only use the delta. Use `run(config, |_, _| {})` for an empty update callback.

## Development checks

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The native renderer tests validate the shader, zero-size handling, and retry limits without creating a window or GPU device.

## Manual Windows smoke check

Run the sandbox from PowerShell in an interactive Windows desktop session, on a display with room for the requested client area and the window frame. These steps verify presentation and native window behavior at runtime.

1. Check that the title bar reads `Gamorama5000 Sandbox`.
2. Check the initial client area before resizing. At 100% Windows display scaling, 1280 × 720 logical pixels correspond to 1280 × 720 physical pixels inside the frame and below the title bar.
3. Check for one triangle against the dark background, with smoothly blended red, green, and blue corners. Check that the terminal reports the graphics adapter and backend.
4. Drag a window edge to resize it, then maximize and restore it. Check that the triangle is visible at each size. Minimize the window, then restore it and check that the triangle reappears.
5. Let the sandbox run for several seconds. Check that the terminal prints an update rate and average delta about once per second. Under light load, expect values around 60 updates per second and 16.7 ms per update. Operating system scheduling and system load can affect these measurements.
6. Focus the sandbox window. Press and hold W for several seconds, then release it. Check for one press and one release in the terminal and a held-input report during the hold. Try holding W and D together, then releasing them individually.
7. Press and release each of the left, right, and middle mouse buttons inside the window. Move the cursor around the client area and check the periodic coordinate report. Move it outside and wait for the next report to show that the position is unavailable.
8. With the window focused, hold W until its press is reported, then use Alt+Tab while holding W. Check for a W release when focus is lost. Release W while the other window is focused, return to the sandbox, then press and release W afresh. Check that the new press and release are reported normally.
9. Close the window and verify that PowerShell returns to the prompt and `$LASTEXITCODE` is `0`.

## Project documents

- [Development instructions](AGENTS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Provisional roadmap](docs/ROADMAP.md)
- [Architectural decisions](docs/DECISIONS.md)
