# Physics performance engineering

Baseline revision `315b2417acf2707dac3b95b7ee19534909ab38ed` was clean on
`feature/physics-materials-and-impulses`. The pinned and candidate release
executables use the same benchmark inputs, Cargo release profile and lockfile.
The measurement machine used an i9-12900KF, 24 logical processors, Windows
build 26300.9974, the High Performance power plan and Rust 1.100.1
(`x86_64-pc-windows-msvc`). Machine information, build options and executable
hashes accompany the raw data. Headless paired timings ran without a native
sandbox or candidate build in progress. Other OS activity was uncontrolled.

## What changed

- Angular CCD and sensor search carry pair-invariant speed, radii and face
  terms through interval refinement. Both endpoints reuse axis projections.
  The entry and release paths compute the particular bound they use. The
  original chronological subdivision, tolerances, operation ordering for
  each bound, witness refinement, and numerical failure paths are retained.
- Existing query trees now record up to 16 explicit dirty collider identities.
  Geometry and policy refresh follow the original dense order before the next
  query. Structural changes, integration and overflow use a full refresh.
  A material-only edit leaves the geometry index current.
- Transactions read the warmed tree plus proposed geometry and pending edits.
  They exclude old geometry for every participant in the draft and choose
  blockers in the original dense order. Cold scans reject distant records
  with outward-rounded coarse extents. A transaction that could reach the
  historical check cap follows the dense scan so its cap and blocker precedence
  are preserved. Validation leaves the derived tree and live world untouched
  on failure. The clearance counter reports records actually examined.
- Closest angular sweeps can apply a strict moving-face bound from the
  start to an already confirmed hit fraction. If a target cannot be excluded,
  the existing full-interval search computes its result, including uncertain
  candidates that could precede the winner. Equal-fraction hits keep the
  existing identity order. An explicit reduced sample budget uses the previous
  search order and work. The prefix enclosure uses neither a new tolerance
  nor a separation sample.
- Bulk tree partitioning caches the same fat-bound centers and identity keys
  that the selector previously reread at every comparison. The selector keeps
  the same median and total ordering. Each order record is 32 rather than 4
  bytes on the measured target, an additional 280,000 transient bytes for a
  10,000-leaf cold build. A swept tree retains its order buffer and reports
  the corresponding capacity increase. The snapshot image retains identical
  content and payload size. Forks and restored worlds still build independent
  indexes.

## Profiling and reproducibility

The [headless runner](../benchmark/physics_performance.py) preserves every
CSV sample, including outcomes, work counts and memory fields. It shuffles
case order with a fixed seed and alternates execution order on each trial.
The main comparison uses three paired trials. Benchmarks apply their own
warm-ups, with an additional 32 samples discarded for translational timing,
50 for query synchronization, and 40 for default timing. Factory runs discard
40 ticks and keep 180 or 1,440. The extended prediction fixture discards eight
complete operations, then measures twelve per trial. The summary JSON carries
trial-specific distributions and combined mean, median, population standard
deviation, P90, P95, P99 and maximum. Phase measurements use opt-in elapsed
wall-clock scopes. These scopes record elapsed time on the calling thread
and cannot attribute stalls or CPU cycles to individual instructions.

From the repository root, with the pinned release binaries preserved in
`target/physics-performance/baseline`:

```powershell
cargo build --offline --locked --release --workspace --all-features --all-targets --target-dir target/physics-rotational-ccd/candidate-build
python -B benchmark/physics_performance.py compare --trials 3 --label final-timings
python -B benchmark/physics_performance.py report --label final-timings
python -B benchmark/physics_performance.py verify
```

To recreate the pins, archive the baseline revision to a disposable source
tree under `target/`. Copy `benchmark/examples/physics_performance.rs`
from this assignment into that tree to build the new harness against the
unchanged baseline engine. Build the benchmark examples with
`cargo build --offline --locked --release -p gamorama5000-benchmark --examples --all-features`
and place their executables in the baseline directory. Copy the resulting
`physics_performance.exe` into `physics_performance_extended.exe` as well.
The two preserved factory executable names record the initial and extended
harness builds separately. Their shared factory command uses the same setup
and schedules. The comparison needs neither a custom linker configuration
nor third-party profiling binaries.

## Bottlenecks and decisions

