# Continuous sensors and snapshots verification

The pinned baseline is `17c77e34a0806e7c7fb1bc8fac39bde8fa2221d7`
on `feature/physics-materials-and-impulses`. Baseline workspace tests,
pinned binary hashes, replays, matrices, and timing records are preserved
under `evidence/physics-sensors-snapshots/baseline`.

## Analytical intervals and rollback

The headless sensor matrix has 768 controlled cases at 30, 60, 120,
and 240 Hz. It varies collider combinations, industrial-scale and small
dimensions, relative velocity and direction, target motion, initial
overlap, exact grazing, and positive and negative near-grazing offsets.
The independent reference computes the horizontal reach at a given fixed
vertical separation. For disk pairs that reach is
`sqrt((ra + rb)^2 - y^2)`. Rounded rectangle pairs use the radius of
the moving circle and the relevant rectangle face and corner. Box
pairs use the sum of half extents if vertical slabs strictly overlap.
Entry and exit follow from the resulting signed reach and relative
linear speed. The raw CSV retains expected and actual ordered events
with unrounded error columns.

The initial matrix exposed false transitions on near-ULP parallel
circle/rectangle tangencies and 32 box/box failures from asymmetric
closed-boundary handling. The final classification checks persistent
supporting planes and requires interior beyond the roundoff guard.
The final matrix has zero misses, false observations, or rejected ticks.
Maximum entry or exit fraction error is 2.23e-16 of a tick. A separate
automated 64-case supported-motion fixture runs with world coordinates
near 87,500 metres. Additional tests verify final and initial occupancy,
stationary persistence, circle spin, move-and-remove lifecycle,
reciprocal filtering, exact boundary sliding, same-gate re-entry after
a rebound, and recorded coverage loss for a rotating rectangle.
The rigid-body state agrees with observation disabled and enabled.

The low sensor budget test rejects twice, retaining the prior poses,
tick and observation windows. After lifting the limit, it matches a
fork that did not experience the rejected steps, including warm-cache
matches. Preserving warm history for sensor errors is scoped to the
new observer. Previously defined physical failure paths still perform
their tested warm-cache invalidation.

## Snapshot evidence

The focused suite compares 60 ticks before and after a restore of
a warm stack with persistent friction, an off-center impulse, force
and material policy edits. It compares normalized detailed observation
motion as well as poses, velocities and cache diagnostics. The branch
tests cover dense slots reused independently, stale and foreign
identities, shape edits, independent queries, multiple generations and
ownership after source destruction. Runtime observations from three
ticks survive snapshot copying under the new identities.

The factory prediction records 120 ticks of a hypothetical projectile,
then destroys the prediction world and launches the same projectile in
the live world. Static pegs and rectangles, translating and rotating
kinematic machinery, existing dynamic bodies and sensors all participate.
The normalized state and observation digest and projectile state match
each live tick, including both physical CCD modes and sensor visits.
An intentionally changed branch impulse produces divergent trajectories.
This demonstrates trajectory prediction under fixed future physics inputs.

## Prior physics compatibility

The established 384-case translation matrix and 768-case rotation
matrix match the baseline output byte for byte. The preserved rotational
matrix includes its 41 existing velocity-domain rejections. There are no
new rejected cases in that laboratory. The 6,600-tick replay comparison
covers default discrete motion, restitution rules, native impulses and
the public query and detailed observation digest. All match byte for byte
on the Windows toolchain used here.

## Reproduction commands

~~~powershell
cargo fmt --all -- --check
cargo check --offline --locked --workspace --all-targets --all-features
cargo clippy --offline --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --offline --locked --workspace --all-targets --no-default-features -- -D warnings
cargo test --offline --locked --workspace
cargo test --offline --locked --workspace --all-features
cargo test --offline --locked --workspace --no-default-features
cargo test --offline --locked -p gamorama5000-engine --no-default-features
cargo test --offline --locked --release -p gamorama5000-engine --test physics_geometry_regression --test physics_stability --test physics_sensors_snapshots
cargo test --offline --locked --release -p gamorama5000-engine physics::simulation::ccd::tests
cargo build --offline --locked --workspace --all-features
cargo build --offline --locked --release --workspace --all-features
cargo run --offline --locked --release -p gamorama5000-benchmark --example physics_sensors_snapshots -- matrix
cargo run --offline --locked --release -p gamorama5000-benchmark --example physics_sensors_snapshots -- prediction
~~~

The table generator is `python -B benchmark/physics_sensors_snapshots.py`.
It takes `--candidate PATH`, `--verify-only` or `--measure-only`. Build
the four baseline binaries from the pinned clean revision into
`target/physics-sensors-snapshots/baseline`, using the hashes and names
in the preserved baseline inventory. The profile examples are the four
baseline examples plus `physics_sensors_snapshots` on the current source.

[Native start commands and controls](PHYSICS_SENSORS_SNAPSHOTS.md)

Suggested commit message

`Observe continuous sensor sweeps and fork physics world snapshots`

## Sustained performance

