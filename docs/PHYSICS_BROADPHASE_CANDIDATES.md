# Broad-phase grid and sweep candidates

Assignment 009A.2B implements two isolated candidates, checks their
live state and indices, and measures their behavior on development
and pilot workloads. The 009A.1 bounds and the 009A.2A exhaustive
oracle define correctness. Production algorithm selection remains
open. [Shared broad-phase protocol](PHYSICS_BROADPHASE_PROTOCOL.md)

## Common lifecycle and runner

From the workspace root in PowerShell:

```powershell
New-Item -ItemType Directory -Force target/009a2b | Out-Null
$entry = 'investigations/physics-broadphase/main.rs'
rustc --edition 2024 -C opt-level=3 -D warnings $entry -o target/009a2b/broadphase.exe
$exe = 'target/009a2b/broadphase.exe'
& $exe --help
& $exe verify boundaries 100 2 12345 expanding 0 --candidate grid --cell 3 --large 64
& $exe verify axis-transition 512 16 12345 expanding 10 --candidate sweep --axis adaptive --repair 4
& $exe observe realistic 1000 64 730201 expanding 3 --candidate grid --cell 6 --large 64
& $exe sample realistic 25000 4 12345 expanding 4 --candidate sweep --axis adaptive --repair 4 --samples 96 --audit-seed 77219
```

Reference is the default, so existing reference-only commands still
work. Candidate settings come after positional arguments.
`Candidate::configured(initial, Settings)` supplies typed settings.
Every candidate sees the same prepared tight AABB, full collider ID,
body ID and frozen policy. Each candidate owns its own index.
A dense candidate proxy vector and a slot-to-dense-index vector
serve both implementations. Removal swaps the last dense proxy into
the vacated position and repairs its lookup. Updates first check the
full generational ID. Inserting into an occupied slot or modifying a
stale or missing identity returns an error without changing the live
set. The authoritative trace supplies valid generations for inserts
into vacant slots. The candidate lookup has no historical tombstones.

Integrity runs outside the measurement. It checks the proxy count,
authoritative metadata and tight bounds, and both directions of the
slot lookup. Grid and sweep then validate their separate indices.
This catches omissions of isolated proxies even when the pair set
is still empty. Allocation and budget failures are fail-stop. A partial
output or index is never accepted as a complete tick or retried in place.

A selected-tick check executes every normal enumeration from tick 1
through the requested tick. Earlier output is checked for soundness
and index integrity. Exhaustive oracle work applies only at exact
selected ticks. The initial tick 0 check uses a separate candidate
lifetime so ordinary verification matches the cold start of timed
passes. Measurements verify all timed and warm-up ticks exactly.
The shared 600-million examination cap counts only the independent
reference and actual reference-candidate scans.

`sample` additionally selects live identities without looking at the
candidate output. It picks hash-ranked representatives by body type,
center quadrant and AABB side class (under 0.1 m, 0.1–8 m, over 8 m),
then fills remaining places by hash rank. The mixed seed, selected
full IDs, comparisons and covered pairs are logged per checked tick.
The auditor scans all other live proxies for each selected identity,
deduplicates the **expected** neighborhood union when both endpoints
were sampled, and exactly compares the corresponding final output.
Every emitted pair is also checked for soundness and uniqueness.
Missing pairs between two unsampled identities can escape detection.

## Uniform grid

The grid uses reusable flat arrays for per-proxy coverage, ordinary
memberships and oversized proxies. The membership key is
`(cell_x, cell_y, dense_index)`. Sorted runs identify occupied sparse
cells and permit sequential traversal. A hash map would avoid sorting
but introduces per-cell table and allocation behavior. Incremental
cell maintenance could help partial movement but would need removal
and insertion bookkeeping. This candidate rebuilds and sorts on
bounds or structural changes, reuses capacity, and skips the build
on unchanged and policy-only ticks. There is no nested cell map or
materialized array of raw pairs.

```text
A is present in cells (0,0) ... (2,1).
B is present in cells (1,0) ... (3,1).

               x=0    x=1    x=2    x=3
        y=1     A      AB     AB     B
        y=0     A      AB*    AB     B

* The lowest shared cell owns the pair.
```