- The dense rotor fixture spent roughly 5.1 ms of its baseline 7.0 ms median
  in time-of-impact searches. Preparation, traversal and resolution accounted
  for most of the rest. It carried 5,592 candidates, 2,744 angular searches,
  75,470 separation samples and 384 impacts per measured tick in the baseline
  configuration. Resolution and contact networks were secondary to the search.
- Combined CCD and angular sensors spent roughly 1.43 ms of a 1.49 ms median
  in observation. Each tick performs both physical impacts and repeated sensor
  entry and exit refinement over accepted advancement segments. The retained
  arithmetic reuse also improves this path. The CSVs report observation
  candidates, samples, transitions, gaps and resident workspace. Persistent
  overlap and coverage loss retain their published meanings.
- Spatial refresh dominated the edited-point query. Clearance incurred a
  full-world scan even after warming the same tree via a query. The largest
  timing gain requires a complete maintained tree and a spatially selective
  clearance volume. Cold scenes and dense overlapping volumes take more work.
- Cold query and cold first tick were much more expensive than capture or
  either kind of fork. With no solver work needed in the large static
  fixture, their similar time pointed to index reconstruction. Caching keys
  improved both with a scratch-memory trade-off. Copying the warmed tree
  would carry a second proxy and node allocation per image, lose its benefit
  after structural changes, and alter history-dependent query work. No
  shared or copied index was retained.
- WPR and xperf were present. The observations use engine scopes and work
  counters. No ETW instruction sampling or allocator-hook profile was
  collected. Costs inside TOI and sensor search such as trig, interval
  refinement and signed separation remain combined. Capacity growth and
  reserved bytes describe vector payload, with allocation frequency and
  process RSS unmeasured. Native CPU draw-submit timing excludes GPU work.

## Final results

| Workload | Baseline median | Candidate median | Baseline P95 | Candidate P95 |
|---|---:|---:|---:|---:|
| Dense rotor factory | 7.006 ms | 6.505 ms | 7.730 ms | 6.776 ms |
| 128 dynamic rotational rectangle pairs | 2.475 ms | 1.750 ms | 3.152 ms | 1.968 ms |
| Mixed translation and rotation | 1.361 ms | 1.021 ms | 1.493 ms | 1.139 ms |
| Combined CCD and angular sensors | 1.479 ms | 1.213 ms | 1.733 ms | 1.424 ms |
| Dense public rotational sweep | 615.4 µs | 127.1 µs | 710.2 µs | 135.1 µs |
| Edited-point query, 10,000 statics | 81.2 µs | 0.6 µs | 90.4 µs | 0.6 µs |
| Warm clearance, 10,000 statics | 326.8 µs | 0.4 µs | 382.4 µs | 0.5 µs |
| Cold clearance, 10,000 statics | 327.2 µs | 77.1 µs | 401.5 µs | 85.2 µs |
| Translational CCD factory | 1.219 ms | 1.060 ms | 1.488 ms | 1.329 ms |
| Practical factory, 256 projectiles at 240 Hz, 4% CCD | 320.8 µs | 309.0 µs | 451.4 µs | 437.0 µs |
| End-to-end 30-tick prediction | 2.393 ms | 2.348 ms | 2.913 ms | 2.555 ms |
| End-to-end 120-tick prediction | 8.365 ms | 8.093 ms | 8.773 ms | 8.951 ms |
| End-to-end 240-tick prediction | 14.968 ms | 14.445 ms | 15.979 ms | 15.186 ms |

First cold query after restoring 10,000 colliders fell from 3.489 to
2.914 ms, and first cold tick from 3.872 to 3.296 ms. Direct fork measured
479 to 483 µs. Snapshot capture measured 451 to 457 µs. The contact-stack
capture was sensitive to trial conditions. An interim run measured
1.50 to 5.65 µs, an eight-trial recheck measured 9.00 to 5.30 µs, and the
final run measured 9.20 to 1.50 µs. The data supports no stable speedup
claim for that phase. Dense, stack, sparse and free default simulation
medians rose by up to 1.9%. The bounce microbenchmark rose by 0.1 µs.
Totals and tails are available for both builds.

The dense rotor factory's candidate mean, P95 and P99 used 157%, 163%
and 175% of a 4.167 ms interval. Its worst attempt used 190%. This is a
headroom comparison with the existing rotor fixture, which runs at 60 Hz.
The actual 240 Hz, 4% CCD fixture committed all 1,440 measured attempts in
each of three runs. Mean, P95 and P99 used 7.9%, 10.5% and 12.8% of a
240 Hz interval, and the maximum was 16.8%. Its 8% CCD counterpart
rejected 412 attempts per run at the existing impact-advance cap.
The higher CCD stress schedules continue to reject even when their
measured wall time falls inside the interval.

