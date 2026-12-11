# Rotational CCD verification

Baseline revision `0acc6e063def82b41f69d90063f573ea74febc18` on
`feature/physics-materials-and-impulses`. The focused baseline test shows
that a rotating candidate is counted and discarded. Baseline workspace
tests, raw timings, replay files, and the prior assignment records are
in `evidence/physics-rotational-ccd`.

## Analytical and independent checks

The focused Rust tests cover a stationary-center paddle in both directions,
including a world offset near the supported coordinate limit. For a disk at
distance R and polar angle φ, first side contact occurs when the box angle
is φ − asin((half-width + radius) / R) for positive rotation. The kinematic
paddle transfers the resulting contact-point normal velocity through the
engine impulse. Equality of total momentum, angular momentum and energy
is checked for an elastic, frictionless dynamic pair. Additional fixtures
cover a tight near miss, an unresolved exact tangent with deterministic
rollback, contact generated after an off-center first impact, symmetric
simultaneous hits, an independent simultaneous linear hit, and two full turns
containing sequential hits. The existing stack, material, event, rollback,
and peg-chain tests remain in the focused set.

The independent matrix builds world-space polygon vertices and uses an
edge-distance or polygon-projection reference. It samples 32,768
subintervals and bisects the first witnessed sign change. A clear result
requires the minimum sampled distance to exceed the speed bound over half
a grid cell. An unobserved crossing below that bound is identified as
unresolved. A witnessed root identifies a crossing within its grid cell.
The mesh cannot independently exclude a subtler earlier crossing in every
witnessed case. Circle/paddle angle, normal and impulse have separate
closed-form tests.

| Seeded group | Purpose |
| --- | --- |
| 0 | Rotating box and circle, kinematic or dynamic paddle |
| 1 | Corner grazes with signed radial clearance around the tip |
| 2 | Translation of both partners with a rotating box |
| 3 | Rotating box against fixed-orientation dynamic box |
| 4 | Translating, counter-rotating rectangles |
| 5 | Radially clear circles |

Each group has 32 seeded cases at 30, 60, 120 and 240 Hz. The inputs vary
turn direction, angle, phase, sizes, thinness, velocity, mass, and
restitution. In 768 cases the independent reference found 552 first
crossings, 191 certified-clear cases, 13 initial contacts and 12
reference-unresolved cases. The engine accepted 727 ticks. All 511
witnessed crossings that completed a tick produced an impact, and two
initial-contact fixtures produced later impacts after release. All 191
certified-clear cases remained free of impact. Each of the 41 rejected
cases exceeded the existing post-impulse velocity domain on a tiny
dynamic box. The complete CSV retains all rows and individual inputs.
The earlier implementation additionally failed 121 angular searches.
The moving-face bound removed those failures without increasing the
sample limits or relaxing the witness rule.

The largest first-impact fraction difference for witnessed comparisons
was about 9.3e-10 of a tick. The matrix records normal, gap, momentum
and energy deltas independently. For fixtures beginning in contact,
a later impact follows a solver-altered trajectory, so its reference
gap on the original trajectory is unsuitable for a first-crossing
accuracy comparison.

All 768 per-case comparisons agreed with and without repeated geometry
queries and detailed contact tracking. Complete repeated matrix output
was byte-identical on this toolchain. The original 384 translational
cases and 6,600 default replay ticks also matched the pinned binaries
byte for byte, including the detailed contact/query replay. Comparison
uses strict ordered output; physical comparison against the geometric
reference uses tolerances.

## Running the checks

~~~powershell
cargo fmt --all -- --check
cargo check --offline --locked --workspace --all-targets --all-features
cargo clippy --offline --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --offline --locked --workspace --all-targets --no-default-features -- -D warnings
cargo test --offline --locked --workspace
cargo test --offline --locked --workspace --all-features
cargo test --offline --locked --workspace --no-default-features
cargo test --offline --locked -p gamorama5000-engine --no-default-features
cargo test --offline --locked --release -p gamorama5000-engine --test physics_geometry_regression --test physics_stability
cargo test --offline --locked --release -p gamorama5000-engine physics::simulation::ccd::tests
cargo build --offline --locked --workspace --all-features
cargo build --offline --locked --release --workspace --all-features
cargo run --offline --locked --release -p gamorama5000-benchmark --example physics_rotational_ccd -- matrix
~~~

