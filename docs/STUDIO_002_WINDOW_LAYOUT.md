# STUDIO-002 section 22 addendum

## Native window and workspace

| Requirement | Delivery and evidence |
| --- | --- |
| Maximized startup and resizable native window | The release window opened maximized. Restore returned a 1280 × 720 client on the current work area. Native maximize, minimize and restore kept the window and scene alive. `--windowed` opts out. |
| Persistent dimensions, position and maximized state | Investigated and deferred. Startup goes through native placement with a logical restore size and no position override. A saved scheme would store the normal client size separately from the maximized bit and use monitor-relative placement. At restore it must match the current work areas, keep the title bar reachable and clamp or fall back if the monitor disappears. The current implementation has no stale saved rectangle to replay. The two-monitor move was verified. Hardware disconnect during a session remains untested. |
| Actual client layout and stable control sizes | Workspace rectangles recalculate when client metrics change. Tool rows wrap and the viewport takes the unused width and height. Default toolbar and inspector controls keep their sizes as the client changes. The renderer maps this layout to the physical client through the configured overlay. |
| Inspector width, scrolling and space recovery | A captured drag or focused Left/Right adjusts the divider. The inspector scrolls vertically and exposes a thumb only when content overflows. Hide/Show inspector and `I` reclaim the available viewport width. With a narrow client the same inspector can open as a drawer. The docked 800 × 600 case revealed the bottom material row by scrolling 63 logical units. |
| Camera, picking and simulation | Camera stores a world-space centre and logical pixels per metre. The viewport rectangle supplies the projection anchor. Rendering and pointer routing use matching projection transforms. The native fixture preserved centre, zoom, marble pose, ticks and history during resize and display transfer while paused. It picked and rotated the ramp after the size changes. Resizing during capture abandoned a preview and created no history. Undo and close cancellation with a retained name passed. |
| Optional UI scale | `--ui-scale=0.75` through `--ui-scale=2.0` changes design units independently of monitor DPI and world zoom. At 125%, a 36-unit toolbar control renders 45 logical pixels high. The world zoom remained 67 logical pixels per metre in the alternate launch. |
| Renderer resource scope | The retained widgets, painter, renderer, surface handle and native window stay allocated through normal resize. The existing renderer configures the surface when the drawable extent changes. It rebuilds format-dependent pipelines only when the selected format changes and recreates the surface on loss. The source path was inspected and the native fixture verified successful presents and the same HWND. Dedicated GPU allocation telemetry was outside this check. |

## Native matrix

The Windows release fixture used OS-delivered input with an owned window. Both attached displays reported 100% native DPI. The two displays measure 2560 × 1440 and 1920 × 1080. The frame logs record application-side successful presents. They do not measure monitor scanout.

| Client pixels | Viewport at 100% UI/DPI | Native presentation | Full-window screenshot |
| --- | ---: | --- | --- |
| 800 × 600 | 420 × 458 | Passed | Yes |
| 1280 × 720 | 900 × 578 | Passed | Yes |
| 1920 × 1080 | 1540 × 938 | Passed | Yes |
| 2560 × 1440 | 2180 × 1298 | Passed | Yes |
| 3840 × 2160 | 3460 × 2018 | Passed | Client exceeded available single-display coverage |
| 1600 × 470 | 1220 × 328 | Passed | Yes |
| 640 × 900 | 300 × 716 | Passed | Yes |

Final raw logs, executable hash, observed dimensions and 12 screenshots are under `evidence/studio-002/responsive/final`. The earlier captures include an oversized 4K window partially visible across the displays. The final fixture excludes incomplete screen captures and keeps its successful 4K present record.

The synthetic tests cover geometry and control sizes, isotropic projection, zoom anchoring, and physical-to-logical pointer conversion at native scale factors 1.25, 1.5 and 1.75 with independent UI scales. The real 125% UI-scale run is distinct from fractional operating system DPI. A native mixed-DPI transfer and a live display disconnect require owner hardware verification.

## Reproduce

```powershell
cargo run --locked --release -p gamorama5000-sandbox --features text -- --studio
cargo run --locked --release -p gamorama5000-sandbox --features text -- --studio --windowed --ui-scale=1.25
python -B benchmark/verify_studio_002.py gates
python -B sandbox/tools/verify_studio_responsive.py --out evidence/studio-002/responsive/final
python -B sandbox/tools/capture_native_input.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe --out evidence/studio-002/responsive/legacy-native
python -B benchmark/verify_studio_002.py report
python -B tools/archive_studio_002.py
```

The responsive gate rerun passed all 15 established commands, including 683 all-feature, 546 default, 546 no-default-feature, and 415 headless tests and doctests. Legacy native input passed on the same release binary. The sealed STUDIO-002 physics replay remains the reference for physics source outside this extension.

[Studio guide and owner smoke checklist](STUDIO.md) and [STUDIO-002 acceptance audit](STUDIO_002_ACCEPTANCE.md)
