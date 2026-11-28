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

All cases used seed 12345. The CPU cases were static with 0.15 s requested warm-up and 0.35 s requested measurement. The native cases used 0.6 s warm-up and 2 s measurement and were static except where marked moving. The suites ran sequentially. Local CSV summaries and console logs are under `target/benchmark-006c/`, which Git ignores.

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
