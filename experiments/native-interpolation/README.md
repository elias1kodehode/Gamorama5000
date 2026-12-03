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
