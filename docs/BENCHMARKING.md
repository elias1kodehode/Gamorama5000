# Rendering benchmark methodology

Run the benchmark from the workspace root with a release build. Keep the
workload, shape count, seed, radius range, motion, and measurement settings
the same when comparing runs. Record the build and machine metadata printed in
the report with each result.

```powershell
cargo run --release -p gamorama5000-benchmark -- --mode cpu --workload mixed --count 1000 --seed 12345 --radius small --motion static --warmup 1 --duration 2 --csv target/006c-cpu-mixed.csv
cargo run --release -p gamorama5000-benchmark -- --mode window --workload mixed --count 1000 --seed 12345 --radius small --motion static --warmup 1 --duration 2 --csv target/006c-window-mixed.csv
```

## Workloads

| Workload | Shapes |
| --- | --- |
| `empty` | No shapes. Measures dispatch and frame overhead. |
| `rectangles` | Filled rectangles. |
| `circles` | Filled circles in a selected radius range. |
| `rings` | Outlined circles. |
| `lines` | Thick line segments. |
| `mixed` | Filled rectangles, circles, rings, lines, triangles, and rectangle outlines. |
| `overdraw` | Translucent shapes with a common overlapping region. |

The seed fixes the generated scene properties. `--motion static` holds shapes
in place and `--motion moving` changes their positions through the run.
`--radius small` and `--radius medium` select two radius ranges for workload
shapes based on circles. The report includes the precise workload parameters.
Use `--help` for option limits and defaults.

## Measurement boundaries

- CPU mode exercises the production drawing calls, geometry expansion, and
  byte serialization in a fixed 1280 × 720 logical viewport. It measures
  iterations and CPU-side throughput independently of a display or GPU.
- Window mode uses a native window and the existing 60 updates-per-second
  schedule. The report records actual logical and physical dimensions, DPI
  scale, graphics adapter, backend, and present mode when available. Start
  the run in a visible window and leave its size, scale, and visibility alone.
- Warm-up exercises the same workload so reusable resources can reach a
  steady size. Measurement starts afterward. The report records both requested
  and actual durations. Each operation belongs to the interval in which it
  starts. An operation that starts during measurement still counts if it
  finishes after the time limit. CPU mode stops at 20,000 measured samples if
  it reaches that count first.
- Window mode preallocates room for 8,192 update samples and 8,192 redraw
  samples. An overflow, an early close, a resize, a scale change, or a
  non-drawable window during warm-up or measurement invalidates a native
  comparison. Ordinary temporary surface acquisition failures are counted and
  included in valid runs.

## Reading results

The CPU stage timings cover the workload's application callback, production
geometry generation, and serialization. Native measurements also include
buffer growth, `write_buffer`, surface acquisition, render encoding, queue
submission, presentation calls, and total redraw time. The native GPU API
stages measure caller-side CPU time, including time spent waiting inside those
calls. A presentation is counted when submission and presentation calls
complete without a reported error. Presentation intervals are measured between
those completions.

The report includes updates, successful presentations, skipped redraws,
recoverable surface failures, and work counters such as primitives, vertices,
triangles, bytes, buffer capacity and growth, and draw calls as applicable to
the mode. Compare CPU times with the 60 Hz frame budget of about 16.67 ms.
Use CPU mode to compare geometry costs and native mode to inspect how redraw
and presentation behave with a particular window and adapter.

Distributions show sample count, mean, median, nearest-rank p95 and p99, and
minimum and maximum. Nearest rank uses the observation at position
`ceil(percentile × sample count)` in ascending order. With very few samples,
high percentiles can equal the maximum. An empty distribution has count zero
and unavailable summary values.

`--csv PATH` writes the same metadata, measurements, and distribution
summaries as labeled rows. The columns are `section`, `metric`, `unit`,
`value`, `count`, `mean`, `median`, `p95`, `p99`, `min`, and `max`. Empty
distributions have blank summary columns, and unavailable scalar values are
marked `unavailable`. Use a distinct path for each run you want to compare.

## Initial Windows baseline

These are observed results on Windows 26H2 build 26300.9974, an Intel Core i9-12900KF with 24 logical processors reported to the process, and Rust 1.100.1. The native runs used an NVIDIA GeForce RTX 5070 through Vulkan and Fifo presentation. Both logical and physical viewport dimensions were 1280 × 720 at scale factor 1. The benchmark ran from the dirty working tree over engine version 0.1.0 and base revision `0a0a197f819318c84d5fe42c6531d66a97171362`. RAM capacity was not obtained from the restricted system query.

All cases used seed 12345. The CPU cases were static with 0.15 s requested warm-up and 0.35 s requested measurement. The native cases used 0.6 s warm-up and 2 s measurement and were static except where marked moving. The suites ran sequentially. Local CSV summaries and console logs are under `evidence/benchmark-006c/`, which Git ignores.

### Workload controls

The ordinary scenes distribute seeded origins across x=64–1184 and y=64–646. Rectangles are 12–42 × 8–30 logical px. Circle radii are 4–8 px in small and 18–30 px in medium, with ring strokes of 1.5–3 and 3–6 px respectively. Lines extend 22–64 px right and −40–40 px vertically, with 4–10 px thickness. Mixed adds 18–40 × 14–34 px triangles and 18–48 × 15–34 px rectangle outlines with 2–4 px strokes. Moving scenes use seeded phases with translations of up to 16 px per axis in a 128-step cycle. Ordinary geometry is opaque and can overlap incidentally at high densities. Overdraw deliberately places 384–448 × 256–320 px rectangles at x=416–448 and y=200–232, using alpha 0.12–0.32, so their covered areas share a large central region.

### CPU-only measurements

Release combined mean milliseconds per iteration, adding command submission, geometry and serialization.

| CPU workload | 100 primitives | 1,000 primitives | 10,000 primitives |
| --- | --- | --- | --- |
| Rectangles | 0.004 | 0.040 | 0.410 |
| Small circles | 0.033 | 0.337 | 3.420 |
| Medium circles | 0.063 | 0.639 | 6.663 |
| Small rings | 0.053 | 0.544 | 5.694 |
| Medium rings | 0.102 | 1.056 | 11.091 |
| Lines | 0.007 | 0.066 | 0.669 |
| Mixed (small radii) | 0.020 | 0.191 | 1.934 |

10,000-primitive release stage means and combined p95 in milliseconds. MiB is serialized volume in CPU mode.

