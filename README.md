# Gamorama5000

Gamorama5000 is a general-purpose 2D and 3D game engine project written in Rust. Development starts with 2D on Windows and aims to keep the engine portable. Games will run independently of the planned editor.

The project also explores AI-assisted development. The project owner directs the project and approves significant architectural changes.

The workspace contains a reusable engine library and a sandbox executable that demonstrates native window management, timed application updates, gameplay input, and GPU-accelerated 2D drawing. The sandbox uses the engine's public API.

## Build and run

Use a current stable Rust toolchain with Cargo, rustfmt, and Clippy. On Windows, the MSVC Rust target also needs the Microsoft C++ build tools and a Windows SDK to link executables.

Run these commands from the workspace root.

```powershell
cargo build --workspace
cargo run -p gamorama5000-sandbox
```

The sandbox requests a resizable 1280 × 720 logical-pixel client area. The default scene is a world grid with rotated and scaled objects, a moveable player, a window-centered crosshair and a pink world marker around the mouse cursor. Native graphics startup requires a compatible GPU adapter and driver.

| Controls | Action |
| --- | --- |
| W, A, S, D | Move the player along the world axes. |
| Arrow keys | Pan the camera along the world axes. |
| Q, E | Rotate the camera counterclockwise or clockwise. The scene turns in the opposite direction. |
| Z, X | Zoom in or out around the camera's world position. |
| R | Reset camera position, angle, and zoom. |

Run `cargo run -p gamorama5000-sandbox -- --primitives` for the original screen-space demonstrations. WASD moves the player and the pale line follows the cursor.

Run `cargo run -p gamorama5000-sandbox -- --sprites` for textured drawing.
The panel shows nearest, linear, and tinted nearest sampling from left
to right. The small ship and beacon use different regions of one sprite
sheet. WASD moves the large ship. The arrows, Q/E, Z/X and R control the
camera. The comparison panel stays fixed while the world sprites move.

The terminal identifies the graphics adapter at startup. The primitives demo reports input transitions, update rate, average delta, held controls and cursor position. The renderer reports successful presentations per second separately.

### ECS particle sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox -- --ecs
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --ecs
```

Blue squares move within the world rectangle and become gold triangles
at half-life. Expired particles are replaced from a deterministic
sequence. The demo starts at 1,000 particles and reports spawns,
despawns, migrations, CPU timings and ECS storage in the terminal.
The profiling build also reports CPU redraw time and renderer counters.

| Keys | Action |
| --- | --- |
| Space | Pause or resume motion and aging. Two gold bars indicate pause. |
| N / M | Increase or decrease population by 250. The limits are 0 and 50,000. |
| 1 / 2 / 3 | Set the population to 1,000, 10,000 or 50,000. |
| R | Rebuild particles for the current target and original seed, preserving pause. |
| Arrows, Q / E, Z / X | Pan, rotate or zoom the camera. |
| C | Reset the camera. |

Population controls also work during pause. After an unexpected ECS
error the terminal reports the failure and the demo stops updating
particles. Press R to rebuild a clean simulation.

For a manual Windows smoke check, start at 1,000. Verify visible motion
and increasing lifecycle counts, pause and check that particle positions
freeze, then use N and M and check the live count. Reset twice while
paused and check that the seeded layout matches. Pan, rotate, zoom and
reset the camera while the particles remain paused. Resume, try presets
2 and 3, resize, minimize and restore, then close normally. Launch the
default camera, `--primitives` and `--sprites` modes if checking unrelated
sandbox controls. [Measured baseline and native evidence](docs/ECS_BASELINE.md)

## Application updates

Call `run(config, |dt, input, draw| { /* update state and submit drawing */ })` from the main thread. The callback receives a `std::time::Duration` capped at 100 ms, a shared `&InputState`, and a mutable `&mut Draw2d`. Existing two-argument callbacks can add `_` as the third argument if they only use timing and input.

### Drawing in an update

Submit the complete scene each update. Each update starts with an empty draw list and an opaque black clear color. The engine keeps the completed scene available for redraws until the next update replaces it.

```rust
use gamorama5000_engine::{Color, run};