The review runner is `python -B benchmark/physics_rotational_ccd.py`.
It compares the pinned Windows executables under
`target/physics-rotational-ccd` and supports `--verify-only`,
`--measure-only`, `--candidate` and `--preopt`. Build the three baseline
examples named in `candidate/binaries.json` from the starting revision
in an independent checkout and name them
`baseline-physics_ccd.exe`, `baseline-physics_materials.exe`,
and `baseline-physics_ccd_observation_replay.exe`. The pre-optimization
binary was retained in the local target directory, with its measurements
and matrix preserved as review evidence. The archive includes the final
reproducible benchmark source and final raw evidence.

Owner smoke checklist and the native launch and screenshot commands are
in [the public guide](PHYSICS_ROTATIONAL_CCD.md). The current assignment's
generated angle, impact orientation, timing and motion are shown in its
native traces and ten captures. The final gate logs provide the precise
test counts and toolchain output.

Suggested commit message after owner review

`Add bounded rotational continuous collision detection for rectangles`

## Sustained timing

Each row covers four interleaved trials of 300 measured ticks with 50 warm-up ticks
per trial. Fixtures reset outside the measured interval. CPU is an Intel Core
i9-12900KF with 24 logical processors, Windows build 26300.9974 and rustc
1.100.1 x86_64-pc-windows-msvc. Step costs are in microseconds.

| Candidate workload | Mean | Median | P95 | P99 | Max |
| --- | ---: | ---: | ---: | ---: | ---: |
| CCD disabled | 1.01 | 0.90 | 1.60 | 2.00 | 5.90 |
| Analytical translation | 2.60 | 2.40 | 2.90 | 5.80 | 47.30 |
| 10,000 statics, CCD disabled | 345.88 | 301.40 | 548.30 | 704.40 | 989.90 |
| 10,000 statics with angular CCD | 374.89 | 322.30 | 597.40 | 760.60 | 1029.10 |
| 32 paddles and 256 circles | 7349.60 | 7234.90 | 8239.50 | 9329.70 | 10982.80 |
| Factory with detailed contacts | 7387.68 | 7247.50 | 8474.90 | 9363.00 | 11421.50 |
| 128 dynamic rectangle pairs | 2638.46 | 2529.50 | 3341.10 | 3762.40 | 6202.80 |
| Small-angle sweep | 1.56 | 1.30 | 2.60 | 5.20 | 45.10 |
| High angular velocity | 10.40 | 9.20 | 13.70 | 38.70 | 217.30 |
| Clear near-graze | 4.13 | 3.20 | 6.60 | 12.50 | 231.40 |
| Successive angular impacts | 44.84 | 37.90 | 79.20 | 107.10 | 343.50 |
| Mixed translation and rectangle rotation | 1476.42 | 1349.60 | 2023.60 | 2288.40 | 3371.00 |
| Unresolved tangent | 57.17 | 49.20 | 105.60 | 133.80 | 293.60 |
| Impact advance cap | 24.09 | 20.20 | 47.00 | 88.90 | 238.50 |

The near-graze median fell from 14.90 to 3.20 ?s, and the median
sample count fell from 551 to 35. An unresolved tangent fell from
517.00 to 49.20 ?s median while preserving rejection. The dense factory
median rose from 6.63 to 7.23 ms as the sample count fell from 112,996
to 75,470. The 128 dynamic-box-pair median rose from 1.44 to 2.53 ms.
Its angular TOI phase accounted for 2.15 ms of the final median.
The added moving-face arithmetic eliminates failures in shallow
contacts, and is the next target for dense-scene profiling.

The 10,000-static workload added about 21 ?s median with CCD enabled.
It examined two swept candidates and resolved one impact per tick.
Median ordinary index synchronization was about 82 ?s in both modes.
The factory examined 5,592 candidates across all sweeps, including
persistent pairs and pairs that produced no impulse, and recorded
384 impacts. Per-phase preparation, traversal, TOI, resolution and
advancement costs and tree work are in the raw profile. The measured
factory reserved about 540 KiB of warmed CCD workspace. Successful
profiles showed no post-warm-up growth in CCD capacity or reported
ordinary scratch. Capacity growth is a proxy for buffer allocation.
The run did not instrument allocator call counts.

Every tangent and forced advance-limit tick rejected as intended.
Successful workloads had zero rejected ticks. Failed steps retain
wall time and diagnostics and have no published phase or search counts.

## Final gates and native runs

Formatting, compilation, both strict Clippy variants, and both
workspace builds passed. Default and no-default workspace checks
each ran 483 passing tests and doctests. All-feature checks ran 589.
The headless engine ran 352. Release checks passed 24 focused CCD
tests and nine geometry/stability regressions. Both native modes
completed all nine presets and the control checks using the final
release binary. Raw logs, 20 screenshots and per-run executable
hashes are included in the archive.