| CPU workload (10,000) | Samples | Vertices/pass | MiB/pass | Submit commands | Geometry | Serialize | Total p95 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Rectangles | 855 | 60,000 | 1.373 | 0.036 | 0.105 | 0.269 | 0.476 |
| Small circles | 103 | 338,976 | 7.759 | 0.066 | 1.757 | 1.597 | 3.744 |
| Medium circles | 53 | 665,580 | 15.234 | 0.067 | 3.315 | 3.280 | 7.206 |
| Small rings | 62 | 677,682 | 15.511 | 0.073 | 2.327 | 3.294 | 5.963 |
| Medium rings | 32 | 1,330,878 | 30.461 | 0.076 | 4.482 | 6.533 | 11.741 |
| Lines | 524 | 60,000 | 1.373 | 0.067 | 0.329 | 0.273 | 0.873 |
| Mixed (small radii) | 181 | 234,453 | 5.366 | 0.050 | 0.810 | 1.075 | 2.183 |

Selected full combined-duration distributions in milliseconds, including the build comparison and the repeat. Empty completed 20,000 samples in 0.003228 s at the retention limit. Its combined mean was about 63 ns, close enough to timer-scale effects to treat as a baseline for loop and instrumentation overhead.

| CPU case | Samples | Wall s | Mean | Median | p95 | p99 | Min | Max |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Mixed 1,000 release | 1,827 | 0.3500 | 0.191 | 0.183 | 0.224 | 0.423 | 0.179 | 0.757 |
| Mixed 1,000 debug | 45 | 0.3576 | 7.945 | 7.867 | 8.555 | 9.089 | 7.667 | 9.089 |
| Medium circles 10,000 release | 53 | 0.3532 | 6.663 | 6.591 | 7.206 | 8.276 | 6.333 | 8.276 |
| Medium circles 10,000 release repeat | 54 | 0.3520 | 6.517 | 6.463 | 6.832 | 6.954 | 6.271 | 6.954 |
| Medium rings 10,000 release | 32 | 0.3549 | 11.091 | 11.004 | 11.741 | 12.196 | 10.667 | 12.196 |

### Native Windows release measurements

All seven controlled cases completed with zero skipped redraws, recoverable acquisitions and interruptions. The application counted 60.0 updates and 60.0 presentations per second over each measured window. Every nonempty case allocated its vertex buffer once during warm-up. Empty used no vertex buffer. There were no measured growth calls. One draw per nonempty presentation agrees with batching.

| Window release scene | Updates | Presents | Vertices/frame | Bytes/frame | MiB/s upload | Peak buffer MiB | Draws |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | 120 | 120 | 0 | 0 | 0.000 | 0.000 | 0 |
| 100 rectangles | 120 | 120 | 600 | 14,400 | 0.824 | 0.016 | 120 |
| 1,000 medium circles, moving | 120 | 120 | 66,522 | 1,596,528 | 91.354 | 2.000 | 120 |
| 1,000 medium rings | 120 | 120 | 133,026 | 3,192,624 | 182.683 | 4.000 | 120 |
| 10,000 mixed | 120 | 120 | 234,453 | 5,626,872 | 321.972 | 8.000 | 120 |
| 120 translucent rectangles | 120 | 120 | 720 | 17,280 | 0.989 | 0.031 | 120 |
| 1,000 medium circles, moving, repeat | 120 | 120 | 66,522 | 1,596,528 | 91.354 | 2.000 | 120 |

Caller-side means in milliseconds, plus p95 of total redraw time. Write is `queue.write_buffer`. Submit and present are API call durations. Total render includes acquire and present, excludes the application update and the reporting collector, and can include other renderer overhead.

| Window release scene | Update | Acquire | Geometry | Serialize | Write | Encode | Submit | Present | Total render | Render p95 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | 0.000 | 0.033 | 0.000 | 0.000 | 0.000 | 0.047 | 0.066 | 0.052 | 0.199 | 0.284 |
| 100 rectangles | 0.001 | 0.035 | 0.002 | 0.003 | 0.024 | 0.052 | 0.070 | 0.054 | 0.242 | 0.350 |
| 1,000 medium circles, moving | 0.010 | 0.034 | 0.326 | 0.335 | 0.181 | 0.064 | 0.076 | 0.057 | 1.076 | 1.256 |
| 1,000 medium rings | 0.010 | 0.040 | 0.443 | 0.689 | 0.330 | 0.060 | 0.081 | 0.057 | 1.702 | 1.963 |
| 10,000 mixed | 0.056 | 0.036 | 0.835 | 1.211 | 0.561 | 0.060 | 0.080 | 0.056 | 2.842 | 3.075 |
| 120 translucent rectangles | 0.001 | 0.035 | 0.002 | 0.004 | 0.024 | 0.049 | 0.070 | 0.049 | 0.235 | 0.288 |
| 1,000 medium circles, moving, repeat | 0.009 | 0.033 | 0.318 | 0.334 | 0.186 | 0.063 | 0.085 | 0.056 | 1.078 | 1.279 |

End-to-end observed intervals in milliseconds. Each distribution skips its first event because an interval requires two endpoints from the measurement window.

| Window release scene | Interval | n | Mean | Median | p95 | p99 | Min | Max |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | Update | 119 | 16.667 | 16.605 | 17.018 | 17.172 | 16.213 | 17.258 |
| Empty | Presentation | 119 | 16.669 | 16.631 | 17.100 | 17.223 | 15.948 | 17.358 |
| 100 rectangles | Update | 119 | 16.668 | 16.560 | 17.034 | 17.095 | 15.049 | 18.186 |
| 100 rectangles | Presentation | 119 | 16.667 | 16.598 | 17.062 | 17.219 | 14.910 | 18.455 |
| 1,000 medium circles, moving | Update | 119 | 16.669 | 16.555 | 17.030 | 17.077 | 16.038 | 17.116 |
| 1,000 medium circles, moving | Presentation | 119 | 16.670 | 16.598 | 17.205 | 17.431 | 15.061 | 18.097 |
| 1,000 medium rings | Update | 119 | 16.666 | 16.530 | 17.023 | 17.069 | 15.943 | 17.566 |
| 1,000 medium rings | Presentation | 119 | 16.667 | 16.581 | 17.231 | 17.577 | 15.745 | 17.906 |
| 10,000 mixed | Update | 119 | 16.666 | 16.520 | 17.011 | 17.059 | 16.289 | 17.101 |
| 10,000 mixed | Presentation | 119 | 16.666 | 16.617 | 17.197 | 17.273 | 16.015 | 17.290 |
| 120 translucent rectangles | Update | 119 | 16.665 | 16.566 | 17.041 | 17.239 | 16.227 | 17.270 |
| 120 translucent rectangles | Presentation | 119 | 16.664 | 16.593 | 17.115 | 17.261 | 16.201 | 17.356 |
| 1,000 medium circles, moving, repeat | Update | 119 | 16.668 | 16.535 | 17.039 | 17.077 | 16.178 | 17.116 |
| 1,000 medium circles, moving, repeat | Presentation | 119 | 16.668 | 16.623 | 17.179 | 17.335 | 16.136 | 17.431 |