run(config, |_, _, draw| {
    draw.set_clear_color(Color::rgba(0.02, 0.03, 0.05, 1.0));
    let blue = Color::rgba(0.1, 0.4, 0.9, 1.0);
    let orange = Color::rgba(1.0, 0.35, 0.1, 0.6);
    draw.fill_rectangle(24.0, 30.0, 120.0, 80.0, blue);
    draw.stroke_rectangle(16.0, 22.0, 136.0, 96.0, 4.0, orange);
    draw.fill_triangle([100.0, 20.0], [55.0, 135.0], [170.0, 135.0], orange);
    draw.fill_circle(228.0, 68.0, 30.0, blue);
    draw.stroke_circle(228.0, 68.0, 38.0, 4.0, orange);
    draw.draw_line([182.0, 112.0], [264.0, 136.0], 5.0, blue);
})?;
```

The `viewport_size()` method returns the client width and height in logical pixels. By default drawing matches the cursor coordinate system, with the origin at the top left, positive X to the right and positive Y down.

| Method | Geometry |
| --- | --- |
| `fill_rectangle(x, y, width, height, color)` | Fills a rectangle from its top-left corner. |
| `fill_triangle(a, b, c, color)` | Fills a triangle defined by three `[x, y]` points. |
| `fill_circle(x, y, radius, color)` | Fills a circle centered at `(x, y)`. |
| `stroke_circle(x, y, radius, thickness, color)` | Strokes inward from the outer radius. Fills the circle when thickness reaches the radius. |
| `stroke_rectangle(x, y, width, height, thickness, color)` | Strokes inward from the rectangle's edges, using its top-left corner and full outer dimensions. Fills the rectangle when twice the thickness reaches its smaller dimension. |
| `draw_line(start, end, thickness, color)` | Draws a line of the given total thickness centered between two `[x, y]` endpoints. Its flat caps end at those points. |

Dimensions, radii, and thickness must be positive. The engine ignores non-finite geometry, zero-length lines, and shapes whose derived coordinates cannot be represented safely.

`Color::rgba` takes normalized linear-light RGB and straight alpha. It clamps each channel to the range from 0 to 1 and treats NaN as zero. Later shapes blend over earlier shapes using source-over blending.

### Drawing transformed world objects

`Transform2d` scales local coordinates uniformly, rotates them in radians
with positive angles clockwise, and translates them. `parent.compose(child)`
applies the child first. A camera centers a world point in the current
logical viewport. The camera's inverse rotation orients the view and its
positive zoom scales the image about the center.

```rust
use gamorama5000_engine::{Camera2d, Color, Transform2d, run};

let camera = Camera2d::new([200.0, 100.0], 0.15, 1.25).expect("valid camera");
let object = Transform2d::new([250.0, 110.0], 0.5, 1.5).expect("valid transform");
let ink = Color::rgba(0.1, 0.6, 0.9, 1.0);

run(config, move |_, input, draw| {
    draw.set_camera(camera);
    draw.set_transform(object);
    draw.fill_rectangle(-20.0, -10.0, 40.0, 20.0, ink);
    draw.reset_transform();
    if let Some((x, y)) = input.cursor_position()
        && let Some([wx, wy]) = camera.screen_to_world([x, y], draw.viewport_size())
    {
        draw.stroke_circle(wx as f32, wy as f32, 10.0, 2.0, ink);
    }
    draw.clear_camera();
    draw.fill_rectangle(12.0, 12.0, 40.0, 6.0, ink); // Fixed screen overlay.
})?;
```

Each draw captures the current state. Each update starts with identity and
direct screen drawing. Transform constructors and coordinate conversions
return `Option`. Invalid arguments or results return `None`, including
non-finite inputs and nonpositive scale, zoom, or viewport dimensions.
[Coordinate spaces and precision](docs/ARCHITECTURE.md#2d-coordinate-spaces)

### Drawing sprites

Register immutable textures during startup. The engine owns them for the
application's lifetime. The update callback receives the returned state.
Pixel data is tightly packed RGBA8, left to right and top to bottom.
Image RGB is sRGB and alpha is linear and straight.

```rust
use gamorama5000_engine::{Color, TextureFilter, run_with_textures};

