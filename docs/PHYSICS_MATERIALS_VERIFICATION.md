# Physics materials and impulses verification

The candidate was built from `feature/physics-materials-and-impulses`
over clean revision `56d23cb8732c2d17864967dc9050e0e9329aa175`. The
baseline was exported from that revision without switching branches.
The assignment changes no dependencies and uses safe Rust.
[API and owner smoke-test checklist](PHYSICS_MATERIALS_AND_IMPULSES.md)

## Analytical results

The marble started at +4 m/s and hit a fixed circular peg on the X
axis. Its restitution was 0.86. The entries are the measured outgoing
speed away from the peg in m/s. The raw log records the signed X
velocities. The test reversed creation order for every case and checked
the results within `1e-12` m/s.

| Peg restitution | Maximum | Minimum | Average | Multiply |
| ---: | ---: | ---: | ---: | ---: |
| 0.00 | 3.4400 | 0.0000 | 1.7200 | 0.0000 |
| 0.40 | 3.4400 | 1.6000 | 2.5200 | 1.3760 |
| 0.86 | 3.4400 | 3.4400 | 3.4400 | 2.9584 |
| 1.00 | 4.0000 | 3.4400 | 3.7200 | 3.4400 |

Maximum reproduces the original limitation because choosing a peg
coefficient below 0.86 leaves the effective coefficient at 0.86.
The analytical suite also tested circle-box and box-box contacts with
static and moving kinematic obstacles, the strict 1 m/s threshold,
two dynamic masses, validation and retained support classification.
The two-row box test permits `1e-5` m/s of solver residual.
[Analytical test output](../evidence/physics-materials-impulses/analytical.log)

The impulse fixture started at +0.25 m/s along X and zero angular
velocity. It applied `[2, 0.5]` N·s at the center, then `[2, -0.5]` N·s
at world offset `[0.5, 1]` m and finally +0.75 N·m·s of angular
impulse. Measured values matched the predictions to within `1e-12` in
their respective units. Pose, persistent force and completed tick count
stayed fixed through these immediate edits.