For both ends of each represented interval the cell is
`floor(bound / cell_size)`, and the resulting integer range is
inclusive. A positive divisor makes rounded floating-point division
monotone. Floor is monotone too. If two intervals contain the same
represented coordinate `q`, both mapped ranges include its cell.
Their two-dimensional rectangular cell ranges therefore intersect
even when q is an equal endpoint or rounds onto a cell boundary.
Rounding can add cell encounters. Final overlap still uses the
original represented AABB. Floor handles negative values, where a
truncating cast alone would round toward zero. The code checks i32
conversion, inclusive range length and the product before allocating.
[Rust `f64::floor`](https://doc.rust-lang.org/std/primitive.f64.html#method.floor)

For two ordinary proxies sharing cells, the componentwise maximum of
their two minimum cell keys is the unique low corner of the
intersection of the ranges. Only that cell owns the pair. Other
shared cells still count as encounters and duplicate ownership
rejections. An oversized proxy contributes no memberships. It is
checked once against every ordinary proxy and once against each
later oversized proxy. Final filtering is identical for both paths.
A change can move a proxy into or out of the oversized set at the next
enumeration. Removal leaves no memberships after the rebuild.

`--cell` allows 0.001–100,000 m. `--large` allows a footprint threshold
of 1–4,096 cells. CLI baseline settings are 3 m and 64 cells.
Index validation checks current coverage, strict membership order,
unique entries, exact per-proxy coverage cardinality, and an exact
oversized partition. Membership count plus unique containment implies
that every required cell exists. A fault test removes a required
entry and verifies that validation detects it.

Grid raw encounters are all unordered within-cell pairs before
ownership plus direct oversized examinations. Summing accepted,
ineligible, disjoint and ownership rejections therefore gives raw.
Diagnostics report cells, memberships, max occupancy, max ordinary
footprint, oversized count, avoided memberships, direct examinations,
duplicate encounters and rebuilds. Mean occupancy is memberships
divided by occupied cells. Avoided memberships accumulate in u128;
the report saturates at u64 with an explicit flag. Sort and traversal
cost depend on memberships and crowding. Many very large colliders
can put substantial work on the direct path even with few overlaps.

## Sweep and prune

The sweep keeps one cached minimum and a dense index per proxy,
sorted on the active axis. Minima use a total ordering with exact
equal endpoints ordered by full identity, including the two signed
zeros. The scan accepts projected interval encounters until
`other.min > first.max`. Equality is visited. The final predicate
applies policy and the exact two-axis test, so a long interval
containing many short intervals is tested against each of them.
No active-set allocation or explicit start/end array is required.

```text
in increasing order of minima

long        [-----------------------------]
small 1        [----]
small 2                    [-----]
boundary                                  [-------]
gap                                          [-----]

Each outer interval scans through its own maximum.
```

The fixed choices are `--axis x` and `--axis y`. Adaptive uses the
spread of AABB centers divided by the sum of widths on each axis.
The common population factor cancels when comparing the axes.
Initial score ties favor X. The other axis must exceed the current
score by 25% to switch. Stats are recomputed only on dirty bounds
or structural changes. This naturally chooses the long axis of a
lane, but bounding extremes and very long boxes can misrepresent
local overlap density. It is a heuristic rather than an attempt to
measure both axes and pick the winner. An axis switch is a full sort.

Structurals rebuild the ordering from current dense indices. On
changed bounds without structural changes, the candidate refreshes
the retained entries. It repairs order by adjacent swaps up to
`repair × live_count`, then falls back to standard in-place unstable
sorting. `--repair 0` always sorts dirty order with the standard
sort. The supported range is 0–16 swaps per proxy. The default is
adaptive with factor 4. A no-change or policy-only tick preserves
the order and performs the pair scan directly. Structural work,
axis statistics, repair and fallback all stay in the timed path.
Sorted minima need one entry per proxy, while explicit endpoints
would need two and an active traversal structure. [Rust slice sorting](https://doc.rust-lang.org/std/primitive.slice.html#method.sort_unstable)

Integrity verifies exactly one correctly keyed entry per proxy and
strict total order. An injected duplicate entry is detected
independently of output. Sweep raw encounters are projected
interval pairs before policy or secondary rejection. Diagnostics
separate axis, switches, sorts, repair attempts, swaps, fallbacks,
raw encounters, ineligible pairs, secondary rejects and accepted
pairs. Neither the grid's raw count nor the sweep's raw count
includes all index maintenance work.

## Resource and memory accounting

The 009A.2A budgets remain in place. Grid caps ordinary memberships at
1,048,576 and oversized scan work at 8,000,000 slot visits per tick.
Each optimized candidate caps raw encounters at 5,000,000 per tick.
Sweep separately caps repair work as described above. Lookup and
ordering arrays are bounded by the 100k live/slot limit. The sampled
auditor accepts at most 128 identities per checked boundary and
60,000,000 neighborhood examinations per run. Output remains capped
at 262,144 final pairs per tick. The cooperative deadline is 20 s.
Timeouts, bad config, integrity defects and budget exits remain
distinct. A dense population can hit the raw or output limits even
when the allocated index is modest.

Memory reports live and reserved proxy bytes, initialized and
reserved index bytes, scratch, and live and reserved output bytes.
An empty lookup slot still occupies initialized index bytes. Index
estimates cover the lookup and all candidate arrays. The candidates
use in-place sorting and require no separate heap scratch. The report
excludes temporary validation allocations, authoritative trace
storage, allocator overhead, stack use and complete process peaks
from candidate-owned memory. Shared replay and output are reported
separately. Capacity can be retained after contraction, which helps
avoid reallocation when the same population grows again.

## Supplemental recipes and correctness

The original 13 workloads were preserved. The new binary reproduced
all 234 original snapshot rows from the 009A.2A binary across
seeds 12345 and 77123 and expanding/fixed density. These include
state digests, bounds aggregates and counts of each operation class.

| Supplemental recipe | Design | Pilot N / ticks | Operations per pass, remove / insert / bounds / policy |
| --- | --- | ---: | ---: |
| `realistic` | Slow coherent motion and box rotation among kinematic and dynamic bodies only. Static bounds and body kinds remain fixed. Filter edits still occur. | 1,000 / 64 | 0 / 0 / 21,608 / 432 |
| `long-churn` | Eight contraction and refill cycles using the pulse schedule and new generations. | 1,000 / 64 | 2,000 / 2,000 / 24,496 / 377 |
| `extremes` | Radius-10,000 circle and a thin box with half-extents 10,000 and 0.0001 m, surrounded by 0.0001–0.001 m shape dimensions. Cap 256. | 192 / 8 | 0 / 0 / 0 / 0 |
| `crowded` | Groups of 32 in small local squares at 8 m spacing. Cap 1,024. | 512 / 8 | 0 / 0 / 0 / 0 |
| `axis-transition` | A horizontal lane rotates through interpolated centers into predominantly Y spread and returns. No-change eighth ticks stay in the trace. | 512 / 64 | 0 / 0 / 12,288 / 222 |

All 27 standalone tests passed. Automated exact tests exercise
initial and changed state across all 18 recipes, five candidate
configurations, two development seed/density combinations and
16 ordinary ticks per case. Coherent, static-preserving and churn
workloads also compare 96 ticks. Analytical and adversarial checks
cover shared cells, oversized transitions, represented touching and
one-step gaps, repeated equal sweep minima, long contained intervals,
reverse ordering and fallback, adaptive switching, stale operations,
policy-only changes, raw/proxy work and allocation-size caps,
and isolation of incomplete results. The geometry and feasibility
suites reran with 13 and 12 passes. All six workspace checks passed.

Both 25k sampled checks examined 2,399,904 neighborhood comparisons
from 96 sampled IDs at tick 4. They covered 17 pairs and agreed on
1,469 sound final pairs and the same digest. Both 100k horizontal
runs examined 3,199,968 comparisons from 32 sampled IDs with zero
pairs. These are sampled completeness checks. They do not prove the
unobserved neighborhoods. A 4,000-proxy vertical lane with fixed X
was deliberately stopped by the raw encounter cap. The failure and
exact reproduction are preserved with the evidence.

## Release pilot evidence

The fixed executable used Rust 1.100.1, edition 2024 and
`-C opt-level=3` on Windows 10.0.26300 and an Intel Core i9-12900KF.
It ran sequential fresh processes under inherited scheduling, without
pinning or a power-plan override. One warm-up and three measured
passes started from clean candidate state and empty output. The first
tick includes deferred index build and output growth. Later ticks
reuse buffers. Construction and changes, pairs, complete ticks and
capacity were measured separately. Oracle, trace and integrity work
were outside the stage timers. Measurement-only scheduling noise and
cache effects from verification were possible.

There were 88 complete launches and 3,612 timed ticks. The frozen
initial matrix covered tuning and representative workloads. A second
16-launch confirmation matrix was recorded after inspection of the
first pilot. Both used seed 730201 only. Each measured boundary had
an exact matching oracle output and passed internal checks.
Raw samples, operation totals, build timings, memory, per-tick diagnostics,
binary hash and both invocation matrices are in `evidence/009a2b/`.

Median complete tick in µs for the paired 3 m/64 grid and adaptive/4
sweep. The report retains individual samples, separate phases and
percentiles rather than comparing pooled medians across workloads.

| Pilot case | Samples each | Final pairs/tick | Grid | Sweep |
| --- | ---: | ---: | ---: | ---: |
| Sparse still 1k | 24 | 52 | 8.15 | 39.75 |
| Sparse moving 10k | 12 | 545–562 | 959.40 | 1,485.75 |
| Coherent 1k | 24 | 49–52 | 88.15 | 47.75 |
| Mixed 1k | 24 | 1,357–1,430 | 218.90 | 95.45 |
| Clusters 1k | 24 | 1,079–1,561 | 171.20 | 177.15 |
| Static-heavy 10k | 6 | 66 | 992.75 | 1,201.30 |
| Teleports 1k | 24 | 44–54 | 91.40 | 49.35 |
| Stable churn 1k | 24 | 47–53 | 87.70 | 67.75 |
| Horizontal 1k | 24 | 0 | 3.85 | 1.40 |
| Vertical 1k | 24 | 0 | 3.80 | 1.50 |
| Dense 250 | 24 | 31,125 | 339.95 | 249.40 |
| Extremes 192 | 24 | 63 | 2.95 | 1.30 |
| Crowded 512 | 24 | 6,582 | 70.70 | 158.80 |
| Realistic 1k | 192 | 41–52 | 85.35 | 47.00 |
| Long churn 1k | 192 | 19–57 | 82.90 | 48.15 |
| Axis transition 512 | 192 | 0–127 | 4.00 | 0.90 |

The initial tuning records all combinations tried. Grid tested
cell sizes 1.5, 3 and 6 m at 64 cells, plus thresholds 16 and 1,024
at 3 m. Sweep tested X/4, Y/4, adaptive/4, adaptive/0 and adaptive/1.
Each configuration ran coherent, mixed, teleports and vertical.
On mixed, grid 3 m thresholds 64 and 1,024 measured 217.30 and
390.15 µs. The larger threshold placed more big proxies into the
ordinary index. The unfavorable fixed X sweep measured 3,461.60 µs
on the vertical lane and was preserved. Adaptive/4 and fixed Y
both measured 1.50 µs there.

| Confirmation | Grid 3 m / 6 m | Sweep adaptive/4 / adaptive/1 |
| --- | ---: | ---: |
| Sparse moving 10k | 1,034.85 / 788.25 | 1,536.75 / 1,418.55 |
| Static-heavy 10k | 1,015.30 / 752.50 | 1,316.05 / 1,213.95 |
| Crowded 512 | 71.10 / 70.60 | 158.30 / 161.05 |
| Long churn 1k | 83.45 / 67.30 | 47.80 / 49.25 |

Proposed comparison starting points are **grid 6 m / 64 cells**
and **sweep adaptive / 4 swaps per proxy**. Grid 6 m reduced the
largest sparse-moving membership count from 22,345 to 15,554 and
peak index reservation from 917,504 to 720,896 bytes in the
confirmation. It also raised raw encounters from 3,415 to 6,723,
so gains depend on the cost of rebuild and scan at the chosen
density. Grid 3 m still did better on the vertical lane. Adaptive/4
was faster than adaptive/0 in the initial coherent, mixed and
teleport configurations. Factor 1 was better in two confirmation
scenes and slightly slower on churn/crowding. Keep both settings
available for future sensitivity and freeze the comparison settings
before the final evaluation. CLI grid defaults retain the explicit
3 m / 64 research baseline.

Long churn measured 192 samples per candidate. For the paired
baseline grid/sweep, median early tick was 100.7/74.2 µs, unchanged
10.0/42.3 µs, partial 82.9/42.45 µs, full 88.3/54.5 µs and structural
77.05/67.45 µs. Complete-tick p95 was 99.4/79.2 µs and p99 was
187.8/88.3 µs. Category medians group different timesteps of the
same work class. A contraction can cost less than a full tick
because fewer live colliders remain. The realistic sweep p99 of
288 µs compared with a 47.0 µs median illustrates noisy tail
samples under inherited scheduling. No p95 is reported under
20 samples or p99 under 100.

At the first long-churn contraction in pass one, both live proxy
payloads declined from 56,000 to 42,000 bytes, retaining 57,344
reserved proxy bytes. Grid index live bytes fell from 59,768 to
46,472 while retaining 81,920 bytes. Sweep index live bytes fell
from 24,000 to 20,000 while retaining 24,576. Both retained 1,024
pair-output bytes. At regrowth the reservation was reused.
`pilot-checkpoints.csv` records matched early and late contractions,
regrowth, axis switches, no-change ticks and the teleport burst.
This describes capacity retention across the trace. It does not
estimate allocator fragmentation or service-level latency.

## Remaining work

**009A.2C** implements a dynamic AABB tree under the same contract
and tuning opportunity. It must validate tree shape, parent/child
and live/free relationships, location lookup, height, fat-bound
containment and tight metadata. Test omission of isolated colliders,
stale generations, removals, reinsertion, fat-to-tight filtering and
contracting/regrowing workloads. Budget node storage and traversal,
and record raw traversal, reinsertions, scratch and capacity.
Run the shared exact/sampled development suite and comparable
pilot-only configurations. Keep oracle, reference accounting and
tight final pairs independent of tree maintenance.

**009A.2D** is the controlled comparison. Freeze owner-reviewed
candidate settings, matrix, fairness rules and correctness coverage.
Run matched measurements and approved holdouts. Document interrupted
attempts and exact versus sampled guarantees. Compare throughput,
tails, construction, structural work, tuning sensitivity, memory
and complexity before proposing a production default. No candidate
has been selected for production.
