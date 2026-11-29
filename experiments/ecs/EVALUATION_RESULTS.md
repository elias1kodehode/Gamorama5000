# Controlled ECS evaluation

## Recommendation

Recommend **archetype storage** as the starting architecture for Gamorama5000's
production ECS, subject to project-owner approval. Both prototypes passed the
correctness gate within the measured scope. Under the frozen weights, archetype
scored **77.45/100** and sparse-set **70.05/100**. Archetype's stronger aligned
traversal, selective queries and capacity use in steady scenes support this
direction for a general-purpose engine. Its structural edits, point access
and contracted-world storage deserve explicit production validation.

The mixed workload reinforces those trade-offs. At 10k Disordered entities,
archetype led at 1% churn and sparse-set led stably by 7% in a follow-up.
At 100k Disordered entities, archetype led at both tested rates, 2% and
30%. The outcome depends on population, layout, and the operations represented
by a churn step. These are benchmark cases for a closed eleven-component
schema, with production conclusions conditional on safe dynamic storage
retaining the important advantages.

## Method and environment

Assignment 007A.3B evaluates the unchanged sparse-set and archetype prototypes
under protocol 2. Each candidate runs the native kernel for its storage.
Logical worlds, seed, layout, warm-up and measured step counts match. Setup,
verification, workload generation, statistics and output stay outside
individual step timers. Phase changes and recycling necessary to restore the
step's logical population are inside. The executable reports both active
time and wall time, including the counter checks outside the step timer.

| Field | Recorded |
| --- | --- |
| Date and source | 2026-11-29. Clean starting revision `55d51cb7db0e046a8e5b18c4861135a0c56e7b28`. Added PowerShell utilities appear as untracked in later session manifests. |
| Executable | SHA-256 `6645426654BCBDB252A4323DEB2A69D31E467B9D64FD2FC558C1D7380E89B1F9`. Binary, exact build invocation and compiler output are archived per runner session. |
| Build | Rust/Cargo 1.100.1, LLVM 23.1.5, `x86_64-pc-windows-msvc`, stock workspace Cargo Release profile. Manifests record any observed compiler-environment overrides. |
| Windows | x86-64, 26H2, build 26300.9974. Cargo reports Windows 11 Core. |
| Processor | Intel Core i9-12900KF. Windows CPU sets reported group zero with 24 logical processors and 16 distinct core indices. |
| Primary scheduling | Windows reports efficiency class 1 at logical indices 0–15 and class 0 at indices 16–23. Each class has eight distinct physical core indices. LP0, a class-1 CPU set, was eligible, unparked, and unallocated at the probe. The requested process mask was `0x1`. |
| Power | High performance (`Høy ytelse`), GUID `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`. |
| Available physical memory | Pre-worker Win32 snapshot reported 14,935,863,296 available of 34,163,974,144 bytes (13.91 of 31.82 GiB). |
| Background load | Three roughly one-second pre-worker whole-system observations reported 4.362%, 4.557%, and 14.378% busy. The runner was preparing during part of the final interval. |
 