Both engines agree on the 384 translational cases, three 768-case matrices,
120 prediction ticks, 600 observation replay rows and 6,600 standard replay
ticks. All 41 rotational limit rejections and 39 angular-sensor coverage
gaps retain their classifications. The seeded clearance corpus was also
executed independently against the pinned engine and final candidate.
All 36 bitwise pose and blocker records match. The final factory and
extended prediction datasets compare digests and outcomes per trial.

The [experiment register](../evidence/physics-performance/experiment-register.md)
records the isolated trials, rejected alternatives and evidence. The
[complete comparative table](../evidence/physics-performance/comparative-results.md)
contains timings for every workload, work and memory counts where instrumented,
and breakdowns for snapshot and prediction phases.

## Game integration

Use CCD on dynamic movers whose relative travel crosses collision geometry
during a normal game tick. Thin obstacles and fast kinematic rotors can make
angular search necessary even when only visitors opt in. Size work by the
number of simultaneous advancing impacts and local candidates as well as
the number of bodies. Keep intentionally crowded stress cases in CI since
they expose advance-cap behavior hidden by good average timing. Treat 4.167 ms
as the whole 240 Hz physics interval and reserve headroom for engine work
that runs alongside it.

Enable continuous sensors where game logic needs between-tick entries and
exits. A rotating gate can revisit the same object multiple times in a tick.
Consume coverage-loss observations and final occupancy if gameplay requires
a complete traversal history. Enable detailed contacts when mechanics need
contact points, impulse estimates or lifecycle transitions. Benchmark the
features that actually run together.

A fork allocates independent component and history storage. Include
snapshot capture when used, initial query, first tick, hypothetical
insertion, simulation, and destruction in prediction budgets. Additional
resident branches multiply memory. The extended fixture runs each branch
in deterministic tick order and compares per-trial trajectory and
observation digests. It measures co-resident branches on one thread.
Parallel independent branches are a future engine-integration study.
Single-pair parallelism would require deterministic result reduction,
explicit handling of the shared sample budget and tests for simultaneous
impact networks. SIMD-friendly pair batches would need a new measured
data layout before replacing the scalar guarantees.

## Native laboratory

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text,profiling -- --physics-performance
```

Select `1`–`7` for discrete, translation CCD, rotation CCD, sensors,
combined, query and edit, or snapshot and prediction. Use Up/Down for
32/64/128/256 projectiles, F for 60/120/240 Hz, C for CCD, S for continuous
sensors, D for detailed contacts, and X for the dense stress setting.
These changes reset the fixture with the selected options. P pauses or
resumes, N steps once when paused, and R resets. The 10,000-static query
preset renders a subset of the pegs while queries and clearance use all
records. The prediction preset displays the last measured branch path.

Step statistics use time around `PhysicsWorld2d::step` and include rejected
attempts. The graph uses the latest 180 attempts. Impacts, candidates and
observation counts reflect the last successful report. The frame metric is
measured from redraw callback deltas, including presentation pacing. Update
includes physics and sandbox logic. Draw submit times CPU command creation.
The trace and HUD report completed simulation ticks per elapsed second.
GPU execution and scanout are outside the measured draw-submit interval.

The Windows capture script verifies the seven modes, captures their own
window, and records per-second timing windows and control actions:

```powershell
python -B sandbox/tools/capture_physics_performance.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
```

The release capture used an RTX 5070 with Vulkan. The 32-projectile
Combined preset ran at about 120 committed ticks/s with roughly 16.7 ms
frame intervals. The additional 256-projectile Combined recording at
240 Hz committed 27 ticks before hitting the advance cap repeatedly.
The later windows measured zero committed ticks/s with frame intervals
near 16.7 ms. The frame and step timings describe the two observed
workloads on this machine. Screenshots and raw traces are under
`evidence/physics-performance/native`.

For an owner smoke test, switch through all seven presets and look for the
running step and achieved-rate counters. In Combined, inspect impacts,
angular samples and transitions. In Query / edit and Prediction, inspect the
separate measured costs. Press P then N and check that one attempt is made.
Change count and rate, enable X, and observe the rejection and scheduling
counters under stress. Reset to repeat a fixture.

Suggested commit message is `Optimize angular physics search, spatial edits and bulk tree rebuilding`.