### Interpretation and next experiments

- CPU work scaled close to linearly across the tested counts within each shape/radius configuration. At 10,000 shapes, medium circles emitted 665,580 vertices versus 338,976 for small circles. Geometry rose from 1.757 to 3.315 ms and serialization from 1.597 to 3.280 ms. This compares two seeded radius ranges, not a fixed polygon count.
- Medium rings at 10,000 shapes emitted 1,330,878 vertices, nearly twice the medium filled-circle count. Serialization nearly doubled to 6.533 ms while geometry was 4.482 ms, about 1.35 times the filled-circle value. Sharing angular samples between both rims is a plausible reason geometry scales less than the vertex stream. Its 11.091 ms combined CPU mean would use about 67% of a 16.667 ms update budget if run once per tick, before native upload and presentation costs.
- The mixed 1,000 case took 7.945 ms in debug and 0.191 ms in release, about 42× in this comparison. Serialization was the largest measured stage in both builds. Repeat medium circles at 10,000 varied from 6.517 to 6.663 ms combined in CPU mode, while the native 1,000-circle pair averaged 1.076 and 1.078 ms total render. These short repeats describe initial variation rather than a hardware limit.
- Native mixed 10,000 averaged 2.842 ms total redraw and 0.056 ms update callback. Their means sum to about 17.4% of one 60 Hz budget for a representative update/redraw pair. This is a caller-side comparison and is not a measurement of GPU headroom. The same native case uploaded about 322 MiB/s, with geometry, serialization and CPU buffer write the largest timed render stages. The acquire and present call means together were about 0.092 ms. Other API stages may also include waiting.
- The overdraw scene had a much smaller vertex stream and much larger overlapping covered area than the ordinary rectangle case. Their comparable caller-side times and paced rates do not resolve GPU fragment cost. A future controlled sweep should hold vertices and opacity constant while changing covered area and overlap, then use GPU timestamp queries if the platform supports them.
- The first CPU experiment to prioritize is reducing serialization overhead while validating the byte layout and measuring allocations. Separately test cached circle directions at the same segment counts to isolate tessellation cost. Indexed rendering or instancing could reduce ring upload volume, but the current render path already batches to one draw, and their benefit remains a hypothesis until those changes are measured. Use longer repeated runs before relying on tail percentiles from the current short windows.

## Assignment 006C.1 official reference baseline

The project owner independently measured this baseline on committed revision
`64f6994ca5fbb79fab707c275d3529910752d3cb`. The working tree was clean. The
original CSV is preserved locally at `evidence/legacy-target-root/baseline-rings-10000.csv`.

### Original command

```powershell
cargo run --release -p gamorama5000-benchmark -- --mode cpu --workload rings --radius medium --count 10000 --warmup 2 --duration 5 --csv target/baseline-rings-10000.csv
```

### Configuration

- Release build.
- CPU-only benchmark.
- 10,000 medium rings.
- Radius range 18–30 logical pixels.
- Stroke range 3–6 logical pixels.
- Seed 12345.
- Static motion.
- Logical viewport 1280 × 720.
- Two seconds requested warm-up.
- Five seconds requested measurement.

### Observed results

| Metric | Baseline |
| --- | ---: |
| Samples | 455 |
| Iterations/s | 90.835 |
| Command submission mean | 0.077443 ms |
| Geometry generation mean | 4.445717 ms |
| Vertex serialization mean | 6.484982 ms |
| Combined mean | 11.008142 ms |
| Combined median | 10.933900 ms |
| Combined p95 | 11.789000 ms |
| Combined p99 | 12.372200 ms |
| Combined maximum | 13.928300 ms |
| Vertices per iteration | 1,330,878 |
| Triangles per iteration | 443,626 |
| Serialized bytes per iteration | 31,941,072 |

## Assignment 006C.1 experiment design

Use the primary workload above for at least three repetitions in each
configuration. The aspirational target is a combined mean below 5 ms.
Acceptance depends on measured benefit, correctness, and maintainability.

| Configuration | Production path under test |
| --- | --- |
| A | Starting production source at the reference revision. |
| B | Serialization candidate only. |
| C | Circle-direction cache candidate only. |
| D | Both candidates combined, if independently justified. |

Measure A before changing production code. Build distinct release binaries so
repeats can use the same code and run sequentially. Measure B independently
before the cache experiment, restore the original serializer for C, then
measure the combined result if both changes qualify. Use saved binaries to
repeat or alternate comparisons where practical. Attribute savings using the
fresh A repeats and compare stage timings and tail distributions as well as
combined means.

Use identical workload definitions, seed, viewport, quality policy, and
requested timing across each pair. Check vertex and triangle counts and
serialized bytes per iteration before comparing timings. Save every new CSV
to a distinct file under `target/006c1/`. For example, fresh repetitions of
the primary workload can use a timestamped output name.

```powershell
$measurementTag = Get-Date -Format 'yyyyMMdd-HHmmssfff'
New-Item -ItemType Directory -Force -Path target/006c1 | Out-Null
foreach ($repetition in 1..3) {
    cargo run --release -p gamorama5000-benchmark -- --mode cpu --workload rings --radius medium --count 10000 --seed 12345 --motion static --warmup 2 --duration 5 --csv "target/006c1/rings-$measurementTag-rep$repetition.csv"
}
```

The secondary CPU suite covers 10,000 rectangles, lines, small circles,
medium circles, small rings, and mixed primitives, plus an empty workload for
overhead. The native suite covers 10,000 mixed primitives, 1,000 moving medium
circles, 1,000 medium rings, an empty overhead check, and 10,000 moving medium
circles where practical. Use the existing 1280 × 720 logical viewport and
60 Hz scheduling. Prefer ten-second native measurements with selected repeats,
and keep the window visible at its original size.

Record normal termination, usable samples, and validity for controlled
comparison as separate outcomes. A nonempty native run needs at least one
successful presentation for comparison. Slow workloads can be valid. Report
actual elapsed duration, interruptions, omitted samples, and skipped redraws.
All native render times in this comparison measure caller-side CPU activity.

### Fresh A primary runs

The starting HEAD matched the reference revision. The working tree contained
the local `AGENTS.md` continuity update, and production source matched HEAD.
All three repetitions used the reference workload, release build, and timing
settings. Each iteration submitted 10,000 commands, generated 1,330,878
vertices and 443,626 triangles, and serialized 31,941,072 bytes. The individual
CSV files are `evidence/006c1/A-cpu-rings-medium-10000-rep1.csv` through
`evidence/006c1/A-cpu-rings-medium-10000-rep3.csv`.