The higher Windows efficiency-class value denotes higher performance at a
power cost. The measured 8+8 class split agrees with Intel's reported physical
core counts. This provides evidence for the selected P-class slot. It does not
identify the CPU that ran an unrestricted sample, the active frequency, or
whether a sibling thread shared execution resources on the same core.
[Windows CPU-set fields](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-system_cpu_set_information) ·
[Intel i9-12900KF specifications](https://www.intel.com/content/www/us/en/products/sku/134600/intel-core-i912900kf-processor-30m-cache-up-to-5-20-ghz/specifications.html)

The runner releases the benchmark's startup gate only after recording the
effective process mask. The primary comparison consists of two sequential
sessions at `0x1`, with both seeds 12345 and 20261129 and four paired passes.
The first candidate alternates by case and pass. The fresh process is the
independent observation. The thousands of consecutive step timings in one
launch estimate that launch's distribution.

The pinned pilot used 40/20/8 warm-up and 2,000/400/80 measured steps at
1k/10k/100k respectively. Each seeded candidate pair received full-state
preflight and final-state replay. Size selection uses the slowest candidate
median across the two seeds and aims for 130 ms of active work on that
candidate. The bounds are 20–80,000 measured steps and up to 200 warm-up
steps, with at least the pilot warm-up. Any reported zero pilot median uses
the active mean for sizing. The frozen source configs under `evidence/007a3b/`
precede primary measurement and preserve a common length across both seeds.
Actual active windows can fall below the target on the faster candidate.
The published per-launch and paired outputs include those observations.

### Correctness and comparability rules

All individual warm-up and measured steps are checked for expected work.
Protocol 2 preflight compares initial and evolved state where its budget
permits. Full final replay checks the actual timed world after re-running
the completed step sequence in the independent reference. No budgets or
timer boundaries changed during this assignment. Longer repeats over the
replay budget retain a completed full-state preflight, with explicit
`skipped` final replay. Every 1k–100k timed recipe and seed has its
smaller-duration companion with matching configuration and full replay.
The separate longer 1k suite exercises representative workload paths and
is verification evidence. Million trials use lifecycle-only preflight and
skip final replay. Their work counts and bounds remain visible.

Case speedups are matched launch ratios, sparse-set elapsed time divided
by archetype elapsed time. Ratios above one favor archetype. Logs are
aggregated with medians for each case/seed and geometric means for larger
groups. Absolute latency and ops/s summaries use independent launch
values. The scorer applies the preregistered one-microsecond threshold to
admissible evidence symmetrically. Keep valid outliers and report small
sample quantiles with caution. Setup and process-memory measurements
support interpretation without entering the timing score.
[Historical protocol](PROTOCOL.md) · [Protocol 2](PROTOCOL_V2.md)

## Completed matrix and verification coverage

The primary matrix covered 75 timed recipes and 150 recipe/seed cells.
Each cell has four independent matched pairs, two with each candidate
first. Every measured pair agreed on counters, checksums, live payload,
verification scopes, and benchmark options. No primary attempts failed
and the artifact audit found no primary issues.

| Workload | Primary recipes | Actual coverage |
| --- | ---: | --- |
| Movement, Integration, Single | 11 | 1k, 10k and 100k, with both integration layouts at 10k and 100k |
| Gameplay, Sparse | 6 | 10k and 100k, Sparse at 5% and 50% |
| Fragmentation | 10 | 10k signatures 4/32/128/256 at 5%, selected 80%. 100k signatures 4/256 at both fractions |
| Immediate Structural and StructuralBatch | 13 | 1k/10k/100k, small and large payloads, 5%/50% batches. Full 10k payload-by-fraction cross |
| Particles and Lifecycle | 13 | 1k/10k/100k, 2% and 30% churn, plus 10k particles at historical 12% |
| MixedGameplay | 12 | Ordered 10k at 1/2/5/10/15/20/30%, Disordered 10k at 1/10/30%, Disordered 100k at 2/30% |
| Random access | 10 | 10k hit/absent/stale with one and eight lanes. 100k hit both counts, absent/stale eight lanes |
| Untimed Retention | 8 paired cases | 10k/100k, 2%/30% and both seeds, six state and memory checkpoints per case |

| Series | Candidate launches | Verification evidence |
| --- | ---: | --- |
| Size and correctness pilots | 300 | 150 paired full-state preflights and final replays at exact primary recipe and seed |
| Primary 1k–100k | 1,200 | 600 full-state preflight pairs. 160 pairs replayed the actual final state, 440 explicitly skipped replay due to step budget |
| Retention | 16 | 48 matched state and memory checkpoint pairs, six per pair |
| Longer 1k correctness | 46 | 23 verified pairs with 5,000 measured and 100 warm-up steps, including four-lane point access. One zero timer median retained |
| Secondary scheduling | 128 | 64 paired full preflights and actual final replays |
| Million timing | 28 | 14 lifecycle-only pairs, final replay skipped at 1m |
| Separate memory diagnostics | 28 | 7 fully replayed 100k pairs, 7 lifecycle-only 1m pairs |
| Crossover refinement | 48 | 24 paired full preflights and actual final replays |

The 100k diagnostic verifies exactly the historic 12% particle and
four-lane hit variants used at one million, as well as the other five large
recipes. All checked counts and states passed within the stated scope.
No reduced preflight due to clipping occurred in the primary matrix.
Where replay was skipped in primary, the saved full-state pilot verifies
the same size, seed, layout and workload at shorter duration. The 1k
long suite extends the observed sequence length for representative
variants. It cannot establish the full state at the end of a skipped
long large-world run.

Primary matched limits ranged from 23 to 80,000 measured steps and up
to 200 warm-up steps. The 100–1,000 ms active window was met by
390 of 600 sparse-set launches and 263 of 600 archetype launches.
Observed active windows ranged from 13.54–258.32 ms for sparse-set
and 2.48–159.95 ms for archetype. Measurement wall times ranged from
15.79–258.98 ms and 2.55–159.97 ms respectively. Faster kernels
frequently completed shorter active windows. The scorer excludes 34 recipe/seed timing
strata below the fixed clock-resolution threshold. Their results
remain in all tables, and memory measurements stay eligible because
their validity does not depend on step latency.

### Selected variation and tails

Statistics below use only primary launches at seed 12345 unless stated.
Mean is the arithmetic mean of launch step means. p95/p99 are medians
of the available launch quantiles. The audit retains all maxima. For
small launches, derived p95 is shown starting at 20 timed steps and
p99 at 100. Even then these are tails of that run's step distribution.

| Case | S / A mean µs | S / A p95 µs | S / A p99 µs | S / A MAD of launch median |
| --- | ---: | ---: | ---: | ---: |
| Integration 10k Ordered | 20.23 / 5.88 | 17.80 / 6.25 | 52.30 / 9.45 | 0.33% / 0.00% |
| Integration 100k Disordered | 315.07 / 82.42 | 426.60 / 89.90 | 1025.20 / 258.40 | 1.07% / 0.06% |
| Structural 10k LargePayload | 107.96 / 444.04 | 112.15 / 638.05 | 310.75 / 1137.00 | 0.16% / 0.12% |
| MixedGameplay 10k Ordered 30%, seed 20261129 | 291.54 / 334.55 | 415.65 / 483.75 | 684.50 / 934.30 | 5.03% / 0.03% |

## Interpretation by workload

### Simulation and scale

Native archetype traversal has the strongest measured advantage in
iteration over matched components. Movement has paired ratios of 3.64 at
10k and 2.01 at 100k. Integration has 3.72/3.02 at 10k Ordered/Disordered
and 2.25/3.92 at 100k. Disordered setup changes insertion history and
storage order. Sparse-set performs typed probes per matching row, while
archetype lends and zips aligned columns. The ratio changes with scale and
layout. These data do not identify the effects of particular cache levels.

Gameplay's primary ratios were 5.00 at 10k and 6.63 at 100k. The 100k 50%
Sparse workload measured 137.60 vs 7.10 µs median. The 5% variants
and many 10k sparse/fragmentation readings approached the clock floor
on the faster candidate. Their ratios are useful only as observations,
and the score rule excludes their low-resolution strata. The single
kernel visits one column in both implementations. Its 100k ratio was
1.97. The bounded one-million case fell to 1.18 by median. One of the two
archetype million Single launches contained a genuine 28.026 ms step,
and its mean was 1.124 ms compared with 0.161 ms for the other launch.
Both observations remain. They illustrate why a latency median, total
CPU work observed and a worst case belong in separate columns.

The pinned million trials preserve the directional results on
movement, integration, particle recycling, structural batches and
point access. For example, Disordered integration was 5.894 vs 1.129 ms
median at one million. The short larger trials measure actual work at
this scale with weaker correctness scope, and do not enter the score.

### Signature fragmentation

At 10k/80% matching, increasing the populated signatures from 32 to 256
held matches at 8,000. Archetype median duration rose from 1.30 to 2.00 µs
while sparse-set changed from 7.15 to 6.10 µs. At 100k/80%, four versus
256 signatures increased archetype duration from 15.80 to 24.75 µs and
sparse-set from 104.25 to 116.43 µs. Match counts are fixed in each
comparison. Source structure makes more matching headers and shorter
columns plausible contributors to archetype cost. The exact payload,
number of matching signatures, transient tables, and layouts also change.
The benchmark did not isolate each effect. Sparse-set does membership
work through sparse ranges rather than scanned archetype headers, and
its encountered component distribution changes with the recipe. The
fragmentation table keeps all descriptors and both seeds' payload ranges.

### Structural mutations versus entity lifecycle

Sparse-set wins every resolved immediate add/remove and structural-batch
recipe. At 10k with immediate edits, the small-to-large change moves
archetype from 204.10 to 426.13 µs and sparse-set from 94.80 to 94.65 µs.
For 5% batches, small-to-large moves archetype from 13.90 to 20.40 µs,
with sparse-set 8.55 to 8.80 µs. For 50% batches, the corresponding
archetype times are 142.15 and 223.55 µs and sparse-set 86.85 and 87.15 µs.
The latter factorial holds the affected fraction or payload fixed as
appropriate. This is consistent with archetype moving unaffected values
during table transfer, while sparse-set adds/removes only the marker and
updates membership. Actual user-owned resource data can change this cost.

Empty-world lifecycle and particle recycling favor archetype at measured
scales on resolved rows. The 100k 30% empty lifecycle case measured
248.00 vs 154.40 µs and 100k 30% particles 861.45 vs 429.65 µs.
Particles include native movement and lifetime updates in addition
to recycling, and that bounded workload uses a consistent bundle.
This evidence answers a different question from edits to a live row.
The four structural scoring groups deliberately count those operations
separately.

### Point access

At 10k, matched hit ratios span 0.617–0.629 for the repeated and rotating
variants' representative values. The corresponding absent/stale ratios
are about 0.73/0.75. The 100k variants remain below one, including the
rotating 100k hit ratio of 0.696. The 1m four-lane hit ratio is 0.787.
Sparse-set's point location wins the tested native access cases. Archetype
uses entity location and table/column resolution. Eight lanes did not
reverse relative results for any tested outcome. The raw comparison
includes a valid 10k repeated-hit ratio slightly above one in a single
pair. Repeated or rotated pregenerated positions do not model every
game's locality or runtime access pattern.

### Scheduling

Ordered integration's secondary ratios were 5.082 inherited and 5.051
pinned, with the pinned pair range still 3.412–5.423. Disordered
integration preserved its direction, as did particles at 12%. Mixed
10k Disordered 10% had an inherited range that crosses parity, while
the pinned secondary range was 0.840–0.904. The direction is robust
for the latter condition in the secondary slice. Balancing condition
order separates these observations from a single sequential A/B order.
Neither condition guarantees stable per-launch ratios. Pinned and
inherited datasets are reported independently and only the primary
pinned runs contribute to scores.

### Memory trade-offs

Archetype reserves less for homogeneous 100k Movement and Integration
in the primary data. At 100k Ordered Integration the capacity saving is
about 4.50 MiB. Sparse-set avoids archetype table headers and row-migration
reserves in the 10k 80%, 256-signature fragmentation recipe, where
archetype reserved about 195 KiB more. For the 100k 30%-churn retention
recipe at seed 12345, final live population was 12,500 with only two
populated logical signatures, versus 32 encountered. Sparse-set retained
19,137,360 bytes and archetype 21,247,320 bytes. Each retains a 524,288-byte
free list. Archetype's component capacity was 15,466,496 bytes versus
10,747,904 for sparse-set, while sparse-set also retained 3,145,728 sparse
index bytes. The measured reserved storage remains after contraction in
both designs. Logical encountered signatures do not count allocated table
objects. The public diagnostic reports a table/header capacity category
and has no exact table count.

## Detailed measured results

### Primary results by recipe

Each row combines eight matched launch pairs across two seeds. Times and rates
are medians of independent launch summaries. The matched ratio first uses the
median log ratio within each seed, then the geometric mean across seeds.
S denotes sparse-set and A denotes archetype. A delta is 100 × (1/ratio − 1).
A negative delta means lower archetype latency. Rate uses the recipe's logical
operation count and is comparable within that recipe. Δ reserve is A minus S.

#### movement

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| movement-1k | 200 + 80000 | 0.500 / 0.100 | 5.000 | 2.500–5.000 | -80.0% | 1784.1 / 6434.6 | -7.6 |
| movement-10k | 200 + 25000 | 5.100 / 1.400 | 3.643 | 3.643–3.643 | -72.5% | 1755.0 / 6598.1 | -187.6 |
| movement-100k | 167 + 2160 | 55.700 / 28.100 | 2.009 | 1.972–2.245 | -50.2% | 1582.9 / 3358.1 | -1531.6 |

#### integration

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| integration-1k-ordered | 200 + 80000 | 1.500 / 0.500 | 2.949 | 2.800–3.000 | -66.1% | 624.6 / 1825.7 | -31.6 |
| integration-10k-ordered | 200 + 4833 | 18.600 / 5.100 | 3.719 | 2.885–5.314 | -73.1% | 483.3 / 1718.5 | -571.6 |
| integration-10k-disordered | 200 + 7927 | 16.300 / 5.400 | 3.018 | 2.981–3.216 | -66.9% | 552.0 / 1623.9 | -109.3 |
| integration-100k-ordered | 62 + 799 | 171.950 / 76.550 | 2.247 | 2.116–2.753 | -55.5% | 526.4 / 1234.3 | -4603.6 |
| integration-100k-disordered | 31 + 397 | 319.000 / 77.650 | 3.917 | 3.131–4.254 | -74.5% | 302.6 / 1218.5 | -1084.5 |

#### single

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| single-1k | 200 + 80000 | 0.200 / 0.100 | 2.000 | 2.000–2.000 | -50.0% | 5842.9 / 8734.0 | 4.4 |
| single-10k | 200 + 80000 | 1.500 / 0.800 | 1.875 | 1.875–1.875 | -46.7% | 6016.2 / 10216.1 | 4.4 |
| single-100k | 200 + 8442 | 14.550 / 7.500 | 1.973 | 1.933–2.041 | -49.3% | 6018.5 / 11798.0 | 4.4 |

#### gameplay

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| gameplay-10k | 200 + 23637 | 5.500 / 1.100 | 5.000 | 5.000–5.091 | -80.0% | 662.0 / 3455.3 | -946.4 |
| gameplay-100k | 139 + 1806 | 71.550 / 10.800 | 6.625 | 6.574–6.731 | -84.9% | 493.2 / 3313.6 | -3835.3 |

#### sparse

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| sparse-10k-5 | 200 + 80000 | 0.600 / 0.100 | 6.192 | 5.000–8.000 | -83.9% | 774.3 / 5212.9 | -31.6 |
| sparse-10k-50 | 200 + 41936 | 2.700 / 0.700 | 3.960 | 3.857–4.286 | -74.7% | 1557.6 / 6211.9 | -123.6 |
| sparse-100k-5 | 200 + 19697 | 5.900 / 0.700 | 8.494 | 7.857–16.143 | -88.2% | 739.0 / 6213.8 | -357.5 |
| sparse-100k-50 | 76 + 978 | 137.600 / 7.100 | 17.638 | 11.486–19.641 | -94.3% | 389.8 / 6316.4 | -60.5 |

#### fragmentation

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| fragmentation-10k-4-5 | 200 + 80000 | 0.900 / 0.100 | 8.062 | 4.000–13.000 | -87.6% | 660.1 / 5504.3 | -543.1 |
| fragmentation-10k-32-5 | 200 + 80000 | 1.100 / 0.100 | 11.489 | 11.000–12.000 | -91.3% | 408.0 / 4563.2 | -375.6 |
| fragmentation-10k-128-5 | 200 + 80000 | 1.250 / 0.100 | 12.490 | 6.000–13.000 | -92.0% | 371.0 / 3331.8 | -448.5 |
| fragmentation-10k-256-5 | 200 + 80000 | 1.300 / 0.200 | 6.500 | 6.500–6.500 | -84.6% | 353.9 / 2062.2 | -405.9 |
| fragmentation-10k-32-80 | 200 + 17809 | 7.150 / 1.300 | 5.518 | 5.308–5.692 | -81.9% | 1026.8 / 5611.3 | 62.1 |
| fragmentation-10k-256-80 | 200 + 16050 | 6.100 / 2.000 | 2.933 | 2.150–4.450 | -65.9% | 1293.2 / 3804.0 | 194.7 |
| fragmentation-100k-4-5 | 200 + 8334 | 10.000 / 0.700 | 12.677 | 7.250–21.000 | -92.1% | 534.2 / 6269.2 | -14690.8 |
| fragmentation-100k-256-5 | 200 + 2654 | 31.900 / 0.900 | 29.914 | 8.278–54.222 | -96.7% | 196.0 / 4997.5 | -5578.0 |
| fragmentation-100k-4-80 | 48 + 613 | 104.250 / 15.800 | 6.719 | 3.698–14.123 | -85.1% | 700.7 / 4770.6 | -2901.8 |
| fragmentation-100k-256-80 | 72 + 930 | 116.425 / 24.750 | 4.260 | 2.428–7.776 | -76.5% | 779.9 / 2937.6 | -91.1 |

#### structural

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| structural-1k-small | 200 + 6311 | 9.400 / 20.300 | 0.462 | 0.443–0.652 | 116.2% | 203.1 / 90.6 | 6.2 |
| structural-1k-large | 200 + 4437 | 9.400 / 29.200 | 0.319 | 0.314–0.324 | 213.1% | 203.9 / 63.1 | 122.7 |
| structural-10k-small | 49 + 637 | 94.800 / 204.100 | 0.460 | 0.432–0.683 | 117.3% | 184.6 / 85.9 | 82.7 |
| structural-10k-large | 24 + 302 | 94.650 / 426.125 | 0.220 | 0.211–0.326 | 355.1% | 193.4 / 45.5 | 1939.2 |
| structural-100k-small | 8 + 45 | 1004.250 / 2911.100 | 0.379 | 0.329–0.512 | 163.8% | 179.3 / 64.9 | 451.6 |

#### structural-batch

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| structural-batch-1k-small-50 | 200 + 10318 | 8.000 / 13.000 | 0.618 | 0.595–0.630 | 61.7% | 116.6 / 71.0 | 9.3 |
| structural-batch-1k-large-5 | 200 + 80000 | 0.850 / 1.700 | 0.492 | 0.444–0.647 | 103.2% | 113.0 / 53.2 | 129.8 |
| structural-batch-10k-small-5 | 200 + 9353 | 8.550 / 13.900 | 0.602 | 0.539–0.791 | 66.1% | 106.1 / 64.6 | 83.8 |
| structural-batch-10k-small-50 | 69 + 895 | 86.850 / 142.150 | 0.611 | 0.586–0.639 | 63.7% | 108.5 / 63.9 | 143.8 |
| structural-batch-10k-large-5 | 200 + 6342 | 8.800 / 20.400 | 0.441 | 0.409–0.527 | 126.7% | 107.2 / 44.4 | 2003.8 |
| structural-batch-10k-large-50 | 46 + 597 | 87.150 / 223.550 | 0.387 | 0.373–0.407 | 158.5% | 102.6 / 40.7 | 3023.8 |
| structural-batch-100k-small-5 | 57 + 733 | 112.200 / 175.800 | 0.630 | 0.569–0.669 | 58.7% | 84.2 / 49.8 | 458.7 |
| structural-batch-100k-large-5 | 26 + 335 | 117.200 / 367.350 | 0.308 | 0.280–0.338 | 224.4% | 72.9 / 24.0 | 16330.7 |

#### particles

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| particles-1k-2 | 200 + 80000 | 1.500 / 0.700 | 2.143 | 2.143–2.143 | -53.3% | 628.4 / 1456.7 | -19.6 |
| particles-1k-30 | 200 + 16884 | 7.300 / 3.500 | 2.093 | 1.921–2.212 | -52.2% | 195.9 / 429.2 | -19.6 |
| particles-10k-2 | 200 + 6807 | 15.750 / 6.800 | 2.314 | 2.221–3.162 | -56.8% | 598.4 / 1326.9 | -379.6 |
| particles-10k-30 | 103 + 1330 | 77.000 / 37.550 | 2.059 | 2.021–2.083 | -51.4% | 182.7 / 390.2 | -379.6 |
| particles-100k-2 | 54 + 700 | 177.650 / 99.250 | 1.803 | 1.758–1.863 | -44.5% | 535.5 / 969.7 | -3067.6 |
| particles-100k-30 | 12 + 149 | 861.450 / 429.650 | 2.021 | 1.925–2.060 | -50.5% | 170.0 / 335.5 | -3067.6 |
| particles-10k-12 | 200 + 3325 | 37.700 / 17.400 | 2.193 | 2.084–2.534 | -54.4% | 301.4 / 654.7 | -379.6 |

#### lifecycle

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| lifecycle-1k-2 | 200 + 80000 | 0.200 / 0.100 | 2.000 | 2.000–2.000 | -50.0% | 199.3 / 264.4 | 16.4 |
| lifecycle-1k-30 | 200 + 54167 | 2.400 / 1.300 | 1.846 | 1.600–1.846 | -45.8% | 224.1 / 414.6 | 16.4 |
| lifecycle-10k-2 | 200 + 80000 | 1.600 / 0.900 | 1.778 | 1.778–1.778 | -43.8% | 218.1 / 390.0 | 196.4 |
| lifecycle-10k-30 | 200 + 5221 | 24.600 / 14.600 | 1.696 | 1.649–1.729 | -41.0% | 220.9 / 363.2 | 196.4 |
| lifecycle-100k-2 | 200 + 7785 | 16.600 / 9.750 | 1.703 | 1.667–1.777 | -41.3% | 215.9 / 372.7 | 1540.4 |
| lifecycle-100k-30 | 41 + 524 | 248.000 / 154.400 | 1.607 | 1.566–1.642 | -37.8% | 219.1 / 341.4 | 1540.4 |

#### mixed-gameplay

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| mixed-gameplay-10k-ordered-1 | 200 + 6104 | 15.750 / 10.900 | 1.453 | 1.385–1.582 | -31.2% | 256.2 / 391.4 | -990.4 |
| mixed-gameplay-10k-ordered-2 | 200 + 5221 | 23.200 / 20.650 | 1.121 | 0.983–1.317 | -10.8% | 203.2 / 219.0 | -988.2 |
| mixed-gameplay-10k-ordered-5 | 200 + 2595 | 48.250 / 50.050 | 0.964 | 0.912–1.208 | 3.7% | 122.0 / 117.7 | -980.2 |
| mixed-gameplay-10k-ordered-10 | 102 + 1316 | 89.825 / 99.250 | 0.932 | 0.845–1.149 | 7.3% | 87.9 / 83.7 | -964.2 |
| mixed-gameplay-10k-ordered-15 | 68 + 876 | 126.525 / 149.800 | 0.892 | 0.800–1.010 | 12.1% | 83.0 / 71.8 | -932.2 |
| mixed-gameplay-10k-ordered-20 | 52 + 664 | 165.125 / 196.350 | 0.841 | 0.831–1.201 | 18.9% | 76.8 / 64.8 | -932.2 |
| mixed-gameplay-10k-ordered-30 | 35 + 443 | 243.450 / 296.700 | 0.836 | 0.786–1.093 | 19.6% | 69.1 / 57.4 | -868.2 |
| mixed-gameplay-10k-disordered-1 | 200 + 8442 | 15.550 / 11.000 | 1.410 | 1.382–1.463 | -29.1% | 258.4 / 368.3 | -803.8 |
| mixed-gameplay-10k-disordered-10 | 100 + 1300 | 88.400 / 99.000 | 0.887 | 0.850–0.963 | 12.8% | 87.7 / 81.2 | -777.5 |
| mixed-gameplay-10k-disordered-30 | 35 + 443 | 240.700 / 294.300 | 0.829 | 0.811–0.885 | 20.6% | 70.0 / 58.3 | -681.5 |
| mixed-gameplay-100k-disordered-2 | 15 + 192 | 690.350 / 326.500 | 2.124 | 2.024–2.255 | -52.9% | 67.9 / 138.8 | -4494.4 |
| mixed-gameplay-100k-disordered-30 | 8 + 23 | 6182.500 / 4547.900 | 1.401 | 1.275–1.828 | -28.6% | 29.2 / 40.0 | -3534.4 |

#### random

| Recipe | Warm + measured | S / A median µs | S/A ratio | Pair ratio range | A delta | S / A Mops/s | Δ reserve KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| random-10k-hit-1 | 200 + 3673 | 22.450 / 35.650 | 0.629 | 0.608–1.046 | 59.1% | 817.5 / 507.7 | 146.7 |
| random-10k-hit-8 | 200 + 3612 | 22.000 / 35.650 | 0.617 | 0.611–0.629 | 62.2% | 812.6 / 494.1 | 146.7 |
| random-10k-absent-1 | 200 + 6162 | 15.400 / 21.100 | 0.729 | 0.725–0.733 | 37.2% | 600.6 / 433.4 | 146.7 |
| random-10k-absent-8 | 200 + 6133 | 15.400 / 21.150 | 0.728 | 0.722–0.740 | 37.3% | 572.0 / 428.7 | 146.7 |
| random-10k-stale-1 | 200 + 8725 | 11.300 / 14.900 | 0.755 | 0.752–0.758 | 32.4% | 804.9 / 602.1 | 146.7 |
| random-10k-stale-8 | 200 + 8725 | 11.300 / 14.900 | 0.758 | 0.752–0.774 | 31.9% | 818.4 / 618.9 | 146.7 |
| random-100k-hit-1 | 11 + 142 | 558.075 / 847.525 | 0.678 | 0.643–0.768 | 47.5% | 313.6 / 211.6 | 963.5 |
| random-100k-hit-8 | 11 + 141 | 591.500 / 847.000 | 0.696 | 0.653–0.767 | 43.7% | 306.8 / 207.7 | 963.5 |
| random-100k-absent-8 | 21 + 267 | 296.600 / 433.100 | 0.680 | 0.626–0.734 | 47.0% | 293.9 / 204.2 | 963.5 |
| random-100k-stale-8 | 67 + 871 | 112.550 / 149.300 | 0.756 | 0.752–0.762 | 32.2% | 798.7 / 602.5 | 963.5 |

### Fragmentation shape and memory

These ranges span both seeds and all matched passes. Signature counts are
logical. Encountered signatures include transient Disordered setup states.

| Recipe | Populated | Encountered | Matching signatures | Matches | Live payload B | S reserved B | A reserved B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| fragmentation-10k-4-5 | 4 | 5–6 | 1 | 500 | 1,080,632–1,093,288 | 2,518,008–2,760,720 | 1,780,120–2,386,328 |
| fragmentation-10k-32-5 | 32 | 44–46 | 2 | 500 | 864,580–1,021,828 | 2,870,264–2,893,208 | 2,312,792–2,681,432 |
| fragmentation-10k-128-5 | 128 | 169–171 | 7 | 500 | 882,084–892,528 | 2,869,744–2,881,784 | 2,397,784–2,435,160 |
| fragmentation-10k-256-5 | 256 | 331 | 13 | 500 | 878,628–886,688 | 2,870,264–2,885,280 | 2,461,528–2,462,808 |
| fragmentation-10k-32-80 | 32 | 59 | 26 | 8,000 | 741,524–1,009,308 | 2,666,160–3,212,696 | 2,599,512–3,406,424 |
| fragmentation-10k-256-80 | 256 | 470–472 | 205 | 8,000 | 932,588–979,848 | 3,223,216–3,261,848 | 3,362,648–3,521,112 |
| fragmentation-100k-4-5 | 4 | 5–6 | 1 | 5,000 | 10,806,632–10,933,288 | 32,815,104–33,198,448 | 15,538,584–20,388,248 |
| fragmentation-100k-256-5 | 256 | 331 | 13 | 5,000 | 8,784,968–8,865,932 | 24,188,912–24,449,264 | 18,602,072–18,612,312 |
| fragmentation-100k-4-80 | 4 | 7–8 | 3 | 80,000 | 6,986,704–9,333,372 | 25,095,144–28,308,912 | 19,405,208–28,055,960 |
| fragmentation-100k-256-80 | 256 | 470–472 | 205 | 80,000 | 9,327,760–9,799,052 | 26,405,864–26,670,512 | 25,811,032–27,078,744 |

### Untimed retention checkpoints

The table shows both churn rates, both peak sizes, and both seeds. Values
compare matching capacities and workload state. B denotes bytes.

| Case | Phase | Live | Populated / encountered | Live payload B | S / A reserved B | S / A unused B |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| retention-10k-2-12345 | initial | 2500 | 1 / 1 | 20000 | 115536 / 120056 | 44688 / 49670 |
| retention-10k-2-12345 | growth | 10000 | 1 / 1 | 80000 | 459600 / 464120 | 178752 / 183734 |
| retention-10k-2-12345 | structural | 10000 | 32 / 32 | 819872 | 2327376 / 2602328 | 1006668 / 1572832 |
| retention-10k-2-12345 | churn | 10000 | 32 / 32 | 819872 | 2327392 / 2602344 | 1006684 / 1572848 |
| retention-10k-2-12345 | contraction | 1250 | 32 / 32 | 102500 | 2392912 / 2667864 | 2122052 / 2390740 |
| retention-10k-2-12345 | final | 1250 | 2 / 32 | 15000 | 2392912 / 2667864 | 2239564 / 2478240 |
| retention-10k-2-20261129 | initial | 2500 | 1 / 1 | 20000 | 115536 / 120056 | 44688 / 49670 |
| retention-10k-2-20261129 | growth | 10000 | 1 / 1 | 80000 | 459600 / 464120 | 178752 / 183734 |
| retention-10k-2-20261129 | structural | 10000 | 32 / 32 | 819872 | 2327376 / 2602328 | 1006668 / 1572832 |
| retention-10k-2-20261129 | churn | 10000 | 32 / 32 | 819872 | 2327392 / 2602344 | 1006684 / 1572848 |
| retention-10k-2-20261129 | contraction | 1250 | 32 / 32 | 102500 | 2392912 / 2667864 | 2122052 / 2390740 |
| retention-10k-2-20261129 | final | 1250 | 2 / 32 | 15000 | 2392912 / 2667864 | 2239564 / 2478240 |
| retention-10k-30-12345 | initial | 2500 | 1 / 1 | 20000 | 115536 / 120056 | 44688 / 49670 |
| retention-10k-30-12345 | growth | 10000 | 1 / 1 | 80000 | 459600 / 464120 | 178752 / 183734 |
| retention-10k-30-12345 | structural | 10000 | 32 / 32 | 819872 | 2327376 / 2602328 | 1006668 / 1572832 |
| retention-10k-30-12345 | churn | 10000 | 32 / 32 | 819872 | 2327392 / 2602344 | 1006684 / 1572848 |
| retention-10k-30-12345 | contraction | 1250 | 32 / 32 | 102500 | 2392912 / 2667864 | 2122052 / 2390740 |
| retention-10k-30-12345 | final | 1250 | 2 / 32 | 15000 | 2392912 / 2667864 | 2239564 / 2478240 |
| retention-10k-30-20261129 | initial | 2500 | 1 / 1 | 20000 | 115536 / 120056 | 44688 / 49670 |
| retention-10k-30-20261129 | growth | 10000 | 1 / 1 | 80000 | 459600 / 464120 | 178752 / 183734 |
| retention-10k-30-20261129 | structural | 10000 | 32 / 32 | 819872 | 2327376 / 2602328 | 1006668 / 1572832 |
| retention-10k-30-20261129 | churn | 10000 | 32 / 32 | 819872 | 2327392 / 2602344 | 1006684 / 1572848 |
| retention-10k-30-20261129 | contraction | 1250 | 32 / 32 | 102500 | 2392912 / 2667864 | 2122052 / 2390740 |
| retention-10k-30-20261129 | final | 1250 | 2 / 32 | 15000 | 2392912 / 2667864 | 2239564 / 2478240 |
| retention-100k-2-12345 | initial | 25000 | 1 / 1 | 200000 | 918352 / 922872 | 217504 / 222486 |
| retention-100k-2-12345 | growth | 100000 | 1 / 1 | 800000 | 3670864 / 3675384 | 870016 / 874998 |
| retention-100k-2-12345 | structural | 100000 | 32 / 32 | 8200000 | 18613072 / 20723032 | 5412224 / 10513408 |
| retention-100k-2-12345 | churn | 100000 | 32 / 32 | 8200000 | 18613088 / 20723048 | 5412240 / 10513424 |
| retention-100k-2-12345 | contraction | 12500 | 32 / 32 | 1025132 | 19137360 / 21247320 | 16436356 / 18562564 |
| retention-100k-2-12345 | final | 12500 | 2 / 32 | 150000 | 19137360 / 21247320 | 17611512 / 19437696 |
| retention-100k-2-20261129 | initial | 25000 | 1 / 1 | 200000 | 918352 / 922872 | 217504 / 222486 |
| retention-100k-2-20261129 | growth | 100000 | 1 / 1 | 800000 | 3670864 / 3675384 | 870016 / 874998 |
| retention-100k-2-20261129 | structural | 100000 | 32 / 32 | 8200000 | 18613072 / 20723032 | 5412224 / 10513408 |
| retention-100k-2-20261129 | churn | 100000 | 32 / 32 | 8200000 | 18613088 / 20723048 | 5412240 / 10513424 |
| retention-100k-2-20261129 | contraction | 12500 | 32 / 32 | 1024876 | 19137360 / 21247320 | 16436636 / 18562820 |
| retention-100k-2-20261129 | final | 12500 | 2 / 32 | 150000 | 19137360 / 21247320 | 17611512 / 19437696 |
| retention-100k-30-12345 | initial | 25000 | 1 / 1 | 200000 | 918352 / 922872 | 217504 / 222486 |
| retention-100k-30-12345 | growth | 100000 | 1 / 1 | 800000 | 3670864 / 3675384 | 870016 / 874998 |
| retention-100k-30-12345 | structural | 100000 | 32 / 32 | 8200000 | 18613072 / 20723032 | 5412224 / 10513408 |
| retention-100k-30-12345 | churn | 100000 | 32 / 32 | 8200000 | 18613088 / 20723048 | 5412240 / 10513424 |
| retention-100k-30-12345 | contraction | 12500 | 32 / 32 | 1025132 | 19137360 / 21247320 | 16436356 / 18562564 |
| retention-100k-30-12345 | final | 12500 | 2 / 32 | 150000 | 19137360 / 21247320 | 17611512 / 19437696 |
| retention-100k-30-20261129 | initial | 25000 | 1 / 1 | 200000 | 918352 / 922872 | 217504 / 222486 |
| retention-100k-30-20261129 | growth | 100000 | 1 / 1 | 800000 | 3670864 / 3675384 | 870016 / 874998 |
| retention-100k-30-20261129 | structural | 100000 | 32 / 32 | 8200000 | 18613072 / 20723032 | 5412224 / 10513408 |
| retention-100k-30-20261129 | churn | 100000 | 32 / 32 | 8200000 | 18613088 / 20723048 | 5412240 / 10513424 |
| retention-100k-30-20261129 | contraction | 12500 | 32 / 32 | 1024876 | 19137360 / 21247320 | 16436636 / 18562820 |
| retention-100k-30-20261129 | final | 12500 | 2 / 32 | 150000 | 19137360 / 21247320 | 17611512 / 19437696 |

The paired CSV contains every reported capacity category at every checkpoint.
For the 100k, 30%-churn, seed-12345 final checkpoint, the breakdown is below.

| Category | Sparse-set B | Archetype B |
| --- | ---: | ---: |
| entity metadata | 1048576 | 1572864 |
| sparse indices | 3145728 | 0 |
| dense indices | 3670016 | 3670016 |
| archetype metadata | 0 | 13568 |
| component capacity | 10747904 | 15466496 |
| free list | 524288 | 524288 |
| auxiliary | 848 | 88 |

### Scheduling comparison

Two blocks per condition, each with two alternating passes, both seeds, and
1,200 measured steps per launch. Pinned and inherited data stay separate.
Tail columns are medians of per-launch quantiles in microseconds.

| Case | Condition | Pairs | S / A median µs | Matched S/A | Pair ratio range | S / A p95 µs | S / A p99 µs |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| integration-10k-ordered | unrestricted | 8 | 26.550 / 5.150 | 5.082 | 4.047–5.314 | 27.800 / 6.250 | 34.500 / 7.200 |
| integration-10k-disordered | unrestricted | 8 | 16.500 / 5.400 | 2.987 | 2.578–3.192 | 17.950 / 6.400 | 20.700 / 6.600 |
| particles-10k-12 | unrestricted | 8 | 38.700 / 17.650 | 2.191 | 2.157–2.216 | 42.300 / 19.250 | 51.850 / 21.200 |
| mixed-gameplay-10k-disordered-10 | unrestricted | 8 | 86.900 / 99.950 | 0.905 | 0.841–1.080 | 101.550 / 116.100 | 146.500 / 154.350 |
| integration-10k-ordered | affinity-0x1 | 8 | 26.250 / 5.200 | 5.051 | 3.412–5.423 | 27.200 / 6.300 | 37.000 / 6.600 |
| integration-10k-disordered | affinity-0x1 | 8 | 16.400 / 5.200 | 3.154 | 3.037–3.216 | 16.800 / 6.200 | 20.200 / 6.550 |
| particles-10k-12 | affinity-0x1 | 8 | 38.450 / 17.850 | 2.195 | 2.106–2.399 | 40.550 / 19.300 | 53.050 / 23.350 |
| mixed-gameplay-10k-disordered-10 | affinity-0x1 | 8 | 85.375 / 99.650 | 0.861 | 0.840–0.904 | 93.850 / 112.300 | 126.650 / 145.100 |

### Bounded million-entity timing trials

Seed 12345, two paired passes, with timings separate from monitored memory
launches. Work and counters matched. All rows use lifecycle-only preflight;
their final-state replay is skipped under the unchanged population limit.

| Case | Steps | S / A median ms | S/A ratio | Pair ratio range | S / A active ms | Live payload B | S / A reserved MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| movement-ordered-1m-12345 | 30 | 0.934 / 0.379 | 2.468 | 2.399–2.540 | 29.7 / 13.2 | 16,000,000 | 48.00 / 36.01 |
| integration-ordered-1m-12345 | 30 | 1.938 / 0.998 | 1.944 | 1.901–1.988 | 59.5 / 31.2 | 28,000,000 | 84.00 / 48.01 |
| integration-disordered-1m-12345 | 25 | 5.894 / 1.129 | 5.196 | 5.008–5.391 | 155.0 / 29.3 | 28,000,000 | 85.67 / 76.01 |
| single-ordered-1m-12345 | 30 | 0.192 / 0.163 | 1.176 | 1.176–1.177 | 6.0 / 19.3 | 8,000,000 | 28.00 / 28.01 |
| particles-ordered-12-1m-12345 | 15 | 4.366 / 2.836 | 1.556 | 1.321–1.832 | 66.4 / 46.9 | 20,000,000 | 64.50 / 40.51 |
| structural-batch-disordered-small-5-1m-12345 | 25 | 5.140 / 8.956 | 0.591 | 0.421–0.828 | 127.3 / 236.5 | 8,000,000 | 34.97 / 37.01 |
| random-disordered-hit-4-1m-12345 | 10 | 33.785 / 42.902 | 0.787 | 0.773–0.802 | 340.8 / 428.1 | 8,000,000 | 29.67 / 36.01 |

### Separate Windows process memory

The memory-only runner completed all 28 children in a separate session
after the timed series. The observer verified the PID and start time of each
child and requested a poll every 25 ms.
There were 297 successful rows across 28 children, with
1–21 reads per child and zero missing children or
sampling errors. The observer ran from `2026-11-29T16:29:56.3474205Z`
to `2026-11-29T16:30:49.4545672Z`, including startup wait.
First-to-last observed spans per child were 0–935 ms.
Successive poll gaps within a child were 30–53 ms.
A single observation produces a zero span.

The cells show maximum sampled working set / maximum Windows-reported peak
working set / maximum sampled private bytes, in MiB, followed by the number
of successful reads in parentheses. Working set describes resident process
memory. The Windows peak is the process lifetime high-water mark available
at each read. Private bytes describe private allocations, including memory
that need not be resident. The counters include the executable, allocator,
workload tables and verification activity. The 100k children performed full
preflight and final reference replay. The 1m children used lifecycle-only
preflight. These are different verification memory boundaries. A late peak
can fall after the last poll, especially for one-read children. Paging
activity was unmeasured. Use only the memory counters from this diagnostic
session for the memory comparison.
[Windows working set](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.workingset64) · [Peak working set](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.peakworkingset64) · [Private memory](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.privatememorysize64)

| Case | Scale | Sparse-set MiB and reads | Archetype MiB and reads |
| --- | --- | ---: | ---: |
| Movement, ordered | 100k | 38.14 / 40.32 / 42.19 (15) | 36.40 / 38.54 / 40.77 (13) |
| Movement, ordered | 1m | 59.31 / 59.31 / 57.66 (2) | 41.75 / 41.75 / 45.98 (1) |
| Integration, ordered | 100k | 41.82 / 44.04 / 46.83 (18) | 38.86 / 41.18 / 43.09 (19) |
| Integration, ordered | 1m | 94.33 / 94.33 / 94.41 (3) | 59.33 / 59.33 / 57.94 (2) |
| Integration, disordered | 100k | 41.87 / 44.38 / 46.81 (21) | 41.23 / 42.70 / 46.76 (18) |
| Integration, disordered | 1m | 97.86 / 101.74 / 103.65 (8) | 90.81 / 94.12 / 94.26 (8) |
| Single, ordered | 100k | 35.74 / 38.07 / 39.73 (10) | 35.57 / 39.13 / 39.61 (10) |
| Single, ordered | 1m | 23.95 / 23.95 / 24.01 (1) | 39.14 / 39.14 / 37.62 (1) |
| Particles, ordered, 12% | 100k | 40.24 / 42.23 / 45.15 (17) | 38.62 / 40.98 / 43.07 (17) |
| Particles, ordered, 12% | 1m | 76.93 / 76.93 / 77.01 (3) | 53.95 / 53.95 / 52.35 (2) |
| Structural batch, disordered, small, 5% | 100k | 37.85 / 39.31 / 42.13 (11) | 38.16 / 39.95 / 42.52 (12) |
| Structural batch, disordered, small, 5% | 1m | 51.02 / 51.61 / 50.96 (6) | 55.56 / 56.12 / 54.03 (8) |
| Random hit, disordered, rotating 4 | 100k | 43.24 / 43.24 / 47.06 (20) | 42.48 / 44.43 / 46.73 (21) |
| Random hit, disordered, rotating 4 | 1m | 71.06 / 71.06 / 70.11 (14) | 78.96 / 78.97 / 76.96 (16) |

Before the timed series Windows reported 13,447,450,624 available physical
bytes and 17,524,711,424 available commit bytes. Across all observed process
samples, the largest Windows peak working set was
101.74 MiB
and the largest sampled private value was
103.65 MiB.

## ECS source review and production implications

This review covers both experimental candidates at their current
eleven-component schema. It uses the source, the existing test cases and the
shared contract. Numerical scoring and timing interpretation belong to the
controlled comparison.

### Correctness and safety

No concrete violation of the current shared contract was found during source
review. Both allocators validate world-local entity indices and generations
before public point edits. Despawn invalidates the handle, advances the
generation and recycles the index, or retires the slot at maximum generation.
Empty live entities remain representable. Sparse-set stores a live bit
independently of component membership. Archetype uses a valid location in
the empty-component table. Both use safe Rust and delay particle removal
until after iteration releases its borrows.

- Sparse-set maintains a bijection between occupied sparse entries and dense
  entity positions, with a parallel dense value vector. A single component
  removal swap-removes the identity and typed value, clears the removed
  sparse entry and repairs the entry for the displaced row. The world also
  mirrors membership in allocator slot bits. A validated live handle or a
  live dense identity must precede a by-index lookup. Allocator and storage
  tests cover generation reuse, maximum-generation retirement, sentinel
  handling and removal at the front, middle, end and only row. The randomized
  world test checks every component kind and query against the reference.
  The kernel test forces each required store to become the smallest driver.
  [Allocator](src/sparse_set/allocator.rs) ·
  [Storage](src/sparse_set/storage.rs) ·
  [World tests](src/sparse_set/tests.rs) ·
  [Kernels and tests](src/sparse_set/kernels.rs)
- Archetype maintains a bijection between live allocator locations and
  table identities. A table's signature determines its enabled columns,
  and all enabled columns have exactly one value per dense identity row.
  Migration resolves two distinct table indices and uses
  `get_disjoint_mut` for separate mutable borrows. The columns and
  identities are swap-removed at the same source row. The world repairs the
  displaced entity's location and the migrating entity's location without a
  generation change. Tests exercise adding and removing every kind,
  stable table lookup, migration from first, middle, last and only rows,
  large-value preservation, and randomized location and column-length
  checks. Kernel tests cover complete and partial signatures, zero
  health and lifetime, and stable scratch output semantics.
  [Allocator](src/archetype/allocator.rs) ·
  [World and migration](src/archetype/mod.rs) ·
  [Columns](src/archetype/columns.rs) ·
  [World tests](src/archetype/tests.rs) ·
  [Kernels and tests](src/archetype/kernels.rs)

The test evidence concerns the closed schema and the explored operations.
The contract scopes a handle to its issuing world. Two worlds can issue
the same index and generation, so an application must keep the issuing
world alongside a handle when several worlds coexist. The verifier maps
candidate-specific handles to logical IDs. A production scene or editor
API should keep scene identity separate from runtime storage positions.
Non-Copy drop behavior, user-defined types, cross-world scene references and
parallel dynamic borrowing require their own verification.
[Shared contract](src/world.rs) ·
[Reference verification](src/verify.rs)

### Maintainability

| Concern | Sparse-set prototype | Archetype prototype |
| --- | --- | --- |
| Code boundaries | `SparseSet<T>` encapsulates mapping and dense storage. The allocator owns generation and membership bits. A macro maps the shared kinds to typed stores. | The allocator owns locations, the world resolves signatures and coordinates migrations, and the column macro centralizes typed value operations. |
| Structural edit | Adding or removing a kind operates on one component store and updates its membership bit. Despawn removes each attached kind. A contributor can test a store without constructing a world. | Membership changes move a row across tables, keep every enabled column aligned, and repair two location entries when another entity fills the source hole. Replacement and absent removal have shorter paths. |
| Native query | Each join chooses its smallest required store and uses its dense values as a driver. Four-component kernels contain separate driver branches that must all gather required values before mutation. | A native kernel checks the required columns once per table and zips their aligned values. The loop is direct. It relies on the table invariant, since a zip can silently stop at a short column if that invariant breaks. |
| Debugging | Trace the allocator's membership bits, sparse index and dense identity together. Point access and query membership take different routes and must agree about presence. | Start from the handle's table and row. Check the identity at that row, the signature lookup, and the lengths and presence of every enabled column. Check both the old and new tables after a transfer. |
| Extension work visible today | A new fixed-schema kind requires schema and store lists. A new native kernel also needs a query definition, driver selection and joins. The reusable store isolates a large part of the ownership logic. | A new fixed-schema kind requires schema and column lists and consumes a bit of the direct signature space. A native kernel needs column selection and a row loop. Structural invariants are wider and are exercised across the table registry. |

The comparison changes with the operation a contributor is extending.
Sparse-set localizes edits and dense-index repair, while its specialized
joins repeat lookup patterns across possible drivers. Archetype makes
aligned row loops short, while its structural changes coordinate more
state. The current macros reduce schema repetition and leave matching
arms exhaustive. Dynamic registration would move those checks to
registration, query preparation and testable runtime invariants.

In either production design, a test-only validator can report the entity,
kind, table or dense position involved before a deeper failure. For
sparse-set, walk both directions through each mapping and reconcile it
with membership. For archetype, check canonical signatures, table lookup
entries, equal column lengths and location-to-identity links. Those checks
can accompany the existing reference-oracle approach outside timing.

### Production extensibility

#### Shared requirements

- Register a Rust type once under a runtime component ID, with type and
  access checks at the registration or query boundary. A registry keyed
  by `TypeId` can map static Rust types to compact IDs. Scene persistence
  needs a versioned stable component key and explicit serialization or
  reflection metadata. Remap serialized entity references to new local
  handles when loading. The editor can use the same component metadata
  for inspection and editing while systems retain typed access.
- Establish consistent ownership semantics for insert, replace, remove,
  despawn and world teardown. Non-Copy payloads must move between owners
  and drop once. Resource-owning components and zero-sized types with a
  destructor should have explicit lifecycle tests. A zero-sized value
  consumes no payload bytes and still has membership and drop semantics.
- Give a prepared query a read/write access set and validate that
  concurrent or repeated access cannot alias mutable borrows. Keep
  structural transitions outside active queries by applying deferred
  commands at a defined schedule boundary. Revalidate entity generations
  when commands are applied and define ordering for conflicting commands.
  Parallel execution would need disjoint store, table or row access
  plus explicit handling for resources limited to one thread.

#### Sparse-set path

Register erased owners of a typed `SparseSet<T>` and resolve requested
IDs to typed stores at query preparation. Each typed vector can retain
the current `Vec<T>` ownership and swap-removal logic. The current
world's `u16` slot mask has a fixed kind count. A growable membership
bitset or attached-component list could support dynamic registration
and efficient destruction. Its storage and edit overhead must be
measured. A flat sparse vector grows to the high-water entity index for
each attached kind. Paged sparse indices are one possible response to
rare components and a broad index range if measured memory warrants it.

Use disjoint registry entries to bind read and mutable stores. A
minimum-sized dense driver with checked sparse probes can generalize
positive joins. Optional or exclusion-only queries need a different
driver rule. Rust can safely reborrow joined mutable values for one
callback at a time. An iterator API that lets callers retain mutable
references across iterations requires a separate proof of disjoint
rows. Check duplicate component requests before borrowing. The current
fixed fields let the compiler borrow stores separately and the explicit
branches specialize driver access. Type resolution, dynamic membership
and a generalized iterator can change those costs. Dense single-store
iteration and localized membership edits remain useful properties to
test again.

#### Archetype path

Replace the fixed 2,048-entry direct lookup with a sparse mapping keyed
by canonical component ID sets, such as sorted ID slices or growable
bitsets. Create tables lazily and keep locations stable. A hash lookup
handles arbitrary combinations. Cache a transition from a known source
table and component edit only if evidence warrants the added storage.
An optional query cache can reuse matching table IDs. Its rules must
cover new signatures and any future table removal. Unbounded retained
tables, signature keys or cache entries can increase memory and
header-scan work.

A table can hold erased typed columns indexed by component ID. Verify
the expected type and obtain distinct mutable columns before entering
typed row loops. A type-erased transfer operation can move a value
directly between two checked columns of the same type. Passing boxed
values through a general command or migration path is simpler to
prototype and can add allocations. Preflight destinations, types,
indices and capacities before changing aligned lengths. Restore table
and allocator invariants before running user destructors when a
structural operation discards values. Verify ownership under migrations,
removals and partial failures. The current direct mask lookup, fixed
field borrowing and monomorphic transfers avoid several of these
runtime costs. Aligned traversal still has a clear architectural path
worth remeasuring against dynamic tables.

### Facet ratings for review

These are source-based ratings using the preregistered 0–5 scale.
The correctness ratings use the recorded tests and
per-configuration verification. The ratings reserve credit for actual
prototype checks and treat the production designs above as plans.
[Evaluation rubric](../../evidence/007a3b/evaluation-rubric.md)

| Correctness and safety facet | Sparse-set | Archetype | Basis |
| --- | ---: | ---: | --- |
| Logical contract verification | 4 | 4 | Both exercise a reference oracle across all kinds, queries, layouts and evolving workloads. Randomized world traces check stable logical values after each operation. |
| Identities and stale handling | 5 | 5 | Both test stale reuse, empty live entities, rejection of repeated destruction and retirement at maximum generation. Sparse-set tests the reserved index boundary. Archetype additionally checks handle identity through relocation. |
| Structural and native-query consistency | 4 | 4 | Sparse-set tests each driver and swap-removal mapping. Archetype tests alignment across migration of every kind and checks native execution across partial and matching signatures. Both check native outcomes against the shared contract. |
| Boundary and failure-case verification | 4 | 4 | Both exercise absent components, wrong-kind editing, zero-sized markers, single-row removal and batch edge cases. Production allocation and resource-drop failures remain separate validation work. |
| Safe implementation boundaries | 4 | 4 | The crate forbids unsafe code. Both confine identity checks and typed mutable access to internal modules. Sparse by-index lookups require validated provenance. Archetype's aligned vectors require location and row consistency. |

| Maintainability facet | Sparse-set | Archetype | Basis |
| --- | ---: | ---: | --- |
| Modularity and reuse | 4 | 4 | Sparse-set shares one generic mapping and storage implementation. Archetype keeps typed value operations in its column macro, location operations in its allocator and cross-table moves in the world. |
| Ease of tracing state changes | 4 | 3 | Sparse membership changes repair one dense column and one allocator mask. Archetype migration coordinates two column collections, an identity vector per table and two allocator repairs when the source row is displaced. |
| Diagnosis of wrong results | 3 | 4 | Sparse assertions and lookup tests identify a wrong generation or broken dense mapping. Reconstructing a wrong query also requires reconciling the allocator mask with independent stores. Archetype's internal `check_tables` pinpoints signature, column-length and location mismatches during a replay. |
| Strength of test structure | 4 | 4 | Each has small storage and allocator tests, explicit kernel fixtures and longer world-to-oracle tests. Sparse fixtures distinguish drivers. Archetype fixtures distinguish row positions and matching versus partial combinations. |
| Learning burden for contributors | 3 | 3 | Sparse structural changes are local, and a new kernel must account for different dense drivers and gather order. Archetype systems use a simpler aligned loop, and contributors changing storage must understand multi-column migration and table ownership. |

| Extensibility facet | Sparse-set | Archetype | Basis |
| --- | ---: | ---: | --- |
| Dynamic registration and non-Copy ownership | 3 | 2 | The generic sparse store already moves owned `T` values, exercised by the storage fixture whose value implements neither Copy nor Default. It needs a registry and erased boundary. Archetype needs those plus a type-erased migration operation and a plan to keep rows consistent during user-owned value destruction. |
| Typed query and borrow planning | 2 | 3 | Sparse dynamic joins must safely reborrow values found by separate index lookups, which favors a scoped callback at first. Archetype can validate distinct columns once per table and then reuse safe typed slice iteration. Both need runtime access checks. |
| Arbitrary combinations and deferred edits | 3 | 2 | Sparse stores can keep localized edits with dynamic membership and generation-checked commands. Archetype needs canonical runtime signatures, a new lookup and a migration path across arbitrary column sets before deferred edits are practical. |
| Future scheduling and parallelism | 2 | 2 | Both demonstrate independent static borrows. A dynamic scheduler, conflict checks, safe sharing partitions and deferred command application remain production work. |
| Serialization and editor integration | 2 | 2 | The shared schema and point APIs demonstrate inspection. Both need stable scene identifiers, versioned component metadata and explicit persistence and editor access rules. |

The diagnosis facet credits where an invariant failure is localized.
The test structure facet credits the independent unit and oracle layers.
Neither depends on runtime benchmark speed or retention measurements.

### Game-engine interpretation

The following are workloads to look for in future games. The title
examples illustrate hypotheses. The experiment uses synthetic cases.

| Engine use | Useful evidence and remaining question |
| --- | --- |
| Many moving entities and persistent gameplay actors | Movement, integration and single-component cases capture regular traversal. Sparse activity and fragmentation help distinguish a small interactive subset from many persistent or dormant entities. A real frame adds multiple systems, larger state and interactions. |
| Bullet-heavy or rapidly splitting objects in an UltraMegaPang-inspired game | Test the mix of lifetime updates, collisions, spawn/despawn and occasional signature edits. A projectile can keep a stable bundle for its short life. Bullet and particle turnover still belongs in the assessment while a future specialized particle pool is evaluated separately. |
| Physics-oriented interactions in a MegaSlap-inspired game | Force integration represents simple per-body arithmetic. Collision broad phase, contact pair construction and constraint solving require spatial indices or dense solver state. ECS can keep identity, transforms, tags and body handles while a physics subsystem owns those structures. ECS-to-physics synchronization and body churn are costs to measure. |
| Varied actors and effects in an EmojiMaster5000-inspired game | Gameplay, mixed, point-access and structural cases represent roles, health-like updates and temporary effects. Test whether a short-lived effect fits as state in an existing component or warrants membership changes. Rendering still needs batching and asset lookup measurements. |
| Temporary status effects and entity churn | A toggle or timer can avoid structural migration when membership semantics permit. Some statuses genuinely add distinct data or change query membership. Use structural and mixed evidence to assess those cases. Mixed churn combines reads, temporary edits and recycling, so its crossover would apply to the measured recipe. |
| Scene load, unload, and future 3D | Batch setup, contracted populations and retention inform scene lifecycle. In persistent worlds examine retained sparse ranges or empty tables after contraction. World teardown can release store-owned allocations, while process memory also reflects the allocator. Future 3D adds larger payloads, transform hierarchies, spatial queries and streaming. Measure their data access and transitions before carrying 2D kernel conclusions across. |

General gameplay entities, system queries and the link between render,
physics and scene identity are plausible ECS responsibilities. If effect
volume or solver locality demands specialized storage, account for its
synchronization, memory and extra lifecycle complexity. Specialized
storage is a potential later design choice. The measured ECS costs still
apply to work that exercises the candidate paths.

## Preregistered scoring and mixed-gameplay crossover

The original weights give sparse-set **70.05** and archetype **77.45**
out of 100, a **7.40-point** archetype margin. The simulation category
accounts for most of that margin. Structural timing and the assessed
production extension path favor sparse-set under the frozen rubric.
All three alternate weighting profiles retain the same score ordering.
[Frozen rubric](../../evidence/007a3b/evaluation-rubric.md) ·
[Weighted scores](../../evidence/007a3b/scoring-primary/weighted-scores.csv)

### Evidence included

Both candidates passed the correctness gate within the verified scope.
Workspace debug and release tests passed. The audit validated 600
primary timed pairs, 150 fully replayed timed companions and 48
retention checkpoint pairs, with zero findings. Companion checks
supplement preflight and replay on primary cases and remain outside
the weighted timing aggregate. The score uses only primary-priority
and primary-scale timing on verified affinity mask 0x1.
[Paired timing audit](../../evidence/007a3b/analysis-primary/pairs.csv) ·
[Retention audit](../../evidence/007a3b/analysis-primary/retention-pairs.csv) ·
[Scoring input hashes](../../evidence/007a3b/scoring-primary/scoring-inputs.json)

Every one of the 150 planned timed case/seed strata contains four
matched process-launch pairs, with each implementation opening two.
For each stratum, the representative ratio is the exponential of the
median of the four paired log ratios of per-launch median step times.
The score uses geometric means with equal seed, variant, size,
subfamily and group weights at their respective levels. Ratios here
divide sparse-set time or reserved bytes by the corresponding
archetype value, so a ratio above 1 favors archetype.

The 1 µs floor excludes 34 case/seed strata from timing scores because
at least one candidate's representative median is below the floor.
This leaves 116 eligible strata and representation of every
preregistered subfamily. The excluded strata are Movement 2,
Integration 2, Single 4, Sparse 6, Fragmentation 12, StructuralBatch 2,
Particles 2 and Lifecycle 4. Their paired observations remain in the
audit, and their workload memory evidence remains eligible under the
memory rubric. Each measured category uses clamp(75 + 15 × log₂(ratio), 0, 100) for archetype and the reciprocal transform for sparse-set. Equal evidence scores 75. The qualitative facets use 0–5 ratings, with each level contributing four points to its unweighted category. Timing outside the primary series supports
interpretation separately.
[Case and seed evidence with exclusions](../../evidence/007a3b/scoring-primary/case-seed-scores.csv)

### Group ratios and category scores

| Category | Group | Case/seed strata | Sparse-set ÷ archetype |
| --- | --- | ---: | ---: |
| Simulation | Streaming | 14 | 2.562652 |
| Simulation | Selective joins | 14 | 7.780215 |
| Simulation | Point access | 20 | 0.703510 |
| Simulation | Mixed gameplay | 24 | 1.310140 |
| Structural | Immediate | 10 | 0.359143 |
| Structural | Batched | 14 | 0.514786 |
| Structural | Lifecycle | 8 | 1.730191 |
| Structural | Particles | 12 | 2.059512 |
| Memory | Homogeneous steady state | 22 | 1.207815 |
| Memory | Fragmented steady state | 20 | 1.199152 |
| Memory | Retention, contraction and final | 16 | 0.898815 |

[Group ratios](../../evidence/007a3b/scoring-primary/group-ratios.csv) ·
[Retention score inputs](../../evidence/007a3b/scoring-primary/retention-score-inputs.csv)

| Category | Weight | Geometric ratio | Sparse-set score | Archetype score | Sparse-set weighted | Archetype weighted |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Correctness and safety | 25% | — | 84.00 | 84.00 | 21.00 | 21.00 |
| Simulation | 25% | 2.070462 | 59.25 | 90.75 | 14.81 | 22.69 |
| Maintainability | 20% | — | 72.00 | 72.00 | 14.40 | 14.40 |
| Structural changes | 10% | 0.900924 | 77.26 | 72.74 | 7.73 | 7.27 |
| Memory | 10% | 1.091897 | 73.10 | 76.90 | 7.31 | 7.69 |
| Extensibility | 10% | — | 48.00 | 44.00 | 4.80 | 4.40 |
| **Total** | **100%** | — | | | **70.05** | **77.45** |

[Category scores](../../evidence/007a3b/scoring-primary/category-scores.csv) ·
[Qualitative facets](../../evidence/007a3b/scoring-primary/qualitative-facets.csv) ·
[Source evidence](../../evidence/007a3b/qualitative-review.md)

The simulation score combines large aligned-kernel and selective-join
advantages with a point-access group that favors sparse-set. The
structural score similarly combines a sparse-set advantage on changing
membership with archetype advantages on the selected lifecycle and
particle cases. Particle samples include simulation and recycling.
Retention is a separate memory disadvantage for archetype despite its
lower geometric reserved storage in the steady-state groups. These are
matched ratios for the selected prototype cases.

| Category | Confidence within this experiment | Limit of the evidence |
| --- | --- | --- |
| Correctness and safety | High for checked prototype operations | Full replay was bounded at long and million-entity runs. Dynamic types and parallel mutation are outside the prototype. |
| Simulation | High in the direction of resolved streaming and selective-query groups | Near-tick cases stay out of the score. A closed schema and one pinned Windows processor constrain transfer to production. |
| Maintainability | Moderate | Independent source reasoning and explicit facets support the tie. Maintenance across multiple contributors remains unobserved. |
| Structural changes | High for the tested edit and recycling trade-offs | The aggregate weights those distinct operations equally. The ideal mix varies by game and bundle design. |
| Memory | High for paired capacity estimates, lower for exact process peaks | Retention is recipe-dependent. Short processes may exit before the last process-memory poll. |
| Extensibility | Moderate for identifying risks, lower for predicted implementation cost | Safe type erasure, non-Copy transfers and production scheduling remain designs to verify. |

The score retains all valid pairs, including wide spreads. For example,
10k ordered integration at seed 12345 has representative ratio 2.932,
range 2.885–5.269 and multiplicative median absolute deviation 1.013.
At 100k and 50% sparse activity, seed 12345 gives 16.049 with range
11.486–19.641 and deviation factor 1.220. A repeated-trace 10k hit case
at seed 12345 crosses parity across launches despite a representative
ratio of 0.638 and range 0.611–1.046. Each spread uses four
independent pairs. Individual steps describe timing within a launch.
[Case and seed spread](../../evidence/007a3b/scoring-primary/case-seed-scores.csv)

The initial derived score export used the integer overload of the
PowerShell clamp and was rejected. The scorer uses a double-precision
clamp for the numbers above. The rerun reused the recorded paired-data
hashes.
[Rejected derived export](../../evidence/007a3b/scoring-primary-rounding-rejected/weighted-scores.csv) ·
[Accepted provenance](../../evidence/007a3b/scoring-primary/scoring-inputs.json)

### Sensitivity

| Weight profile | Sparse-set | Archetype | Margin | Range after any one-level facet change | One-facet levels for reversal, maintainability | One-facet levels for reversal, extensibility |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Original | 70.05 | 77.45 | 7.404 | 6.604–8.204 | 10 | 19 |
| Simulation-heavy | 69.34 | 81.66 | 12.328 | 11.928–12.728 | 31 | 62 |
| Structural-heavy | 73.31 | 77.09 | 3.776 | 2.976–4.576 | 5 | 19 |
| Memory/extension-heavy | 70.23 | 74.67 | 4.434 | 3.834–5.034 | 8 | 8 |

The perturbations vary one maintainability or extensibility facet for one
candidate at a time. A level moves the underlying category score by
four points, scaled by the row's category weight. The reversal threshold
is the smallest whole number of changes in the adverse direction that
pushes the margin below zero. Every threshold exceeds the available
moves of the relevant single facets. The original-weight margin narrows
under the structural-heavy and memory/extension-heavy profiles and
remains positive in every prescribed scenario.
[Weighted profiles](../../evidence/007a3b/scoring-primary/weighted-scores.csv) ·
[Facet perturbations and thresholds](../../evidence/007a3b/scoring-primary/qualitative-sensitivity.csv)

### Mixed-gameplay crossover

A side is stable only when all four paired ratios for each seed have
its direction and both seed medians clear the reciprocal 5% margin.
The archetype threshold is above 1.05 and the sparse-set threshold is
below `1 / 1.05`, approximately 0.952381. The table displays both seed
medians rounded to six decimals, with classifications based on their
full precision and underlying pair signs.

| Entities | Layout | Churn | Seed 12345 median | Seed 20261129 median | Stable side |
| ---: | --- | ---: | ---: | ---: | --- |
| 10,000 | Ordered | 1% | 1.460256 | 1.446550 | Archetype |
| 10,000 | Ordered | 2% | 1.121655 | 1.120773 | Inconclusive |
| 10,000 | Ordered | 5% | 0.953721 | 0.974993 | Inconclusive |
| 10,000 | Ordered | 10% | 0.897167 | 0.967394 | Inconclusive |
| 10,000 | Ordered | 15% | 0.839637 | 0.948510 | Inconclusive |
| 10,000 | Ordered | 20% | 0.842818 | 0.839452 | Inconclusive |
| 10,000 | Ordered | 30% | 0.808748 | 0.864083 | Inconclusive |
| 10,000 | Disordered | 1% | 1.422720 | 1.396453 | Archetype |
| 10,000 | Disordered | 10% | 0.879776 | 0.893846 | Sparse-set |
| 10,000 | Disordered | 30% | 0.816480 | 0.841764 | Sparse-set |
| 100,000 | Disordered | 2% | 2.124420 | 2.124174 | Archetype |
| 100,000 | Disordered | 30% | 1.439894 | 1.362525 | Archetype |

[Crossover classifications](../../evidence/007a3b/scoring-primary/crossover-points.csv) ·
[Paired ratios, medians and ranges](../../evidence/007a3b/scoring-primary/case-seed-scores.csv)

The 10k disordered series brackets a change between the tested 1% and
10% cases. The 30% case also favors sparse-set. At 10k ordered, both
seed medians fall below parity from 5% through 30%. The higher-rate
observations remain inconclusive under the sign and margin criteria.
For example, at 30% the second seed spans 0.786–1.093. The 100k
disordered cases stay on the archetype side at
both sampled rates, including the 30% rate that favors sparse-set at
10k disordered. The primary disordered series brackets the change
at 10k and leaves its location within that range unresolved. The
pattern depends on size and layout.
[Stable bracket](../../evidence/007a3b/scoring-primary/crossover-brackets.csv)

Churn increases point reads, temporary InverseMass operations and
recycling while the native gameplay match count stays fixed. The
crossover bounds apply to that synthetic recipe and the tested
launch conditions. A production game can vary payload size, entity
age, query selectivity and the relation among those operations.

### Targeted crossover follow-up

The original 10k Disordered endpoints were 1% and 10%. The bounded
follow-up added 4% and 7% using the same two seeds and balanced four-pass
design. A separate Ordered 30% confirmation kept its original seed,
step and warm-up counts. All 48 follow-up launches passed full-state
preflight and final replay, with 24 matched pairs and no audit findings.
They remain outside the primary score.

| 10k case | Ratio, seed 12345 | Ratio, seed 20261129 | Range across all pairs | Interpretation |
| --- | ---: | ---: | ---: | --- |
| Disordered 4% | 0.959 | 0.960 | 0.932–0.993 | Each pair favored sparse-set. Both seed medians fell short of the preregistered 5% margin. |
| Disordered 7% | 0.901 | 0.913 | 0.862–0.933 | Stable sparse-set advantage in the follow-up. |
| Ordered 30% confirmation | 0.807 | 0.813 | 0.791–0.862 | Stable sparse-set advantage in the confirmation. The original Ordered 30% includes an opposite pair. |

This narrows the stable Disordered 10k bracket to 1–7%, with 4% near
parity in practical terms. Ordered 10k shows a shift in typical times
without a tight, repeatable threshold. The high-churn confirmation
supports a sparse-set advantage for that recipe and retains the earlier
variance. The stable 100k Disordered advantage for archetype at both
observed endpoints precludes exporting the 10k threshold to larger worlds.
No interpolated rate is presented as a measured threshold.

## Proposed production direction and confidence

Use generational world-local handles and stable internal archetype IDs.
The smallest useful safe-Rust production design would register component
types to runtime IDs, create tables lazily from canonical component
sets, and resolve checked erased typed columns during query preparation.
Start with serial typed access and generation-checked structural commands
applied at a boundary. Use stable serialization keys and identity remapping
when scene persistence arrives. Measure hashed signatures and typed moves
before adding transition or query caches. Generalized lookup and ownership
can change prototype costs, particularly for sparse or heavily fragmented
worlds.

Three mitigations follow from the observed disadvantages. Keep components
that frequently change value in stable bundles where membership semantics
permit. Test non-Copy transfers, zero-sized destructors and migration
failure paths before accepting a general API. Measure capacity after
unload and contraction before choosing any reclamation strategy. The
point-access and membership-change workloads stay in the production
regression plan. Dedicated particle or physics data structures may have
a role if real workloads warrant them, and would add integration and
ownership costs of their own.

The recommendation has good support for these controlled prototypes and
less certainty for a generalized implementation. Stable gameplay
systems often need several components at once. The measured advantage in
those loops is large enough to outweigh the measured structural
disadvantages under the original and all specified sensitivity weights.
Dynamic registration, safe mutable query borrowing, resource destruction,
and profiling of retained tables deserve early validation. Revisit the
choice if a generalized archetype loses its representative simulation
advantage, if play traces show member changes and point access dominating
the frame, or if sustained scene streaming leaves unacceptable memory
retention. A dual-store ECS would introduce two mutation and query paths
without direct evidence of a benefit in this project.

## Artifacts and reproduction

All raw results and case definitions are in ignored `evidence/007a3b/`.
Every session preserves its release binary, SHA-256, manifest, runner
metadata, numbered attempts, child affinity and raw reports. The frozen
rubric and both primary-plan hashes remain in the same directory. The
millions and scheduling sessions are distinct from the scored primary
series. The secondary audit read all 153,600 exported step rows and
recomputed their counts and active-time sums. The zero step median
in `long-sparse-5-12345` remains in the launch data and is identified
as a timer-floor match, so a time ratio is unavailable.

| Location under `evidence/007a3b/` | Contents |
| --- | --- |
| `pilot-priority/`, `pilot-scale/` | Completed full-state sizing and correctness companions |
| `primary-priority/`, `primary-scale/`, `primary-sizing.csv` | Frozen primary matrix, per-recipe sizes and measured attempts |
| `retention/` | Untimed six-checkpoint pairs |
| `long-correctness/` | Longer representative 1k replays |
| `secondary-pinned-a/`, `secondary-inherited-a/`, `secondary-inherited-b/`, `secondary-pinned-b/` | Balanced scheduling series and raw samples |
| `million/`, `million-memory/`, `million-sizing.json` | Separate timed trials, diagnostic captures and scaling plan |
| `crossover-refinement/` | Separate churn follow-up and Ordered confirmation |
| `analysis-primary/`, `analysis-supplement/`, `analysis-refinement/` | Attempts, per-repeat and per-launch means/medians, paired ratios and throughput, case summaries, retained capacities and findings |
| `scoring-primary/`, `scoring-primary-rounding-rejected/` | Accepted score and original rejected derived calculation |
| `final-*.txt` | Final workspace and release verification logs |

Commands below assume saved artifacts and a fresh output name. The
analysis and scoring steps do not launch benchmarks.

```powershell
$root = 'evidence/007a3b'
New-Item -ItemType Directory -Force 'target/007a3b-reproduction' | Out-Null
$work = (New-Item -ItemType Directory -Path ('target/007a3b-reproduction/' + [guid]::NewGuid())).FullName
.\experiments\ecs\analyze-evaluation.ps1 -InputRoot $root -OutputDirectory "$work/analysis" -Series @('pilot-priority','pilot-scale','primary-priority','primary-scale','retention')
.\experiments\ecs\score-evaluation.ps1 -AnalysisDirectory "$work/analysis" -Definitions "$root/case-definitions.json" -OutputDirectory "$work/scoring" -CorrectnessGatePassed
.\experiments\ecs\analyze-evaluation.ps1 -InputRoot $root -OutputDirectory "$work/secondary" -Series @('long-correctness','secondary-pinned-a','secondary-inherited-a','secondary-inherited-b','secondary-pinned-b','million','million-memory') -VerifySampleRows
.\experiments\ecs\analyze-evaluation.ps1 -InputRoot $root -OutputDirectory "$work/refinement" -Series @('crossover-refinement')
```

Use `-CorrectnessGatePassed` only after verifying case and safety
evidence. `size-evaluation.ps1` derives primary sizing from the matching
frozen pilot inputs and writes new plan files. Use the local
`format-evaluation-tables.ps1` artifact to format the audited primary and
supplemental pair tables. To resume an interrupted measurement, use
`-ResumeDirectory` with an editable copy of the session in `target/`.
It verifies the saved executable and skips completed attempts. A fresh benchmark reproduction
can use the saved configuration and a distinct output root.

```powershell
$session = "$root/<series>/<session>"
Copy-Item -LiteralPath $session -Destination "$work/resume-session" -Recurse
.\experiments\ecs\run-benchmarks.ps1 -ResumeDirectory "$work/resume-session"
.\experiments\ecs\run-benchmarks.ps1 -ConfigPath "$root/primary-priority.json" -AffinityMask 0x1 -OutputRoot "$work/primary"
```

Windows PowerShell 5.1 used its default Restricted execution policy on
this host. The verification loaded the reviewed local scripts as parsed
script blocks in the existing command session. The machine's settings
and the session's policy stayed unchanged.

```powershell
$file = (Resolve-Path -LiteralPath 'experiments/ecs/run-benchmarks.ps1').Path
$tokens = $parseErrors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($file, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors) { throw ($parseErrors -join [Environment]::NewLine) }
$runner = $ast.GetScriptBlock()
& $runner -ConfigPath "$root/primary-priority.json" -AffinityMask 0x1 -PlanOnly
```

The evaluation and recommendation are complete. The project owner retains
the decision on the production architecture and its first implementation
scope.