Measured on an Intel Core i9-12900KF, 24 logical processors, Windows
build 26300.9974 and rustc 1.100.1 x86_64-pc-windows-msvc. Raw timing
files include 29,760 recorded samples. Trials are interleaved by
fixture. Wall times below use microseconds.

| Sensor workload | Mean | Median | P95 | P99 | Max | Candidates | Transitions |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| off | 2.10 | 2.10 | 2.10 | 2.30 | 42.50 | 0 | 0 |
| clear | 11.24 | 10.70 | 11.40 | 18.20 | 229.90 | 0 | 0 |
| transient | 19.71 | 19.10 | 20.90 | 33.00 | 117.80 | 32 | 64 |
| moving | 20.90 | 19.20 | 25.60 | 53.00 | 229.50 | 32 | 64 |
| heavy | 202.31 | 196.05 | 235.70 | 320.60 | 494.60 | 256 | 512 |
| ccd | 78.72 | 75.00 | 91.30 | 141.60 | 608.40 | 64 | 128 |

Each sensor row uses 1,600 samples and 35 warm-up ticks per trial.
The 256-lane heavy workload reserved 282,592 bytes of observer scratch
and history. Its observer phase took 171.9 ?s median, including swept
index preparation, broad-phase candidates and two cast boundaries.
Shared physical CCD bounds restrict the combined workload to 23,832
reserved sensor bytes. Profiling reports retained vector workspace
and estimated payload, without allocator call instrumentation.

| Default workload | Baseline median | Candidate median | Baseline P95 | Candidate P95 |
| --- | ---: | ---: | ---: | ---: |
| free | 5.50 | 5.40 | 5.80 | 5.70 |
| bounce | 1.20 | 1.30 | 1.70 | 1.70 |
| sparse | 112.70 | 112.80 | 128.30 | 128.90 |
| stack | 92.20 | 92.60 | 106.10 | 106.00 |
| dense | 1088.50 | 1090.25 | 1212.30 | 1215.40 |

| Snapshot fixture | Capture | Restore | Direct fork | From snapshot | Cold query | Cold step | Snapshot bytes | Clone payload |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| empty | 0.10 | 0.10 | 0.10 | 0.10 | 0.10 | 0.20 | 0 | 0 |
| small | 0.50 | 0.70 | 0.50 | 0.40 | 1.00 | 8.80 | 1,216 | 1,296 |
| mixed | 44.20 | 54.75 | 47.35 | 45.50 | 209.40 | 234.20 | 184,320 | 196,608 |
| large | 503.15 | 637.40 | 538.50 | 559.15 | 3645.85 | 4066.00 | 2,400,000 | 2,560,000 |
| stack | 8.20 | 10.80 | 9.40 | 9.10 | 6.60 | 74.30 | 38,360 | 39,016 |
| machines | 1.30 | 5.50 | 4.30 | 4.90 | 9.40 | 132.40 | 19,456 | 20,736 |

Snapshot rows are medians over 480 samples and 15 warm-up trials per
series. The cold query and first tick use separate freshly restored
worlds. The clone estimate includes the captured handle mapping and
excludes scratch rebuilt by subsequent queries or steps. At 10,000
static colliders, cold spatial preparation dominated both capture and
restoration. A branch that handles several overlapping predictions
can reuse its spatial state. Measurements for full distributions and
combined destruction costs are preserved in the raw profiles.

| Prediction case | Capture | Setup and launch | Simulate | Destroy |
| --- | ---: | ---: | ---: | ---: |
| single | 0.50 | 1.00 | 54.10 | 1.20 |
| factory | 1.80 | 6.95 | 671.90 | 8.75 |
| long | 4.20 | 10.90 | 4030.05 | 20.20 |
| live | 1.80 | 6.75 | 545.60 | 10.05 |
| several | 3.30 | 27.25 | 2477.65 | 61.05 |

Prediction cases have 96 samples and eight warm-ups per trial. The
factory case uses 16 machinery lanes, 30 simulated ticks and
continuous CCD, sensor and detailed contact delivery. The long run
covers 240 ticks, and the concurrent case interleaves four branches.
The live case advances an authoritative tick after each discarded
prediction. Its live step took 19.2 ?s median. The timed branch runs
are within a 16.7 ms frame budget on this fixture. Denser scenes or
larger cold indices can take longer. Across the measured predictions
integration dominated capture, setup and destruction.

## Final gates and Windows lab

Formatting, all-target compilation, strict Clippy, both workspace
builds and all workspace feature test variants passed. The all-feature
workspace run passed 598 tests and doctests. The focused release
runs passed 24 established CCD checks, nine geometry/stability checks,
and all ten final sensor/snapshot integration tests. The native lab
passed five sensor scenarios and the snapshot capture, restore, replay,
fork, divergent impulse and hypothetical launch controls. Ten PNGs,
the exact action trace and the release executable hash are preserved.

Potential follow-up work is complete angular sensor interval
enumeration and reuse of rebuilt immutable static indexing in
prediction-heavy scenes, with explicit lifetime and equivalence tests.