| Run | Samples | Actual measurement s | Iterations/s | Submit mean ms | Geometry mean ms | Serialize mean ms | Combined mean ms | Combined median ms | Combined p95 ms | Combined p99 ms | Combined max ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A1 | 447 | 5.004575 | 89.318 | 0.076968 | 4.508322 | 6.609791 | 11.1950805369 | 11.13880 | 11.9324 | 12.9675 | 13.5830 |
| A2 | 446 | 5.009006 | 89.040 | 0.075945 | 4.509010 | 6.645137 | 11.2300923767 | 11.07665 | 12.2113 | 12.9816 | 20.8284 |
| A3 | 446 | 5.005070 | 89.110 | 0.076958 | 4.521460 | 6.622714 | 11.2211325112 | 11.09220 | 12.1656 | 13.4522 | 16.5771 |

The three combined means average 11.215435 ms, with a span of 0.035012 ms
or 0.31% of their average. That average is 1.88% higher than the owner's earlier
reference. The fresh A measurements establish the denominator for this session's
optimization comparisons.

## Assignment 006C.1 experiment results

### Environment and sampling

Measurements were taken on 28 November 2026 with Rust 1.100.1, x86-64
Windows 26H2 build 26300.9974, and an Intel Core i9-12900KF with 24 logical
processors. Native runs used an NVIDIA GeForce RTX 5070 through Vulkan, Fifo
presentation, 1280 × 720 logical and physical pixels, and a scale factor of 1.
All comparisons use optimized release binaries with the same base revision.
The working-tree flag is set in these CSVs, including A with the local
continuity instructions. A was built from the committed production source.
The renderer and benchmark source for each variant were measured sequentially.
The cache implementation started after B's independent suite finished.

Times below are milliseconds unless specified. Percentiles come from the
benchmark's existing nearest-rank p95 and p99 method and median from the
middle observation or the mean of the middle two. Each row of sample
statistics represents one run. Summaries across repeated runs average their
means with equal weights. Raw CSVs and console logs are under `evidence/006c1/`.

### Serialization candidates

The original loop extended a byte vector once per component, six times per
vertex. B1 reserves space in the byte vector and appends one 24-byte packed
slice per vertex. B2 stores complete packed records in a vector and borrows
the equivalent byte slice. The typed vector can extend from an iterator with
a known element count, and flattening the nested arrays shares that allocation.
Vector layout bounds limit allocation size and the GPU path still checks
required bytes against the device limit before encoding. Exact byte tests
cover all six components, nontrivial floating-point bit patterns, growth,
empty input and reuse.

The exploratory pilots used the primary workload with 1 s warm-up and 2 s
measurement. B2 was selected for the main suite for its lower observed
serialization cost and small private implementation. B1 remained a pilot.

| Candidate | Samples | Geometry mean | Serialization mean | Combined mean | Combined p95 |
| --- | --- | --- | --- | --- | --- |
| B1 | 264 | 4.455 | 3.068 | 7.600 | 8.122 |
| B2 | 276 | 4.527 | 2.653 | 7.262 | 7.822 |

### Primary CPU comparison

Each run submitted 10,000 commands, expanded 1,330,878 vertices and 443,626
triangles, and serialized 31,941,072 bytes per iteration.

| Run | Samples | Measured s | Iterations/s | Submit mean | Geometry mean | Serialize mean | Combined mean | Median | p95 | p99 | Max |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A1 | 447 | 5.004575 | 89.318 | 0.077 | 4.508 | 6.610 | 11.195 | 11.139 | 11.932 | 12.967 | 13.583 |
| A2 | 446 | 5.009006 | 89.040 | 0.076 | 4.509 | 6.645 | 11.230 | 11.077 | 12.211 | 12.982 | 20.828 |
| A3 | 446 | 5.005070 | 89.110 | 0.077 | 4.521 | 6.623 | 11.221 | 11.092 | 12.166 | 13.452 | 16.577 |
| B1 | 693 | 5.001614 | 138.555 | 0.078 | 4.511 | 2.628 | 7.217 | 7.162 | 7.668 | 8.064 | 9.697 |
| B2 | 689 | 5.000345 | 137.790 | 0.076 | 4.542 | 2.639 | 7.257 | 7.185 | 7.747 | 8.266 | 11.826 |
| B3 | 689 | 5.000976 | 137.773 | 0.075 | 4.539 | 2.644 | 7.258 | 7.161 | 7.778 | 8.937 | 15.969 |
| C1 | 556 | 5.002679 | 111.140 | 0.078 | 2.470 | 6.449 | 8.997 | 8.873 | 9.711 | 10.603 | 12.401 |
| C2 | 555 | 5.005703 | 110.874 | 0.077 | 2.490 | 6.452 | 9.018 | 8.850 | 9.906 | 12.493 | 13.930 |
| C3 | 554 | 5.000323 | 110.793 | 0.075 | 2.519 | 6.431 | 9.025 | 8.853 | 9.937 | 10.964 | 20.472 |
| D1 | 969 | 5.004845 | 193.612 | 0.077 | 2.401 | 2.686 | 5.164 | 5.091 | 5.763 | 6.661 | 10.056 |
| D2 | 983 | 5.004126 | 196.438 | 0.076 | 2.386 | 2.628 | 5.090 | 5.033 | 5.653 | 6.175 | 8.280 |
| D3 | 997 | 5.003679 | 199.253 | 0.077 | 2.352 | 2.590 | 5.018 | 4.967 | 5.504 | 6.008 | 7.157 |

| Variant | Geometry mean | Serialize mean | Combined mean | Span of run means | Mean reduction vs A | Speedup vs A | Mean iterations/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A | 4.513 | 6.626 | 11.215 | 0.035 | 0.0% | 1.00× | 89.156 |
| B | 4.530 | 2.637 | 7.244 | 0.041 | 35.4% | 1.55× | 138.039 |
| C | 2.493 | 6.444 | 9.013 | 0.028 | 19.6% | 1.24× | 110.936 |
| D | 2.379 | 2.635 | 5.091 | 0.146 | 54.6% | 2.20× | 196.434 |

B reduced primary serialization time by 60.2%. C reduced primary geometry time
by 44.8%. Subtracting both independent combined savings from A predicts 5.042
ms. D measured 5.091 ms, a 0.049 ms difference. These effects are close at the
observed run-to-run scale. A controlled attribution for the residual would
require more interleaved repeats. The sub-5 ms aspiration was missed by 0.091
ms on average. At 2.635 ms, encoding is still the largest primary CPU stage
and represents roughly 52% of combined time after optimization.

### Representative CPU workloads