run_with_textures(
    config,
    |textures| {
        let rgba = [255, 64, 32, 255, 64, 224, 128, 128];
        textures.create_rgba8([2, 1], &rgba, TextureFilter::Nearest)
    },
    |texture, _, _, draw| {
        draw.draw_sprite(*texture, [40.0, 60.0, 80.0, 40.0], Color::WHITE);
        draw.draw_sprite_region(
            *texture, [1, 0, 1, 1], [130.0, 60.0, 40.0, 40.0],
            Color::rgba(1.0, 0.9, 0.7, 0.5),
        );
    },
)?;
```

Both rectangles use `[x, y, width, height]`. The source uses unsigned
image pixels and the destination uses the active drawing space. Sprite
methods return `false` for invalid or empty bounds, a non-finite
destination, or a handle from a different application. `Color::WHITE`
is neutral. Tint uses linear RGB and its alpha multiplies texture alpha.
Sprite and shape overlap follows submission order.

Choose nearest sampling for sharp pixel art. Linear sampling can reach
adjacent texels across source rectangle edges. Repeated-edge padding
between sprite-sheet cells helps prevent seams.
[Texture architecture](docs/ARCHITECTURE.md#immutable-textures-and-sprites)

## Development checks

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The rendering tests exercise primitive geometry, stroke thickness, order and alpha preservation, invalid inputs, viewport changes, shader validation, and renderer policies without creating a window or GPU device.

## Rendering benchmark

Run the benchmark in release mode from the workspace root. CPU mode measures
command submission, geometry expansion, and vertex serialization in a fixed
logical viewport. Window mode uses the native renderer and includes CPU-side
frame timings and presentation counters.

```powershell
cargo run --release -p gamorama5000-benchmark -- --mode cpu --workload mixed --count 1000 --csv target/006c-cpu-mixed.csv
cargo run --release -p gamorama5000-benchmark -- --mode window --workload mixed --count 1000 --csv target/006c-window-mixed.csv
```

Window mode needs an interactive desktop and a compatible graphics adapter.
Leave the benchmark window visible at its initial size until the run ends.
Use `cargo run --release -p gamorama5000-benchmark -- --help` for workload,
seed, motion, warm-up, and duration options. [Benchmark methodology](docs/BENCHMARKING.md)

## Manual Windows smoke check

In `--sprites`, inspect the red, green, blue, and transparent cells.
Compare the sharp nearest boundary with the smooth linear boundary.
The stripe should blend across all three specimens. Move the player and
camera, then resize, minimize, restore and close. The comparison panel
stays anchored at the top left.

Run the default sandbox in an interactive Windows desktop session. Pan right
and watch the grid move left. Use Q/E and Z/X to rotate and zoom around the
crosshair. Move the mouse and keep it still while changing the camera. The
pink marker should stay around the cursor, and the crosshair should stay at
the client center. Use WASD and R to check independent player movement and
camera reset. Resize, minimize, restore and close.

Run `cargo run -p gamorama5000-sandbox -- --primitives` for the following
checks of the original scene. Use a display with room for the client area
and the window frame.

1. Check that the title bar reads `Gamorama5000 Sandbox`.
2. Check the initial client area before resizing. At 100% Windows display scaling, 1280 × 720 logical pixels correspond to 1280 × 720 physical pixels inside the frame and below the title bar.
3. Check for three increasingly large filled circles in the upper left, a thick translucent ring overlapping the largest circle, and a thin pale ring beside it. Look for a blended color in the overlap and an even ring where it crosses the background. Compare the corners of the translucent rectangle outline in the upper right with its straight edges. They should have the same opacity. Check the horizontal, vertical, and diagonal lines in the lower right and the graphics adapter report in the terminal.
4. Hold W, A, S, and D separately and check that the player rectangle moves in the expected directions. Hold W and D together and compare its travel over the same time to its travel with one key. Check that the rectangle stays within the client area when it fits. The terminal should show one press and release per key hold and a held-input report during a longer hold.
5. Drag a window edge to resize the window, then maximize and restore it. Check that circles stay round and shapes keep their logical sizes and proportions. Leave the window minimized for a few seconds and check that updates continue while the presentation rate drops to zero. Restore the window and check that drawing resumes. If a second monitor uses a different display scale, move the window to it and check that the scene continues to match the logical client size.
6. Let the sandbox run for several seconds and check that updates per second, average update delta, and `frames/s presented` are reported separately. Under light load, expect values around 60 updates per second and 16.7 ms per update. Presentation rate can vary with GPU, operating system scheduling, and window visibility.
7. Move the cursor around the client area. Check that the pale line from the player's center follows the cursor while you move the player and disappears when the cursor leaves the client area. Resize the window and move the cursor again to check that the line uses the fresh position. Press and release the left, right, and middle mouse buttons and check that the cursor and input diagnostics still appear.
8. With the window focused, hold W until its press is reported, then use Alt+Tab while holding W. Check for a W release when focus is lost. Release W while the other window is focused, return to the sandbox, then press and release W afresh. Check that the new press and release are reported normally.
9. Close the window and verify that PowerShell returns to the prompt and `$LASTEXITCODE` is `0`.

## Project documents

- [Development instructions](AGENTS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Provisional roadmap](docs/ROADMAP.md)
- [Architectural decisions](docs/DECISIONS.md)
- [Rendering benchmark](docs/BENCHMARKING.md)