| Fixture | Mass (kg) | Inertia (kg·m²) | X speed after center (m/s) | Spin after offset (rad/s) | Spin after angular (rad/s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bare body | 2 | 4 | 1.25 | −0.5625 | −0.375 |
| Circle | 4 | 0.5 | 0.75 | −4.5 | −3 |
| Box | 8 | 4/3 | 0.50 | −1.6875 | −1.125 |

The test suite also checked zero impulses, velocity limits, overflow,
invalid and stale handles, static and kinematic rejection, successive
updates and runtime tick input delivery. Inspection confirmed that the
production solver has no sleep state. A dynamic body that is at rest
accepts an impulse immediately.

## Regression verification

The pre-edit workspace run passed 542 tests, including doctests. The
candidate added nine tests and passed 551 with all features, 445 with
workspace default features disabled and 314 in the engine-only
no-default run. The regular all-feature run retains 15 existing ignored
tests. The geometry, physics stability, scene JSON and runtime regression
harnesses passed within the workspace runs. Format, all-target checks,
strict Clippy with and without all features, and all-feature debug and
release builds passed. Nine geometry and stability regressions also
passed in release mode.
[Validation commands and status](../evidence/physics-materials-impulses/validation-status.txt)

## Cross-binary replay

The baseline and candidate executables ran five fixtures for 600
unprofiled ticks each. Every per-tick digest matched. The digest
includes the floating-point bits of every body's pose and velocity,
physical manifold and prepared-point counts, and warm-start hit,
miss and rejection counts. The fixtures cover free and sparse
motion, stacks, a dense mix of circles and boxes, and bounce lanes with
static and kinematic platforms. Two further 600-tick comparisons matched
the native center and point impulses against baseline velocity edits.
Repeated candidate bounce runs matched for Minimum, Average and Multiply.
These checks cover one Windows build and toolchain.
[Replay digests](../evidence/physics-materials-impulses/comparative/replay-summary.json)

## Release performance

The comparative benchmark ran on Windows 26H2 build 26300.9974,
an Intel Core i9-12900KF with 24 logical processors, and Rust 1.100.1
for x86-64 MSVC. Each case ran 12 independent, evolving 256-tick
trials in a seeded shuffled order. The first 32 ticks of each trial
were excluded from the statistics, leaving 2,688 samples per case.
Timings use production `step_profiled` CPU time. Gameplay input was
timed separately. Percentiles are nearest rank.

### Default policy step durations

| Workload | Baseline mean / p50 / p95 / p99 (µs) | Candidate mean / p50 / p95 / p99 (µs) |
| --- | ---: | ---: |
| 512 free bodies | 5.86 / 5.3 / 6.7 / 7.1 | 5.57 / 5.3 / 6.8 / 7.0 |
| 512 sparse colliders | 112.00 / 114.2 / 122.0 / 167.0 | 110.29 / 112.1 / 120.6 / 178.3 |
| 12 six-body stacks | 92.23 / 89.7 / 102.0 / 135.2 | 92.85 / 90.3 / 102.8 / 140.6 |
| Dense pile with 651 bodies | 1,076.59 / 1,051.9 / 1,226.7 / 1,507.9 | 1,088.18 / 1,060.9 / 1,255.5 / 1,536.5 |
| Four isolated bounce lanes | 1.39 / 1.3 / 1.7 / 3.4 | 1.40 / 1.2 / 1.9 / 3.4 |

The dense case averaged about 1,310 physical manifolds and 1,400
prepared points per tick. The measured default mean rose 1.1% and
p95 rose 2.3%. Mean contact preparation moved from 42.19 to 41.99 µs.
Stack mean rose 0.7% and sparse mean fell 1.5%. These observations
show a small whole-step difference on this host with no measured increase
in mean contact preparation.

### Alternative rules

| Candidate rule | Dense mean / p50 / p95 / p99 (µs) | Bounce mean / p50 / p95 / p99 (µs) |
| --- | ---: | ---: |
| Minimum | 1,080.97 / 1,053.3 / 1,261.4 / 1,537.7 | 2.52 / 2.4 / 2.8 / 5.2 |
| Average | 1,082.56 / 1,057.4 / 1,231.1 / 1,548.9 | 2.26 / 2.4 / 3.1 / 4.8 |
| Multiply | 1,084.47 / 1,057.4 / 1,263.9 / 1,517.3 | 2.54 / 2.5 / 3.1 / 4.4 |

In the bounce lanes, Maximum averaged 0.09 manifolds per sampled
tick. The alternative rules averaged 1.35–1.94 because the lower
bounces put bodies into contact more often. The dense case held
the mean contact count constant across rules.

### Frequent impulses

Each tick applied 512 impulses with alternating direction. The baseline
adapter read each body, calculated the velocity change and called
`set_velocity`. The candidate used the new APIs. The point workload
includes reading the current center to derive the application point.

| Mode | Step mean / p50 / p95 / p99 (µs) | Input batch mean / p50 / p95 / p99 (µs) |
| --- | ---: | ---: |
| Baseline center | 5.87 / 5.4 / 7.0 / 7.2 | 10.46 / 9.8 / 10.2 / 13.1 |
| Native center | 5.82 / 5.4 / 6.9 / 7.0 | 2.59 / 2.5 / 2.8 / 3.0 |
| Baseline point | 6.07 / 5.4 / 7.0 / 7.8 | 10.82 / 10.4 / 10.6 / 14.2 |
| Native point | 5.61 / 5.4 / 6.8 / 7.0 | 10.37 / 10.2 / 10.5 / 14.7 |

From the repository root, run `python -B benchmark/physics_materials.py`
to rebuild and compare. The runner checks that the candidate accepts a
new rule before collecting data. Separate Cargo target directories keep
the baseline and candidate executable identities distinct.
[Timing summary](../evidence/physics-materials-impulses/comparative/timings-summary.json) ·
[Raw timing samples](../evidence/physics-materials-impulses/comparative/timings.csv)

## Native Windows smoke test

The release sandbox with the `text` feature presented through Vulkan on an NVIDIA GeForce RTX
5070 at a 1180 × 675 captured client size and closed with exit code zero.
The smoke test used real window keyboard messages, exercised the four peg
presets, two independent coefficient adjustments, three impulse controls,
reset and close. For the 1 kg and 3 kg boxes, the center shot measured 2
and 0.667 m/s with zero spin. The off-center shot retained those linear
speeds and measured 6.127 and 2.042 rad/s. The angular shot produced the
same angular speeds with zero linear velocity.
[Numerical observations](../evidence/physics-materials-impulses/native/checks.json)

[Peg 0.40 policy comparison](../evidence/physics-materials-impulses/native/peg-0.40.png) ·
[Center impulse](../evidence/physics-materials-impulses/native/center.png) ·
[Off-center impulse](../evidence/physics-materials-impulses/native/offset.png) ·
[Angular impulse](../evidence/physics-materials-impulses/native/angular.png)

## Review scope

Apply the changed source files over the baseline revision when reviewing
outside the working copy. The ZIP preserves relative paths and includes
raw inputs and observations, the reproduction scripts and an integrity
manifest. Benchmark executables and Cargo outputs live under `target/`.

Suggested commit message

```text
Add world restitution policies and dynamic-body impulses
```