The secondary runs used 0.5 s requested warm-up and 1.5 s requested measurement,
with the same seed and viewport. These shorter results compare throughput
and give indicative tails. Empty runs hit the existing 20,000-sample cap
after only a few milliseconds, so they serve as an instrumentation floor.

| Workload | Variant | Samples | Iterations/s | Geometry mean | Serialize mean | Combined mean | Median | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Rectangles | A | 3559 | 2371.795 | 0.10598 | 0.28018 | 0.42142 | 0.39490 | 0.52240 | 0.74540 |
| Rectangles | D | 8942 | 5960.721 | 0.07816 | 0.05352 | 0.16760 | 0.15900 | 0.21310 | 0.32220 |
| Thick lines | A | 2202 | 1467.099 | 0.33073 | 0.28057 | 0.68140 | 0.64330 | 0.82960 | 1.27990 |
| Thick lines | D | 3549 | 2365.398 | 0.30127 | 0.05359 | 0.42255 | 0.40450 | 0.52610 | 0.73840 |
| Small circles | A | 431 | 286.932 | 1.77388 | 1.64073 | 3.48458 | 3.40180 | 3.95420 | 4.47960 |
| Small circles | D | 1273 | 848.072 | 0.72399 | 0.38838 | 1.17875 | 1.13470 | 1.46150 | 1.88330 |
| Medium circles | A | 227 | 151.214 | 3.30653 | 3.23660 | 6.61236 | 6.53350 | 7.04130 | 7.80040 |
| Medium circles | D | 639 | 425.448 | 1.16198 | 1.11844 | 2.34984 | 2.30390 | 2.84070 | 3.13540 |
| Small rings | A | 260 | 172.763 | 2.37296 | 3.33758 | 5.78746 | 5.69175 | 6.38650 | 7.01830 |
| Small rings | D | 623 | 415.178 | 1.14194 | 1.18504 | 2.40795 | 2.33640 | 2.99910 | 3.90720 |
| Mixed | A | 766 | 510.253 | 0.80416 | 1.10543 | 1.95931 | 1.90685 | 2.25470 | 2.64340 |
| Mixed | D | 2230 | 1486.562 | 0.41263 | 0.21227 | 0.67232 | 0.64350 | 0.84810 | 1.04490 |
| Empty | A | 20000 | 6250000.000 | 0.00002 | 0.00002 | 0.00006 | 0.00010 | 0.00020 | 0.00020 |
| Empty | D | 20000 | 6012506.013 | 0.00002 | 0.00003 | 0.00007 | 0.00010 | 0.00020 | 0.00020 |

| Workload | Vertices | Triangles | Bytes per iteration | D mean reduction | D speedup |
| --- | --- | --- | --- | --- | --- |
| Rectangles | 60,000 | 20,000 | 1,440,000 | 60.2% | 2.51× |
| Thick lines | 60,000 | 20,000 | 1,440,000 | 38.0% | 1.61× |
| Small circles | 338,976 | 112,992 | 8,135,424 | 66.2% | 2.96× |
| Medium circles | 665,580 | 221,860 | 15,973,920 | 64.5% | 2.81× |
| Small rings | 677,682 | 225,894 | 16,264,368 | 58.4% | 2.40× |
| Mixed | 234,453 | 78,151 | 5,626,872 | 65.7% | 2.91× |
| Empty | 0 | 0 | 0 | At timer floor | At timer floor |

| Independent cross-check | A combined | B combined | C combined | D combined |
| --- | --- | --- | --- | --- |
| Rectangles | 0.421 | 0.155 | 0.424 | 0.168 |
| Medium circles | 6.612 | 4.715 | 4.560 | 2.350 |
| Mixed | 1.959 | 1.049 | 1.577 | 0.672 |

Nonempty workloads improved. Rectangles reached 0.168 ms with D versus 0.155
with B in a single short trial, with comparable serialization. C measured
0.424 vs 0.421 ms on rectangles. Longer repeats are needed to attribute these
small differences. Larger circles and rings benefit from reusing angular
samples. Rings emit nearly twice as many vertices as similarly sized fills,
so expanding and encoding both rims still has a substantial cost.

### Native rendering

Each variant ran the same six cases with 1 s requested warm-up and 10 s
requested measurement. Each used seed 12345. Circles moved independently
from deterministic initial conditions. Rings and mixed geometry were static.
All measured runs completed normally with 600 updates, 600 application-side
presentations, and zero skipped redraws, interruptions, recoverable
acquisition failures and omitted samples. Actual measured time was 10.000 s
except A at 10,000 circles with 10.005673 s. D also recorded a planned stop,
usable measured samples and valid controlled comparison for all six runs.

| Workload | Variant | Updates/s | Presents/s | Update mean | Geometry mean | Serialize mean | Upload call mean | Redraw mean | Median | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | A | 60.000 | 60.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.199 | 0.189 | 0.261 | 0.320 |
| Empty | D | 60.000 | 60.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.225 | 0.214 | 0.328 | 0.415 |
| Mixed 10,000 | A | 60.000 | 60.000 | 0.053 | 0.813 | 1.190 | 0.555 | 2.784 | 2.758 | 2.894 | 3.167 |
| Mixed 10,000 | D | 60.000 | 60.000 | 0.059 | 0.499 | 0.386 | 0.575 | 1.721 | 1.676 | 2.025 | 2.268 |
| Moving medium circles 1,000 | A | 60.000 | 60.000 | 0.009 | 0.348 | 0.363 | 0.184 | 1.132 | 1.057 | 1.908 | 2.189 |
| Moving medium circles 1,000 | D | 60.000 | 60.000 | 0.010 | 0.127 | 0.094 | 0.180 | 0.624 | 0.606 | 0.743 | 0.932 |
| Medium rings 1,000 | A | 60.000 | 60.000 | 0.010 | 0.435 | 0.687 | 0.338 | 1.682 | 1.651 | 1.882 | 2.112 |
| Medium rings 1,000 | D | 60.000 | 60.000 | 0.010 | 0.225 | 0.204 | 0.327 | 0.982 | 0.966 | 1.124 | 1.310 |
| Moving medium circles 10,000 | A | 59.966 | 59.966 | 0.080 | 3.304 | 3.491 | 1.559 | 8.607 | 8.495 | 9.089 | 11.045 |
| Moving medium circles 10,000 | D | 60.000 | 60.000 | 0.082 | 1.368 | 1.305 | 1.562 | 4.511 | 4.450 | 4.987 | 5.924 |
| Moving medium circles 1,000, repeat | A | 60.000 | 60.000 | 0.010 | 0.331 | 0.338 | 0.186 | 1.089 | 1.044 | 1.339 | 1.923 |
| Moving medium circles 1,000, repeat | D | 60.000 | 60.000 | 0.010 | 0.125 | 0.090 | 0.181 | 0.620 | 0.605 | 0.752 | 0.891 |

