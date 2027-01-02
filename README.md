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

Applications can opt into the engine's `text` feature for validated
TrueType fonts, Latin shaping and logical label measurement without a
window. Use `cargo test --locked --offline -p gamorama5000-engine
--no-default-features --features text text::` to run the headless tests
with cached dependencies. The sandbox fixture is available for explicit
loading. [CPU text API and font notice](docs/TEXT_CORE.md)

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


### Authored scene sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox -- --scene
cargo run --offline --locked --release -p gamorama5000-sandbox -- --scene --scene-file path/to/scene.json
```

The default is [sandbox/scenes/arena.json](sandbox/scenes/arena.json),
resolved from the sandbox's build-time manifest directory. A relative
`--scene-file` path is relative to the process working directory. Use
an explicit path when running a binary away from its source checkout.
An initial load error is reported before the native window starts.

The arena has a blue square player, five gold triangular enemies,
neutral decorative pillars and beacons, and a light border. Enemies
move toward their authored targets and pass through decorations.
Positions use Y-down world coordinates. A white pause symbol appears
at the top left while simulation is paused.

| Control | Action |
| --- | --- |
| W/A/S/D | Move the player. Diagonals use the same speed. |
| Space | Pause or resume player and enemy movement. |
| R | Reset positions and settings from the last accepted document in memory. |
| F5 | Read the configured file and activate only a fully validated candidate. |
| F6 | Save the retained authored document to `target/scene-demo/authored.json`. |
| T | Toggle lines from enemies to live targets. |
| Arrows | Pan the camera. |
| Q / E | Rotate the camera. |
| Z / X | Zoom in or out. |
| C | Reset the camera. |

Reset and reload preserve pause, camera, target-line state and
application resources. Successful reload replaces both the accepted
document and the runtime world. Failed reload leaves the displayed
scene and live world intact and logs the reason. Save uses a separate
workspace path and refuses to overwrite the configured source. It
writes authored values, even after gameplay has moved the entities.
These are synchronous actions on explicit key presses.

#### Editing a scene

All component records use schema version 1. Each fixed object
requires exactly the listed fields.

| Key | Payload | Meaning |
| --- | --- | --- |
| `sandbox.position2d` | `{"x":120,"y":70}` | Center in world units. X is in −520 to 520 and Y is in −280 to 280. |
| `sandbox.move_speed` | `225` | Finite units per second from 1 through 500. |
| `sandbox.visual` | `"arena.player"` | Catalog key. Choose `arena.player`, `arena.enemy`, `arena.pillar` or `arena.beacon`. |
| `sandbox.player`, `sandbox.enemy` | `null` | Mark the player or an enemy. |
| `sandbox.target` | `{"id":31}` | A positive integer persistent ID in this document. |
| `sandbox.name` | `"Blue Rover"` | Owned nonblank string up to 64 UTF-8 bytes without control characters. |

Each entity needs a position and known visual key. Exactly one player
needs a speed and a name. An enemy needs a speed and a target with a
position. The two role markers cannot share an entity. The renderer
creates the player texture once. JSON contains a stable key and the
sandbox resolves it through its catalog without putting texture handles
in components or files.

For an edit, copy the arena and change player ID 31's `x` from 120 to
240, change an enemy's speed or choose a different existing target ID.
To add an enemy, copy one enemy row with a new ID, update
`last_entity_id`, and keep the mandatory components. On reload, the
codec for `sandbox.target` resolves IDs to current World handles, so
forward references work and enemies use those handles during play.

A game can follow the same sequence with its own components. Call
`read_json` to get a checked document, register typed decoding
callbacks with `SceneCodecs<JsonValue>`, call `instantiate`, then
check the game's rules and resources before assigning the candidate
to the active scene. Run gameplay through the World and call
`write_json` with the retained document when saving authored data.

#### Manual Windows scene smoke check

Run from the repository root. Use the temporary source below for
reload edits so the tracked arena stays intact.

```powershell
New-Item -ItemType Directory -Force target/scene-smoke | Out-Null
Copy-Item sandbox/scenes/arena.json target/scene-smoke/arena-copy.json
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --scene --scene-file target/scene-smoke/arena-copy.json
```

1. Confirm the file name in the title, blue square, gold triangles and
   neutral scenery. Use WASD, including diagonals, and watch enemies move.
2. Pause with Space, try movement again, and toggle target lines with T.
   Pan, rotate and zoom. Use C to reset the camera.
3. Make the ID 31 `x` edit in the temporary copy. While paused, press R
   to see the original start, then F5 to see the edited start. Pause
   and camera should stay as selected. Replace the copy with malformed
   JSON and try F5 again. Confirm a diagnostic and unchanged live
   scene, then restore valid JSON and reload.
4. After moving away from the authored start, press F6. Confirm the
   console destination and verify `target/scene-demo/authored.json`
   contains the last accepted authored position. Repeated resets and
   reloads should leave `total texture uploads` at one in the
   profiling log.
5. Resize, minimize, restore and close. Confirm exit status zero.
   Repeat a basic launch and close of the default and each legacy
   mode using the existing smoke instructions.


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

Studio checks require the sandbox's `text` feature. With dependencies
cached, run the editor suite or exercise the workspace with all features.

```powershell
cargo test --locked --offline -p gamorama5000-sandbox --features text studio::
cargo test --locked --offline --workspace --all-features
```

Keep the default workspace check as well. Studio's storage, gesture,
inspector and Play/Stop cases run in the targeted command. Native desktop
verification and ignored performance checks have separate procedures in
the [Studio acceptance guide](docs/STUDIO_004_ACCEPTANCE.md).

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

## Physics sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics
```

