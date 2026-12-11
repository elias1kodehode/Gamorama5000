# Verification of transactions and angular motion

Baseline revision `05a3da674a3064450e6dffb6a63d90205e83a3c0` on
`feature/physics-materials-and-impulses`. The previous all-feature suite,
pinned binary digests, timing measurements, replay output and regression
matrices are in the assignment's baseline evidence directory.

## In-place edits

Tests verify a simultaneous radius, mass, friction, restitution and CCD
edit, final collider inertia, an independent analytical impact fraction,
and the expected rebound speed. A rejected wall-growth proposal and a
late invalid operation leave already established contacts and delivered
observations intact. Subsequent steps agree with an untouched fork
through preexisting warm-cache hits. The multi-body fixture swaps
two occupied locations by testing their final states together.
Tests cover touch policy, sensor masks, in-place handle preservation,
stale and foreign handles, no-op and material-only index reuse,
geometry-change contact endings, and restore and fork isolation.
The hypothetical construction test transforms a fork and queries the
proposed rotor sweep, steps it, then discards it. The original world
retains its previous hit and tick.

## Angular geometry and sensor intervals

The rotational query tests compare a closed-form side contact against
both the public closest hit and physical CCD. They cover full turns,
target filtering, equal-time ordering, excluded geometry, initial overlap,
a genuinely clear sweep, an endpoint-domain tangent, a deliberately
exhausted sample budget and a spinning-circle analytical cast. A
subsequent physical step matches the untouched world bit for bit.

The angular sensor matrix contains 768 fixtures at 30, 60, 120 and
240 Hz. It varies aspect ratios, small target radii, initial angles,
turn direction, centers, speeds, translations and up to three full
turns. Source fixtures and signed transition sequences are preserved.

| Reference group | Cases | Method |
| --- | ---: | --- |
| Stationary-center side contact | 192 | Analytic side angle at each alignment modulo pi |
| Radially separated disk | 96 | Circumscribed tip radius plus disk radius |
| Exact tip tangent | 48 | Radial tip-contact construction |
| Near-corner hit | 48 | Independent point-to-polygon reference |
| Combined translation and rotation | 192 | Independent point-to-polygon reference |
| Both rectangles translate and rotate | 192 | Independent world-vertex polygon projections |

For mesh comparisons, 32,768 subintervals provide independent sign
witnesses. Bisection refines each witnessed transition. The mesh can
miss visits so short they fall entirely between samples. The engine
itself uses interval proofs and does not use the mesh. The raw matrix
also records an independent first-root classification. In the final
matrix 729 cases had complete classified coverage, with no missing
or false transitions in those cases and a maximum witnessed fraction
difference of about 5.98e-10. Thirty-nine exact tangencies produced
explicit coverage gaps and no false visits. The other nine tangent
cases were clear. No matrix ticks were rejected.

Separate integration fixtures verify complete double-sided gate passes
during one and three revolutions with either endpoint opted in,
persistent center overlap and budget exhaustion. A recorded physical
impact generates spin that produces the subsequent sensor entry.
Observer-on and observer-off motion and physical impacts agree. A
rejected angular transition budget leaves the state and observations
untouched, and succeeds on deterministic retry after increasing the
delivery bound. Angular coverage gaps survive snapshot and fork
semantics independently of the physical collision clock.

## Compatibility and reproduction

The prior 384-case translation CCD matrix, 768-case angular CCD matrix,
768-case translation sensor matrix, 120-tick prediction fixture and
6,600 default/material/query/observation replay ticks match the baseline
byte for byte. The 41 inherited post-impact velocity rejects in the
physical angular matrix are preserved. The existing angular sensor
fallback regression now explicitly selects its endpoint-only setting
and verifies the same coverage-loss behavior.

~~~powershell
cargo fmt --all -- --check
cargo check --offline --locked --workspace --all-targets --all-features
cargo clippy --offline --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --offline --locked --workspace --all-targets --no-default-features -- -D warnings
cargo test --offline --locked --workspace
cargo test --offline --locked --workspace --all-features
cargo test --offline --locked --workspace --no-default-features
cargo test --offline --locked -p gamorama5000-engine --no-default-features
cargo test --offline --locked --release -p gamorama5000-engine --test physics_geometry_regression --test physics_stability --test physics_sensors_snapshots --test physics_transactions --test physics_angular_queries
cargo test --offline --locked --release -p gamorama5000-engine physics::simulation::ccd::tests
cargo build --offline --locked --workspace --all-features
cargo build --offline --locked --release --workspace --all-features
cargo run --offline --locked --release -p gamorama5000-benchmark --example physics_transactions_angular_queries -- matrix
~~~

The runner `python -B benchmark/physics_transactions_angular_queries.py`
compares pinned Windows executables and produces raw and summarized
timings. Use `--verify-only`, `--measure-only` and `--candidate PATH` to
select phases and the candidate executable directory. Build the previous
examples in an independent checkout of the baseline revision, then
place them under `target/physics-transactions-angular-queries/baseline`.
The exact executable names and hashes are in the binary inventory.
Build those examples plus `physics_transactions_angular_queries` on the
candidate source. The public guide contains native launch controls and the
owner smoke checklist.

Suggested commit message

`Add atomic physics edits, public rotational sweeps and angular sensor intervals`

## Sustained performance

Windows build 26300.9974, Intel Core i9-12900KF and rustc 1.100.1.
Four shuffled trials of 240 recorded calls or ticks followed 50 warm-ups
per case. Default-step comparisons retain 220 steps after warm-up per
trial. There are 33,760 timed records after warm-up. Values are in ?s.