| Workload | Variant | Update interval median | p95 | p99 | Presentation interval median | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | A | 16.556 | 17.010 | 17.036 | 16.585 | 17.042 | 17.120 |
| Empty | D | 16.667 | 17.038 | 17.175 | 16.650 | 17.090 | 17.312 |
| Mixed 10,000 | A | 16.536 | 17.011 | 17.117 | 16.581 | 17.067 | 17.256 |
| Mixed 10,000 | D | 16.648 | 17.031 | 17.147 | 16.655 | 17.210 | 17.527 |
| Moving medium circles 1,000 | A | 16.536 | 17.017 | 17.053 | 16.572 | 17.233 | 17.905 |
| Moving medium circles 1,000 | D | 16.631 | 17.015 | 17.221 | 16.648 | 17.082 | 17.308 |
| Medium rings 1,000 | A | 16.570 | 17.027 | 17.079 | 16.636 | 17.133 | 17.420 |
| Medium rings 1,000 | D | 16.649 | 17.032 | 17.123 | 16.648 | 17.084 | 17.265 |
| Moving medium circles 10,000 | A | 16.520 | 17.015 | 17.110 | 16.642 | 17.316 | 18.644 |
| Moving medium circles 10,000 | D | 16.647 | 17.045 | 17.189 | 16.652 | 17.411 | 17.989 |
| Moving medium circles 1,000, repeat | A | 16.555 | 17.029 | 17.099 | 16.602 | 17.164 | 17.448 |
| Moving medium circles 1,000, repeat | D | 16.642 | 17.032 | 17.135 | 16.646 | 17.112 | 17.286 |

A and D have matching per-presentation counts and allocations across the measured period.

| Workload | Vertices | Bytes per presentation | Peak GPU buffer bytes | GPU growth warm-up / measured | Draws / presents | Redraw mean A → D | Reduction | Speedup |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | 0 | 0 | 0 | 0 / 0 | 0 / 600 | 0.199 → 0.225 | -12.7% | 0.89× |
| Mixed 10,000 | 234,453 | 5,626,872 | 8,388,608 | 1 / 0 | 600 / 600 | 2.784 → 1.721 | 38.2% | 1.62× |
| Moving medium circles 1,000 | 66,522 | 1,596,528 | 2,097,152 | 1 / 0 | 600 / 600 | 1.132 → 0.624 | 44.9% | 1.81× |
| Medium rings 1,000 | 133,026 | 3,192,624 | 4,194,304 | 1 / 0 | 600 / 600 | 1.682 → 0.982 | 41.6% | 1.71× |
| Moving medium circles 10,000 | 665,580 | 15,973,920 | 16,777,216 | 1 / 0 | 600 / 600 | 8.607 → 4.511 | 47.6% | 1.91× |
| Moving medium circles 1,000, repeat | 66,522 | 1,596,528 | 2,097,152 | 1 / 0 | 600 / 600 | 1.089 → 0.620 | 43.0% | 1.76× |

The 10,000-moving-circle case used 51.6% of the 16.667 ms target budget for
mean total CPU redraw time in A and 27.1% in D. It uploaded 15,973,920 bytes
per presented frame, about 914 MiB/s at the measured D rate. The mean CPU time
inside the upload call was 1.559 ms in A and 1.562 ms in D. CPU time spent
acquiring and presenting was about 0.095 ms combined in A and 0.106 ms in D
for this case. The moving 1,000-circle repeats spanned 0.043 ms in A and 0.004
ms in D. The single empty run was 0.025 ms slower in D. It had zero upload
and no circle work, and the difference amounts to 0.15% of one frame budget.
Its acquisition and present timings were also higher. More repeated empty
trials would be necessary to attribute the difference.

These measurements time CPU work and wall time inside caller-side graphics
calls. Upload counts describe bytes passed to the queue. Measuring hardware
execution and transfer time would require separate GPU measurements. Rates
near 60 reflect pacing, while reduced redraw time shows CPU headroom under
the same workload. Native comparison validity depends on planned termination,
measured updates and presentations, and an uninterrupted window. Slower
workloads remain eligible under those conditions.

### Cache storage and initialization

The cache starts with an empty optional boxed table. The first usable circle
allocates the fixed table. The first request for each distinct segment count
allocates only its intermediate unit directions. The initial direction and
loop closure use the same first rim points. Lazy population avoids performing
all of this work at application startup. A fully populated eager cache would
have the same worst-case storage.

An optimized local probe copied the production cache source and timed 101
fresh caches for each range after four priming runs. Times cover allocation
and direction generation, with teardown outside the interval. Heap figures
exclude allocator bookkeeping. Each calculation stores 8 bytes inline per
drawing context on this machine.

| Segment counts | Direction pairs | Slot table | Direction payload | Live heap | First µs | Mean µs | Median µs | p95 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 19–25, medium workload | 147 | 3,984 B | 2,352 B | 6,336 B | 6.900 | 1.607 | 1.600 | 1.700 |
| 8–256, full population | 32,619 | 3,984 B | 521,904 B | 525,888 B | 423.700 | 320.038 | 320.200 | 370.300 |

The full population is an upper-bound scenario. Actual timing varies with
allocator state and first use. Counts are bounded by the existing segment
policy, so storage cannot grow with circle positions, radii or colors.

### Follow-up measurements

Prioritize longer alternating A/D repeats for native empty and medium cases,
and compare more ring counts near the current frame budget. The 24-byte
vertex stream and CPU upload time motivate a controlled indexed-geometry
prototype if approved. Measure whether it reduces copies and transferred
bytes before comparing GPU execution. Caching by shape position or moving
render transforms to the GPU would change other boundaries and needs its
own evidence. Hardware GPU timing would help distinguish transfer, vertex
processing and rasterization costs in a future investigation.

### Native correctness checks

The baseline and optimized release sandbox builds passed Windows checks for
filled circles, outline seams, translucency, cursor tracking, all four WASD
keys, resize, minimize, restore and close. The native comparison uses matching
1280 × 720 and 1120 × 625 client sizes. All visible scene pixels matched after
excluding the two 8 × 8 rounded desktop corners. The full captures differed
by 33 corner pixels at each size. Local captures, pixel counts and executable
logs are under `evidence/006c1/`.

## Assignment 006D transformation measurements

### Configuration