Watch the blue and gold circles and boxes fall, bounce, rotate and slide
around the five-box stack. The long blue platform moves kinematically.
Short bars mark each dynamic body's orientation. The console prints
completed ticks, per-update steps, discarded ticks, counts and pause or
failure status. The `profiling` feature adds CPU timings.

| Control | Action |
| --- | --- |
| Space | Pause or resume |
| N | Advance exactly one tick while paused |
| R | Replace the fixture and resume at tick zero |
| Arrows | Pan |
| Z / X | Zoom in / out |
| Q / E | Rotate the camera |
| F1 | Reset only the camera |

For the Windows smoke check, let the objects fall, then pause and hold
N. The console should record exactly one step. Pan and zoom while
paused, then use F1 to restore the original view. Resize, minimize and
restore, verify the paused state is intact, then resume and reset. Close
the window normally. Existing sandbox modes retain their controls.
[Runtime contract, benchmark and native evidence](docs/PHYSICS_INTEGRATION.md)

## Authored physics sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-scene
```

The authored sandbox uses the same pause, single-step and camera controls
as `--physics`. R resets from the accepted document, F5 re-reads and stages
the source, and F6 saves the retained authored settings to a separate
file. Successful reset and reload keep pause and camera and start with a
new runtime at tick zero. The outline-only gold rectangle is a sensor.

For a disposable reload and save test, use an unused directory and output.

```powershell
New-Item -ItemType Directory target/physics-scene-smoke
Copy-Item sandbox/scenes/physics.json target/physics-scene-smoke/source.json
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-scene --scene-file target/physics-scene-smoke/source.json --save-file target/physics-scene-smoke/authored.json
```

Pause, edit a circle radius in `source.json`, then press F5 to see it
change size. Try a negative radius and confirm the existing scene stays
visible. R restores the last accepted source even while the on-disk file
is invalid. F6 writes the accepted initial poses and rejects an output
path that already exists. Without `--save-file`, the output defaults to
`target/physics-scene/authored.json`.
[Schema, API, benchmark, and evidence](docs/PHYSICS_SCENES.md)

## Physics interaction sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-interaction
```

Move the mouse to aim the blue ray and place the overlap ring. A gold
diamond marks the first intersection. The ring turns gold when the
point overlaps geometry. The outline-only sensor counts entries and
exits and briefly adds a second rim to an entering body. The console
reports the counters. The controls match `--physics-scene`, including
Space to pause, N to step once and R to reset. Try moving the mouse while
paused, then pan and zoom with the existing camera keys.
[Event, query and evidence reference](docs/PHYSICS_INTERACTION.md)

## Interactive physics laboratory

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-lab
```

Use 1/2 to spawn circles and boxes, 3 to select and reposition, 4 to aim
and release a center-of-mass impulse, and 5 to raycast. Space pauses, N
steps, Delete removes the selection, P changes preset and R resets it.
Use H to cycle collider, velocity and bounds overlays. The console
reports tool settings, selected bodies, sensor counts and CPU timings.
[Full controls, stress presets, and native evidence](docs/PHYSICS_LAB.md)

### Physics materials and impulses sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-materials
```

Compare four restitution rules side by side and apply center, off-center
and angular impulses to equal-sized boxes of different masses.
[Controls and public API](docs/PHYSICS_MATERIALS_AND_IMPULSES.md)

