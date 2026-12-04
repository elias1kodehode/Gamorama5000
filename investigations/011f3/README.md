# 011F.3 isolated solver experiments

Run from the repository root on the supported Windows x64 MSVC
toolchain. The scripts export reviewed 011F.2 commit
`e2cbceba04e75590ee71af93ac335c1ae6562103` under `target/011f3`.
They use the approved offline dependencies and existing local Cargo
cache. They leave the owner's source and manifests intact.
[Research report](../../evidence/011f3/report.md)

## Reproduce

```powershell
python -B investigations/011f3/baseline.py
python -B investigations/011f3/run.py --work trial --evidence trial
python -B investigations/011f3/supplement.py
python -B investigations/011f3/repeat.py
python -B investigations/011f3/summarize.py evidence/011f3/trial evidence/011f3/analysis
```

The review checkout contains the prior sealed archives and dependency
audit. After the release checks above and a successful Clippy log for
the combined export (`evidence/011f3/checks/clippy-combined.log`),
`python -B investigations/011f3/seal.py` validates both the raw results
and protected scope, then creates and verifies the single review ZIP.

The first command requires the three retained, SHA-256-verified
011F.1 executables in `target/011f1`. If unavailable, the
`run.py` campaign still builds and runs A with the exact 011F.1
replay fixture and checks its digest against the approved ledgers.
The copied executables are temporary and excluded from handover.
Use a fresh `--work` and `--evidence` name inside the corresponding
011F.3 directories to repeat a campaign without overwriting raw
records. In `repeat.py`, supply `--work` and `--campaign` matching
the named run and choose a fresh `--out`. The supplementary runner
also accepts fresh `--work` and `--evidence` names.

The generated test harness runs in the engine's simulation namespace
inside the export. This makes private constraint, cache and
profiling state available to diagnostics without a public API.
`install.py` uses checked anchors and copies the experiment fragments
into their actual compilation locations. The Rust fragments are
formatted as standalone module source. The assembly script installs
the restitution fragment inside the cache implementation, and the
constraint fragments beside the existing impulse helpers. The
master inputs are the files in this directory.

| Mode | Restitution | Two-row velocity order |
| --- | --- | --- |
| A | Original | Scalar normal then tangent per point |
| B | Support-conditioned gravity-kick eligibility | Scalar normal then tangent per point |
| C | Original | Coupled normals, then scalar tangents |
| D | Support-conditioned gravity-kick eligibility | Coupled normals, then scalar tangents |
| E | Original | Scalar normals, then scalar tangents |

Each mode builds a traced and an uninstrumented release test binary.
The four additional workload scouts run in the traced builds. The
three performance rounds use the uninstrumented executable, after
all principal builds finish. Physics regressions use the copied
release binary with the `physics::` filter. The repeat run also
builds and runs the unchanged 011F.2 sandbox lifecycle test against
each exported plain solver.

## Data records

The pipe-delimited `matrix.psv` and `supplement.psv` files contain
configuration, case, body, contact and energy summaries. Keys encode
the scenario name, solver frequency, restitution and simulated-time
budget. Bodies are in deterministic dynamic creation order.
`summarize.py` names the fields, computes RMS depth and residual,
reports cutoff-based settling or a censored result, and checks the
eight exact circle comparisons and analytic velocities. The original
finite-floor scene retains escaped bodies to reproduce the domain
guard. `escaped_tick` observes the 011F.2 Y < −24 m condition. The
actual application removal outcomes are in the separate repeat logs.

Selected traced prefixes (`*.psv` named for a case) have a 1,200-step
limit. The first two fields are attempted tick and record type.

| Record | Fields after type |
| --- | --- |
| `state` | Stage ordinal, body slot, pose, velocity, mass and effective inertia. Stages 0 through 4 are pre-force, post-force, post-velocity solve, post-integration and post-position correction. |
| `energy` | Stage, total dynamic kinetic energy and gravitational potential relative to coordinate zero. |
| `prepared` | Collider slots, feature pair, both witnesses, depth, post-force closing speed, restitution target, persistent-pair flag and same-feature flag. |
| `warm`, `solved` | Collider slots and features, accumulated normal and tangent impulses, normal residual relative to target, and warm-match flag. |
| `rollback` | Typed error for a rejected draft. Committed aggregate counters exclude that attempt. |

The measurements use meters, seconds, radians, kilograms, joules
and N·s. A `body` record's rebound height is the highest center
position from first prepared physical contact onward. The
first-contact outgoing velocities provide a separate impact measure.
The body tail comprises the last five simulated seconds available.
For early failures these last committed observations can include
falling bodies. Dynamic kinetic energy aggregates sum both linear
and angular contributions. Kinematic work reports energy transferred
by prescribed endpoint velocity during contact impulses.

Performance CSVs record the existing CPU step profiler and separate
single-pass normal/tangent kernels. Absolute values are nanoseconds.
The per-sample memory fields use the engine's raw vector accounting.
The profiled windows run 180 measured steps after 100 warm-up steps,
with three rotated process rounds. Separate 300-step scouts record
normal block eligibility and fallback counts without tracing in the
timed builds. The performance tables use medians and nearest-rank p95.