The before executable came from clean revision
`89a15b91f448fba7cc884e41ba3e152e29ac8312`. Before and after used the same
release toolchain, Rust 1.100.1, on Windows x86-64 with the Intel Core
i9-12900KF. Primary runs used 10,000 medium rings, seed 12345, static
motion, a logical 1280 × 720 viewport, 2 s warm-up and 5 s measurement.
The mixed, rectangle and medium-circle cases used the same count, seed and
viewport with 1 s warm-up and 3 s measurement. Mixed used the small radius
range. Raw CSVs, logs and saved binaries are under `evidence/006d/`.

The project owner's earlier optimized medium-ring result was 4.877830 ms
combined mean, 2.283020 ms geometry, 2.517919 ms serialization, 5.379800 ms
combined p95 and 1,025 iterations. It produced 1,330,878 vertices and
31,941,072 bytes per iteration. The fresh before runs establish the
comparison for this assignment.

### Same-workload CPU comparison

Times are milliseconds. Combined measures command submission, geometry and serialization.

| Workload | Run | Samples | Geometry mean | Serialize mean | Combined mean | Median | p95 | Vertices | Bytes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Medium rings 1 | before | 902 | 2.537 | 2.931 | 5.546 | 5.364 | 7.232 | 1,330,878 | 31,941,072 |
| Medium rings 1 | after | 944 | 2.507 | 2.714 | 5.301 | 5.139 | 6.455 | 1,330,878 | 31,941,072 |
| Medium rings 2 | before | 980 | 2.391 | 2.636 | 5.104 | 5.046 | 5.729 | 1,330,878 | 31,941,072 |
| Medium rings 2 | after | 939 | 2.515 | 2.732 | 5.326 | 5.155 | 6.633 | 1,330,878 | 31,941,072 |
| Medium rings 3 | before | 971 | 2.410 | 2.664 | 5.153 | 5.074 | 5.771 | 1,330,878 | 31,941,072 |
| Medium rings 3 | after | 945 | 2.500 | 2.712 | 5.292 | 5.137 | 6.376 | 1,330,878 | 31,941,072 |
| Mixed | before | 4465 | 0.413 | 0.210 | 0.672 | 0.633 | 0.868 | 234,453 | 5,626,872 |
| Mixed | after | 4182 | 0.447 | 0.218 | 0.717 | 0.663 | 0.966 | 234,453 | 5,626,872 |
| Rectangles | before | 17648 | 0.080 | 0.054 | 0.170 | 0.158 | 0.214 | 60,000 | 1,440,000 |
| Rectangles | after | 14995 | 0.108 | 0.055 | 0.200 | 0.186 | 0.243 | 60,000 | 1,440,000 |
| Medium circles | before | 1272 | 1.172 | 1.117 | 2.359 | 2.300 | 2.821 | 665,580 | 15,973,920 |
| Medium circles | after | 1224 | 1.213 | 1.164 | 2.452 | 2.337 | 3.209 | 665,580 | 15,973,920 |

The three ring means average 5.268 ms before and 5.307 ms
after, an increase of 0.7%. The first
baseline run was slower than the next two. Later ring runs are tightly
grouped but have higher p95 than the second and third baseline runs.
The single mixed and medium-circle measurements increased by 6.8% and
3.9%. Their geometry and serialization timings both moved, so these runs
have limited power to attribute the changes.

Rectangles increased from 0.170 to 0.200 ms. Two interleaved repeats
confirmed 0.1647–0.1654 ms before and 0.2009–0.2031 ms after. The geometry
stage rose from 0.074–0.076 to 0.112–0.113 ms while serialization stayed
near 0.053 ms. The command, vertex and byte counts match. The default
path already bypasses transformed point math and retains the original
two-corner rectangle projection. A first shared projection struct carried
unused coefficients in the direct path and clocked 0.206 ms combined.
Splitting the projection types brings that to 0.200 ms in the suite.
A targeted inline hint gave 0.195–0.199 ms in the alternating test. It
was removed because it only recovered a small fraction of the difference.
The measured cost is localized to geometry. The shared geometry refactor
can change the compiled hot path, but the timing evidence leaves the
specific instruction-level cause open. The remaining cost is about
0.03–0.04 ms per 10,000 rectangles, or about 0.2% of a 60 Hz budget.

### Opt-in transformed workload

`--transformed` alternates two object transforms per primitive. The
first translates by [12, 8], rotates by 0.12 radians and scales to 1.1.
The second translates by [−8, 4], rotates by −0.09 radians and scales
to 0.95. A camera centered at [640, 360] rotates by 0.06 radians and uses
1.2 zoom. One stationary screen-space outline finishes the batch.

```powershell
$benchTag = Get-Date -Format 'yyyyMMdd-HHmmssfff'
cargo run --release -p gamorama5000-benchmark -- --mode cpu --workload mixed --count 10000 --seed 12345 --motion static --warmup 1 --duration 3 --transformed --csv "target/006d-transformed-$benchTag.csv"
cargo run --release -p gamorama5000-benchmark -- --mode window --workload mixed --count 10000 --seed 12345 --motion static --warmup 1 --duration 5 --transformed --csv "target/006d-native-$benchTag.csv"
```

The transformed CPU run recorded 2090 samples with
1.436 ms combined mean, 1.756
ms p95, 1.037 ms geometry and 0.259
ms serialization. It submitted 10,001 commands and produced 253,947 vertices
and 6,094,728 bytes per iteration. Zoom-aware tessellation and the HUD add
geometry, so this comparison includes workload growth as well as projection
and state overhead.

The Windows run on an NVIDIA GeForce RTX 5070 with Vulkan used 1280 × 720
logical and physical pixels at scale factor 1. The five-second measurement
completed at a planned stop with 300 updates, 300 presentations, 300 draws
and zero skipped redraws. Every presentation issued one draw for the
combined world and HUD geometry and uploaded 6,094,728 bytes. One GPU
vertex-buffer allocation occurred in warm-up and zero occurred during
measurement. Mean CPU redraw time was 2.272 ms,
with 1.015 ms mean geometry time. CPU timings characterize
command generation and calls into the graphics API. GPU execution would
require a separate measurement.

## Assignment 006E texture and sprite measurements

### Untextured compatibility

The fresh before executable came from clean revision
`e160489e05fcc1238397ad58b361e19f885aa93a`. Both sets used release binaries
built with Rust 1.100.1 on x86-64 Windows and an Intel Core i9-12900KF.
The viewport was 1280 × 720, motion static and seed 12345 for all cases.
The primary workload used 10,000 medium rings with 2 s warm-up and 5 s
measurement. Rectangles, mixed and medium circles used 10,000 primitives
with 1 s warm-up and 3 s measurement. Mixed used the small radius range.
The CSVs and tool output are under ignored `evidence/006e/`.

Times are milliseconds. Combined covers command submission, geometry,
and serialization. Work counts match for every untextured comparison.

