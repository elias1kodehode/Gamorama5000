# 011F Windows capture and validation

From the repository root on a Windows desktop, build and run the
profiled demo. The capture script positions only the demo window, sends
its scripted keyboard and pointer actions and restores the cursor.
Use a new evidence output directory.

```powershell
cargo build --locked --offline --release -p gamorama5000-sandbox --features text,profiling
python -B experiments/native-interpolation/validate.py target/release/gamorama5000-sandbox.exe evidence/011f/native-reproduction
```

The demo starts in Direct mode with half-speed elapsed admission.
The script captures four moving frames, switches sampling with a UI
click and a key, and exercises Fixed mode, camera follow, collision
delivery, additional body creation and removal, pause, teleport,
manual step, resize, TooSmall recovery and full-speed resume. It exits
the demo with Escape. Screenshots sample desktop pixels near a logged
draw time. Application-side completion records identify when its
provider returned from presentation.

`native.log` embeds CSV records. Times are monotonic nanoseconds from
launch. Endpoint positions are in meters with Y up and angles are
physical radians. Sampled poses and camera are in presentation units.

| Record | Fields |
| --- | --- |
| `start` | Solver Hz, timer request ceiling, adapter, backend, presentation mode, scale |
| `update` | Update ID, delivered elapsed, admitted elapsed, completed steps, total physics tick, integer remainder, paused, reduced speed, reset ordinal, reason, contact begins, UI activations, extra body present |
| `draw` | Draw start, update ID and scheduling observation, sampling and raster modes, width and height, alpha (-1 for Latest), previous X/Y/angle, current X/Y/angle, sampled X/Y/angle, chosen camera X, prior snapshot and its camera X, prior skip reason |
| `render` | Completion time, presented, composite count, callback duration, total CPU duration |

The verifier recomputes integer admission and pose interpolation,
checks draw pairs with unchanged admission or changing zero-tick phase,
and checks the next draw's published camera and snapshot identity.
Pixel checks locate the blue body, gold marker and native button label.
`capture.json` records the desktop capture geometry and nearby draw
timestamps. `summary.json` records verified observations. Pass
`--verify-existing` to check a captured run without relaunching.

The recorded rates distinguish callback completions, successful
application-side presentation calls and distinct sampled poses.
The script measures neither physical refresh nor scanout.

## 011F.2 lifecycle and latch

The lifecycle trial uses the regular 30 Hz startup scene with
restitution 0.9 and full-speed admission. The normal demo uses
0.65. The runner first waits for a rectangle to leave play without
input, then exercises native minimize and focus restoration and waits
for the initial run to exceed tick 4357. The Windows capture harness
uses a temporary Tkinter window as the focus target. Allow around
three minutes.

```powershell
cargo build --locked --offline --release -p gamorama5000-sandbox --features text,profiling
python -B experiments/native-interpolation/validate_lifecycle.py target/release/gamorama5000-sandbox.exe evidence/011f2/native-reproduction
```

The runner then exercises controls, Direct and Fixed, Latest and
Interpolated, and intentional pause and single-step. **F8** in
`--validate-lifecycle` is the separate injected condition. It sets an
accepted force on one rectangle that would cross the engine’s
velocity limit at the next tick. The harness checks continued presents
and responsive display controls while the tick and remainder are held.
It verifies that **R** restores the dynamic bodies, admits zero time
on the reset update and resumes ticking. Pass `--verify-existing` to
verify archived records without relaunching the demo.

The `life` records carry update ID, committed tick, admitted elapsed
and tick count, live rectangle count, escape count, extra body flag,
scene reset count, simulation status, native focus, raster and sampling
modes, follow flag, scheduler remainder, reset reason and contact
begins. `injected` and `latched` identify the explicit test input
and its typed engine result. Sampled `present` records give cumulative
successful presentation calls and composite count. These are
application-side measurements.