| Workload | Mean | Median | P95 | P99 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: |
| edits ? active | 0.24 | 0.20 | 0.30 | 0.30 | 2.00 |
| edits ? clearance | 0.36 | 0.40 | 0.40 | 0.40 | 2.20 |
| edits ? geometry | 0.31 | 0.30 | 0.50 | 0.60 | 2.00 |
| edits ? individual | 0.03 | 0.00 | 0.10 | 0.10 | 0.10 |
| edits ? individual-velocity | 0.03 | 0.00 | 0.10 | 0.10 | 0.10 |
| edits ? large-clearance | 339.21 | 327.20 | 401.00 | 546.90 | 868.30 |
| edits ? material | 0.29 | 0.30 | 0.30 | 0.40 | 0.40 |
| edits ? multi | 12.13 | 10.90 | 17.30 | 25.60 | 50.20 |
| edits ? rejected | 0.41 | 0.40 | 0.40 | 0.40 | 54.60 |
| edits ? velocity | 0.29 | 0.30 | 0.30 | 0.50 | 12.30 |
| queries ? budget | 0.33 | 0.30 | 0.40 | 0.40 | 2.90 |
| queries ? clear | 5.55 | 5.40 | 5.50 | 6.00 | 75.50 |
| queries ? dense | 644.90 | 615.60 | 794.70 | 1010.90 | 1541.20 |
| queries ? large | 2.72 | 2.50 | 5.10 | 5.30 | 29.80 |
| queries ? single | 2.87 | 2.50 | 5.20 | 6.90 | 52.90 |
| queries ? small-angle | 0.11 | 0.10 | 0.20 | 0.20 | 1.50 |
| queries ? tangent | 28.20 | 27.20 | 29.40 | 56.20 | 279.10 |
| sensors ? budget | 1.95 | 1.50 | 1.60 | 3.40 | 247.60 |
| sensors ? ccd | 1547.38 | 1495.25 | 1808.70 | 1987.20 | 2198.20 |
| sensors ? clear | 2.93 | 2.90 | 3.00 | 3.00 | 25.10 |
| sensors ? dense | 361.80 | 346.55 | 452.80 | 600.80 | 970.70 |
| sensors ? details | 366.11 | 346.50 | 460.20 | 678.60 | 795.90 |
| sensors ? full | 16.09 | 15.35 | 16.10 | 35.20 | 157.90 |
| sensors ? multi-revolution | 48.22 | 45.90 | 52.80 | 77.70 | 437.00 |
| sensors ? off | 0.96 | 1.00 | 1.00 | 1.00 | 1.30 |
| sensors ? single | 8.56 | 7.70 | 9.60 | 23.00 | 210.90 |

Transactional staging uses two temporary vectors. A warmed single
velocity edit reported 400 payload bytes, compared with 800 bytes for
combined mass/shape or the active-contact material fixture. The 64-body
batch reported 51,200 bytes. The individual calls completed around the
clock's resolution and require less staging. The transaction validates
the complete batch and applies no partial change. Large clearance
examined 10,001 target records per operation and took 327.2 ?s median.
The major cost is scanning final-world geometry. The design keeps that
cost opt-in while leaving ordinary non-clearance batches localized.

The warm 10,000-static sweep tested one narrow candidate across 27
tree visits with 47 angular samples. The dense sweep tested 221
candidates and 11,549 samples. The tangent case took 677 samples
and consistently reported inconclusive. The public query returns one
value with fixed stack search storage and reuses the ordinary derived
collision tree. Query timing here uses a warmed index.

The full-turn sensor took 261 samples to publish four events.
Twenty-four independent gates took 6,264 samples and retained 30,080
workspace bytes. The physical CCD workload had 24 CCD impacts and 288
sensor transitions with 19,104 angular samples. Sensor work made up
roughly 1.43 ms of its 1.50 ms median total. Dedicated budget tests
published coverage loss with one sample and did not reject. All ordinary
profiled workloads completed. Timings report retained vector payload
and work counts without allocator call instrumentation.

| Default step | Baseline median | Candidate median | Baseline P95 | Candidate P95 |
| --- | ---: | ---: | ---: | ---: |
| free | 5.40 | 5.50 | 5.60 | 5.70 |
| bounce | 1.30 | 1.20 | 1.70 | 1.70 |
| sparse | 114.35 | 113.55 | 135.10 | 128.80 |
| stack | 92.90 | 92.10 | 113.80 | 114.10 |
| dense | 1107.40 | 1088.25 | 1409.30 | 1352.00 |

The default-step medians had no consistent directional movement across
fixtures. Replays were byte-identical. The raw summaries preserve tails
and reject counts so comparisons can be repeated on another machine.

## Final gates and sandbox

Formatting, both strict Clippy profiles, all-target compilation,
default, all-feature, no-default and headless tests, and both workspace
builds passed. The all-feature workspace run passed 613 tests and
doctests. The final focused debug and release suites passed all 15
transaction and angular cases, including the added rebound control.
All 24 established CCD focused tests and nine release geometry/stability
regressions passed. The final Windows trace contains 22 verified
actions and 15 native screenshots covering all three laboratories.

Follow-up optimization targets are read-only candidate acceleration for
large clearance batches and tighter work ordering for dense angular
queries and repeated sensor segments. Retain coverage classification
and pinned compatibility evidence while evaluating these changes.