| Workload | Run | Samples | Geometry mean | Serialize mean | Combined mean | Median | p95 | Vertices | Bytes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Medium rings 1 | before | 913 | 2.560 | 2.837 | 5.480 | 5.229 | 7.349 | 1,330,878 | 31,941,072 |
| Medium rings 1 | after | 983 | 2.427 | 2.582 | 5.089 | 5.039 | 5.663 | 1,330,878 | 31,941,072 |
| Medium rings 2 | before | 990 | 2.389 | 2.583 | 5.055 | 4.980 | 5.561 | 1,330,878 | 31,941,072 |
| Medium rings 2 | after | 975 | 2.431 | 2.619 | 5.131 | 5.066 | 5.759 | 1,330,878 | 31,941,072 |
| Medium rings 3 | before | 973 | 2.437 | 2.622 | 5.139 | 5.105 | 5.628 | 1,330,878 | 31,941,072 |
| Medium rings 3 | after | 974 | 2.443 | 2.612 | 5.135 | 5.066 | 5.685 | 1,330,878 | 31,941,072 |
| Mixed | before | 4,254 | 0.442 | 0.211 | 0.705 | 0.659 | 0.916 | 234,453 | 5,626,872 |
| Mixed | after | 4,276 | 0.444 | 0.207 | 0.701 | 0.667 | 0.868 | 234,453 | 5,626,872 |
| Rectangles | before | 15,201 | 0.107 | 0.053 | 0.197 | 0.185 | 0.240 | 60,000 | 1,440,000 |
| Rectangles | after | 15,352 | 0.107 | 0.053 | 0.195 | 0.185 | 0.234 | 60,000 | 1,440,000 |
| Medium circles | before | 1,277 | 1.178 | 1.099 | 2.350 | 2.294 | 2.840 | 665,580 | 15,973,920 |
| Medium circles | after | 1,242 | 1.198 | 1.146 | 2.417 | 2.368 | 2.912 | 665,580 | 15,973,920 |

The ring means average 5.224 ms before and 5.118 ms
after, a 2.0% reduction across these
runs. The first baseline was slower than the subsequent two. Rectangle
and mixed means changed by under 1%. The first medium circle pair
increased from 2.350 to
2.417 ms. Both geometry and
serialization moved. Alternating the saved binaries in two follow-up
pairs gave 2.472 and 2.432 ms before and
2.463 and 2.466 ms after. The mean difference
narrowed to 0.5%, within the
spread of those pairs. The direct path skips sprite batch construction
and still processes 24 bytes per vertex.

### Native sprite workloads

Run in a visible, uncovered window. Existing benchmark commands continue
to work. The sprite switch is native-only with static motion and its own
workload. The five cases are shared full texture, alternating source regions,
alternating textures, sprite/primitive interleaving, and object transforms
plus camera. The transformed case adds one untransformed screen-space sprite.
Alternating and interleaved cases cap the count at 1,000. Other cases support
up to 10,000. All use deterministic positions seeded through the existing
`--seed` option and 12 × 12 sprite destinations before transformation.

```powershell
$benchTag = Get-Date -Format 'yyyyMMdd-HHmmssfff'
cargo run --release -p gamorama5000-benchmark -- --mode cpu --workload rings --radius medium --count 10000 --seed 12345 --warmup 2 --duration 5 --csv "target/006e-rings-$benchTag.csv"
cargo run --release -p gamorama5000-benchmark -- --mode window --sprites shared --count 10000 --seed 12345 --warmup 1 --duration 3 --csv "target/006e-shared-$benchTag.csv"
```

The native suite used 1 s warm-up and 3 s measurement with seed 12345.
All eight runs completed with 180 updates and 180 successful presentations
on an NVIDIA GeForce RTX 5070 using Vulkan and Fifo presentation. Logical
and physical dimensions were 1280 × 720 at scale 1. Each run met the
controlled-comparison checks and observed the same cumulative immutable
upload count throughout measurement as at startup.

| Case | Sprites requested | Sprite vertices/frame | Primitive vertices/frame | Sprite bytes/frame | Primitive bytes/frame | Draws/frame | Texture binds/frame | Initial uploads/run | Geometry mean ms | Redraw mean ms | Redraw p95 ms |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| shared | 100 | 600 | 0 | 19,200 | 0 | 1 | 1 | 1 | 0.004 | 0.258 | 0.400 |
| shared | 1,000 | 6,000 | 0 | 192,000 | 0 | 1 | 1 | 1 | 0.024 | 0.293 | 0.347 |
| shared | 10,000 | 60,000 | 0 | 1,920,000 | 0 | 1 | 1 | 1 | 0.230 | 0.838 | 0.976 |
| regions | 1,000 | 6,000 | 0 | 192,000 | 0 | 1 | 1 | 1 | 0.024 | 0.302 | 0.379 |
| alternating | 100 | 600 | 0 | 19,200 | 0 | 100 | 100 | 2 | 0.003 | 0.275 | 0.379 |
| alternating | 1,000 | 6,000 | 0 | 192,000 | 0 | 1,000 | 1,000 | 2 | 0.025 | 0.515 | 0.606 |
| interleaved | 100 | 600 | 600 | 19,200 | 14,400 | 200 | 100 | 1 | 0.005 | 0.361 | 0.555 |
| transformed | 1,000 | 6,006 | 0 | 192,192 | 0 | 1 | 1 | 1 | 0.030 | 0.347 | 0.417 |

All shared sprites and their source-region variations batch into one draw.
The transformed run batches world and screen sprites together. Alternating
1,000 textures produces 1,000 draws and binds per frame even with only two
persistent images. Interleaving 100 sprites with 100 primitives produces
200 draws and 100 binds. Texture uploads remain one per successful
registration. Per-frame uploads consist of the vertex streams.

The separate resize/minimize/restore run issued 332 draws over 332
presentations and recorded three interruptions and 31 nondrawable updates.
It stopped as planned and was classified as invalid for a controlled timing
comparison. It still reported exactly one immutable upload at startup and
one cumulative at redraw. Those measurements are in
`evidence/006e/native-interrupted-regions.csv`.

Native CSV fields for total vertices, draw calls, and uploaded bytes retain
their prior meaning. Vertex totals and bytes include both streams when
sprites are present. The new `sprite_commands`, `textured_vertices`,
`untextured_vertices`, `textured_vertex_bytes`, `untextured_vertex_bytes`
and `texture_bind_calls` are measured totals. `textures_created` and
`initial_texture_uploads` count resources at startup.
`texture_uploads_observed_total` is the sampled maximum of the cumulative
upload counter. CPU times describe caller-side work and API calls.
Time executing GPU commands would require a separate measurement.