### Physics queries and contact detail sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-queries
```

Inspect point and shape overlaps, cast hits and per-point solver
observations against live editable geometry.
[Controls and public API](docs/PHYSICS_QUERIES_AND_CONTACTS.md)

### Continuous collision detection sandbox

~~~powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-ccd
~~~

Compare discrete and continuous impact timing, rebounds and trajectories
under adjustable launch conditions. [Controls and CCD API](docs/PHYSICS_CCD.md)

### File-backed texture demo

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features asset-png -- --assets
```

The demo loads an original PNG atlas from the configured content
root, shares it across sprites and compares nearest, linear and
generated textures. Use arrows to pan, Q/E to rotate, Z/X to zoom
and R to reset. See [asset management](docs/ASSET_MANAGEMENT.md) for
preload examples, asset-root selection and diagnostics. See the
[dependency licensing policy](docs/DEPENDENCY_LICENSING.md) for the
resolved inventory and the pre-distribution review.

### Audio sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio --strict-audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio --disabled-audio
```

The first command falls back to disabled audio if native initialization fails. Use `--strict-audio` to require native output. Disabled mode still loads the demo sounds. The `audio` feature alone runs the generated sounds. Start from the workspace root to locate file fixtures.

| Keys | Action |
| --- | --- |
| 1 / 2 / 3 | Play the original coin tone, laser sweep or impact noise. |
| 4 / 5 | Play the WAV or Ogg Vorbis stereo chime with `audio-files`. |
| L, Space, X | Toggle the test loop, pause or resume it, or stop all voices. |
| Up / Down | Adjust master gain. |
| Left / Right | Adjust loop pan and the pan applied to new voices. |
| R / F2 | Reset playback controls or print help. |

Start at low device volume when checking the sounds. The terminal reports availability and voice counts at transitions. [Audio API, resource limits and listening checklist](docs/AUDIO.md)

### Spatial audio and music sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio-spatial --strict-audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio -- --audio-spatial --disabled-audio
```

The blue triangle is the listener and its short line points to its right. The diamond is a looping emitter and its circle marks the audible range. Falling disks make contact sounds and the outlined sensor has a separate cue. The three bars at the top left show requested master, effects and music gains in order. A slash indicates mute. The spatial sandbox uses generated sounds and also works with `audio` alone.

| Keys | Action |
| --- | --- |
| W/A/S/D, Q/E | Move the listener and rotate its right direction. |
| Arrows, L, Enter | Move the emitter, toggle its loop, or request a positional one-shot there. |
| 1/2/3, J/K, H | Select master/effects/music, lower or raise its gain, or mute/unmute. |
| M, B | Start the selected melody as a loop or one-shot when music is idle. |
| N, Space, X | Crossfade to the other loop, pause/resume music, or stop the music voices. |
| P, F5, F6, F2 | Pause physics, activate a valid replacement, reject an invalid candidate, or print help. |

F5 replaces the scene loop and leaves any global music playing. F6 keeps both. [Spatial API, physics delivery and listening checklist](docs/AUDIO.md#spatial-sandbox-verification)

### Interactive audio laboratory

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio-files -- --audio-lab --strict-audio
cargo run --offline --locked --release -p gamorama5000-sandbox --features audio -- --audio-lab --disabled-audio
```

F1 cycles Spatial, Stereo, Resources and Physics. F2 prints controls and F3 reports native availability, worker and renderer status, and voice transport. Compare three pan models on a single looping source, verify stereo content separately from panning, and observe rejection and reclamation at the live voice limits. [Complete controls and listening procedure](docs/AUDIO_LAB.md) · [Native health and endpoint check](docs/AUDIO_BACKEND_HEALTH.md)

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

## Browser tools (offline)

- [Visual `scene/json` Inspector & Level Editor](tools/scene-inspector.html) — self-contained, zero-dependency offline HTML editor matched to the strict `scene/json` v1 and `gamorama5000.physics_body2d` schema. Double-click it in any modern browser to load, inspect, validate, reposition, and export scenes (such as [tools/sample_arena.json](tools/sample_arena.json)) while preserving custom game components untouched.
- [Headless Physics Replay Scrubber](tools/replay-scrubber.html) — self-contained, zero-dependency offline HTML timeline viewer for `ReplayRecorder` / `ReplayTrace` JSON traces (including [tools/sample_replay.json](tools/sample_replay.json)) with velocity vectors, motion trails, raycasts, event flashes, live body readouts, and filterable event logs.

## Project documents

- [Development instructions](AGENTS.md)
- [AI Game Authoring Guide](docs/AI_GAME_GUIDE.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Provisional roadmap](docs/ROADMAP.md)
- [Architectural decisions](docs/DECISIONS.md)
- [Rendering benchmark](docs/BENCHMARKING.md)
