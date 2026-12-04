# 011F.1 diagnostic reproduction

Run from the repository root. The runners require the pinned 011F
and pre-011F commits and the project's locked offline Cargo cache.
They export the commits under `target/011f1` and copy executables
there. Source instrumentation is confined to the exported copies.
Use fresh output and export directories for a new campaign.
[Investigation report](../../evidence/011f1/report.md)

## Headless sequence

```powershell
python -B investigations/011f1/run.py evidence/011f1/reproduction --work target/011f1/reproduction
python -B investigations/011f1/run.py evidence/011f1/reproduction-long --work target/011f1/reproduction --extend evidence/011f1/reproduction
python -B investigations/011f1/summarize.py evidence/011f1/reproduction evidence/011f1/reproduction-analysis --extra evidence/011f1/reproduction-long
```

The first command builds three release examples and runs the main
matrix, the warm-start controls and five failure controls. It uses the
parent commit without pose history, the current commit with the
instrumented engine, and the current commit with only the public API
driver. Each main setting compares the instrumented histories on and
off and both baselines. The second command verifies the existing
binaries by SHA-256 and extends the 60 Hz restitution 0.9 case.
The third command reads the archived gzip streams and computes
motion, energy and contact summaries.

The 60 Hz admission sequence uses differences between successive
integer ceilings of `1e9 * update / 60` ns. The 100 ms and 205 ms
conditions inject deterministic elapsed durations. The recovery
condition injects a known-valid teleport and zero velocity only after
the first reported failure. The diagnostic labels and raw commands
are preserved in each run's text log.

The raw records use pipe-delimited fields and gzip compression. The
first two fields are the attempted physics tick and record name.
When an admission executes multiple ticks, each committed tick has its
own trace, followed by one admission record with its own update and
last committed tick fields. The trace prefix on an admission that
attempts no tick repeats the most recent attempted tick.

| Record | Additional fields |
| --- | --- |
| `attempt` | No fields. One record per actual step attempt. |
| `forces`, `solved_velocity`, `commit` | Body slot, X, Y, angle, VX, VY, angular velocity, translational KE, rotational KE, gravitational PE. |
| `prepared` | Two collider slots, feature pair, both world X/Y witnesses, depth, normal X/Y, closing speed, target, normal and tangent inverse effective masses. |
| `warm` | Two collider slots, feature pair, cache match flag, initial normal and tangent impulses. |
| `solved_impulse` | Two collider slots, feature pair, final accumulated normal and tangent impulses. |
| `cache_report` | Prepared points, hits, misses, rejections, invalidations, position geometry checks, correction points. |
| `invalid_integrated_pose` | Rejected candidate pose and velocity before rollback. |
| `rollback` | Typed physics error. |
| `admit` | Application update ordinal, committed tick, admitted ns, remainder, planned, completed, failed, unexecuted, discarded. |

The probe, floor and boxes occupy body slots 0–3. The colliders
occupy slots 0–2 for floor, first box and second box. The scene
creates no replacement collider. Time is in seconds or explicit
nanoseconds, lengths are meters, angles are radians, energy is
joules and impulses are N·s. Potential energy is relative to the
top of the floor. Kinetic energy uses the true mass and inertia
at each trace stage.

## Native sequence

Use an interactive Windows desktop and a fresh isolated directory.
The example below presumes the same Cargo cache selection as the
headless command, or an equivalent local offline cache. Set
`CARGO_TARGET_DIR` to the desired reusable build directory before
launching the isolated build.

```powershell
New-Item -ItemType Directory -Force target/011f1 | Out-Null
git archive --format=zip --output=target/011f1/native-reproduction.zip f3ebd084b2cc1c1a5b0bae10a49ecbfb6c49d90f
python -B -m zipfile -e target/011f1/native-reproduction.zip target/011f1/native-reproduction
python -B investigations/011f1/prepare_native.py target/011f1/native-reproduction
cargo build --manifest-path target/011f1/native-reproduction/Cargo.toml --locked --offline --release -p gamorama5000-sandbox --features text,profiling
python -B investigations/011f1/native.py "$env:CARGO_TARGET_DIR/release/gamorama5000-sandbox.exe" evidence/011f1/native-reproduction
```

The native patch sets the isolated demo to 0.9, uses full-speed
admission, samples successful presentation counters, and records
actual window focus events and typed failures. Each run takes
about 2½ minutes. The foreground control uses the demo alone.
The second run minimizes and restores only the demo at two selected
ticks, recording actual focus events. The script reactivates the
demo by clicking inside its verified window if Windows requires it.
It restores the cursor. The native trace includes measured
admissions and the rollbacks. The capture and summary retain the
window condition and continued presentations. Use `--focus-only`
when re-running just the focus condition in a new directory.
