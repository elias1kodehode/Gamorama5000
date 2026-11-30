# Frozen broad-phase evaluation

Assignment 009A.2D compares the standalone 2D broad-phase candidates for
Gamorama5000. The measured task is to emit the complete canonical unordered
set of eligible pairs whose tight AABBs overlap inclusively. A pair uses
both full generational collider IDs. Bounds maintenance, lifecycle changes,
pair discovery, filtering, output growth and clearing are charged to the
candidate. Workload generation, authoritative replay, oracle checks, index
validation and diagnostics are outside the candidate timings. The timings
describe one part of a CPU physics step.

## Frozen configurations

The starting tree was clean at `8fc9510d24daccb857902d1c1915744d91aaef05`
on `main`. All 17 starting research source hashes agreed with the owner-
reviewed 009A.2D.0 snapshot. The only existing Rust source changed for this
assignment was the runner. It adds candidate-free exact preflight and an
untimed operation-order digest. Candidate sources, trace semantics, pair
contract, resource limits and production engine source are independently
checked by hash or Git diff.

| Candidate | Arguments |
| --- | --- |
| Reference | `--candidate reference` |
| Uniform grid | `--candidate grid --cell 6 --large 64` |
| Sweep and prune | `--candidate sweep --axis adaptive --repair 4` |
| Dynamic AABB tree | `--candidate tree --tree-build spatial --margin 0.1 --relative 0.05` |

The tree uses spatial median bulk construction. Incremental insertion,
removal, rotations and fat-bound maintenance use the preceding implementation.
The sequential builder remains available for reproducing 009A.2D.0.
The sealed desktop manifest SHA-256 is
`7c5f2219a6b7abe4f8777fc8397cb4fc73edcf5217a968388b47787a9b1f5bc3`.
One executable serves every candidate, with SHA-256
`6f024c1195adf92f0b3c38218a9494ef1ca788834fad712201e1ff9e594858ba`.

## Protocol and interpretation

- The two reserved primary seeds are 20261130 and 416993. The matrix has
  40 primary exact cases, 12 supplemental exact cases, two conditional exact
  companion slots, eight separately identified sampled large cases and
  three independent holdouts. The frozen matrix gives recipe, population,
  density, ticks, order, parameters and case/launch IDs.
- Each eligible candidate has three fresh process launches per case.
  A launch has one warm-up trace and three measured traces. Every pass
  starts with a new candidate and empty pair output. Candidate order
  rotates by case and process block. Reference timing uses the same
  case and coverage when five exhaustive passes fit the 600-million
  examination cap. The exact oracle still serves the optimized candidates
  when the reference timing pass is preflight-ineligible.
- Exact preflight observes the oracle's ordinary-tick work and retained
  output limits before candidate timings. Initial tick-zero verification
  uses a separate eligible candidate lifetime. Exact verification compares
  the complete pair set on every ordinary tick, including warm-up.
- Large cases use soundness and uniqueness checks for all emitted pairs,
  complete index integrity on each tick, and exhaustive neighbor checks
  for 32 predetermined collider IDs on ticks 1 and last in all four
  passes. Audit seed 77219, analytical lane expectations, and exact
  smaller companions are shared. Cross-candidate pair digests corroborate
  the observed result. Pairs between unsampled IDs have weaker coverage.
- The full tick includes the ordered change groups and pair stage.
  Constructor, first tick and their per-pass sum distinguish eager and
  deferred startup. Working sets and scheduling can change between timed
  regions because validation is interleaved. Warm-up uses a separate pass
  inside each process; first-tick cost is measured on fresh indices in that
  warmed process.
- Per-launch statistics use count, min, max, arithmetic mean and median.
  Nearest-rank p95 requires 20 samples and p99 requires 100. Candidate
  ratios use the fastest complete optimized candidate in the same block,
  case and verification scope. Case views use medians of the three
  per-launch estimates. Repeated deterministic ticks in one process share
  state and are not independent observations. The data preserves outliers.
- Timing uses Rust's monotonic Windows performance counter. The host
  reports a 10 MHz counter, equivalent to 100 ns per count. Small timing
  differences near this scale and scheduler interruptions deserve limited
  interpretation. Recorded capacity estimates exclude allocator overhead
  and should be read by storage category. Spatial construction ordering is
  a transient allocation separate from retained candidate capacity.

## Desktop execution and coverage

The desktop was a 12th Gen Intel Core i9-12900KF (8 performance and 8
efficiency cores in the model specification, 24 logical processors
observed), Windows build 26300.9974, with 34,163,974,144 bytes of physical
RAM. Phase-entry available memory was 12.36–12.57 GB. Rust 1.100.1
(`20ddd0171`), LLVM 23.1.5 and target `x86_64-pc-windows-msvc` built
the executable with edition 2024, `opt-level=3` and warnings denied.
Python 3.13.7 recorded sequential launches.
[Intel processor specification](https://www.intel.com/content/www/us/en/products/sku/134600/intel-core-i912900kf-processor-30m-cache-up-to-5-20-ghz/specifications.html)

The launching PowerShell and a test child both showed affinity mask
`0x1`. The scheduler and candidate processes inherit the mask. Logical
CPU 0's core type remains unverified. Every phase retained the
High Performance power-plan GUID `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`.
Environment files record the highest cumulative-CPU process names at
phase entry. Desktop applications were present. No sustained load,
temperature or CPU frequency measurements were obtained.
[Windows process affinity](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setprocessaffinitymask) ·
[Rust timing clock](https://doc.rust-lang.org/std/time/struct.Instant.html)

| Tier | Active cases | Exact launches | Sampled launches | Ineligible timed slots | Budget exits | Measured ticks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Primary | 40 | 420 | 0 | 60 | 0 | 9,216 |
| Supplemental | 12 | 144 | 0 | 24 | 0 | 19,584 |
| Large | 8 | 0 | 60 | 24 | 12 | 468 |
| Holdouts | 3 | 21 | 9 | 6 | 0 | 558 |
| Total | 63 | 585 | 69 | 114 | 12 | 29,826 |

The independent audit reconciled 1,069 planned IDs, including 63
successful preflights and 195 separate successful tick-zero checks.
It recomputed Rust's reported statistics from the raw values and
checked case and attempt alignment, completed markers, raw hashes,
operation-order and state digests, per-tick exact pair signatures and
sampled boundary agreement. Entire exact sets were checked by the
runner on 39,072 ordinary ticks including warm-up. The sampled tier
and holdout contributed another 696 ordinary ticks checked for
soundness, uniqueness and index integrity, including warm-up. Its
552 neighborhood audits covered 1,420,782,336 comparisons across
launches. At 100k, the per-launch count was 25,599,744, below the
60-million limit. Checking a neighborhood repeatedly exercises the
same seed and IDs. Boundaries have seed-independent geometry and
output. Dense pair counts and lane zero counts are analytical, with
seed-dependent dimensions. Repetitions measure timing variability.

Both fixed 10k/8 cluster seeds fit the exact caps. The largest tick
held 154,833 pairs and a whole retained exact replay held 975,411
pairs. The two predeclared 10k/4 companion slots stayed inactive.
Reference observation on 10k/8 clusters would need 1,999,800,000
examinations per launch. For the 10k/4 lanes it would need
999,900,000. Both exceeded the reference timing cap, while the exact
oracle replay fit. Reference timing is unavailable for the sampled
tier by design. Sweep's 12 exits were at the 5-million projected
encounter limit on the first tick of 100k sparse-moving and static-heavy,
both seeds and all three processes. All eligible grid and tree
launches completed. There were no correctness, allocation, output
or deadline failures and no resumed or retried final-seed attempts.
The matrix, affinity, power plan and settings followed the sealed plan.

## Matched primary results

Times are microseconds for a full ordinary broad-phase tick. Each
seed contributes the median of its three per-launch medians. Ranges
span the two seeds, and values are rounded for display. An em dash
denotes absence of a complete timed result. Raw samples, per-launch
summary and paired block ratios are preserved separately.

| Workload | Colliders | Ticks | Reference | Grid | Sweep | Tree |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Sparse still | 100 | 8 | 8.1–8.2 | 0.8 | 1.3–1.4 | 1.3–1.4 |
| Sparse still | 1,000 | 8 | 715–721 | 7.0–8.0 | 40.1–41.0 | 13.4–14.3 |
| Sparse moving | 1,000 | 8 | 749–758 | 67.7–70.7 | 47.2–47.4 | 28.9–29.5 |
| Sparse moving | 10,000 | 8 | — | 772–784 | 1,439–1,453 | 356–378 |
| Clusters, fixed | 1,000 | 8 | 792–793 | 169–173 | 169–175 | 118–120 |
| Clusters, fixed | 10,000 | 8 | — | 10,829–11,158 | 14,675–14,967 | 6,783–6,864 |
| Mixed sizes | 1,000 | 8 | 781–786 | 191–195 | 95–101 | 134–159 |
| Mixed sizes | 10,000 | 8 | — | 11,455–11,590 | 2,728–2,774 | 1,831–1,859 |
| Static-heavy | 10,000 | 8 | — | 735–747 | 1,146–1,176 | 279–289 |
| Coherent movement | 10,000 | 8 | — | 770–772 | 1,385–1,397 | 285–298 |
| Teleports | 10,000 | 8 | — | 768–812 | 1,521–1,576 | 499–534 |
| Stable churn | 1,000 | 8 | 796–808 | 70.6–72.2 | 68.2–68.8 | 38.6–41.0 |
| Stable churn | 10,000 | 8 | — | 771–788 | 1,609–1,645 | 504–516 |
| Pulsed churn | 1,000 | 8 | 737–738 | 58.9–62.4 | 44.8–46.8 | 31.9–32.5 |
| Pulsed churn | 10,000 | 8 | — | 748–751 | 1,367–1,382 | 384–396 |
| Horizontal lane | 10,000 | 4 | — | 61.5–64.7 | 20.9–21.9 | 68.5–70.8 |
| Vertical lane | 10,000 | 4 | — | 59.9–60.0 | 21.7–26.7 | 69.6–69.7 |
| Boundaries | 100 | 2 | 8.9 | 3.6–3.7 | 1.9–2.0 | 2.1 |
| Dense | 100 | 8 | 14.2 | 54.8–54.9 | 39.7 | 56.6–57.2 |
| Dense | 250 | 8 | 82.2–82.8 | 337–339 | 255–256 | 354–358 |

The paired block ratios support the large primary differences. On
10k sparse-moving, median matched grid/tree ratios were 2.01–2.21×,
and sweep/tree were 3.75–4.04×. On 10k fixed clusters, grid/tree
was 1.60–1.63× and sweep/tree 2.13–2.17×. The grid led unchanged
sparse scenes. Sweep led the narrow zero-output lanes and 1k mixed
sizes. The reference led the analytically dense small fixtures with
4,950 or 31,125 pairs per tick. In these dense fixtures the indexes
still have to enumerate extensive output. Tiny differences around
the 100 ns counter increment, including sweep versus tree in the
small boundary fixture, carry little decision weight.

## Supplemental tiers and independent holdouts

The same aggregation and units apply here. Each holdout value uses
its single reserved seed. All lane cases emitted zero pairs, agreeing
with the independent spacing bound and exact smaller lanes.

| Tier | Workload | Colliders | Ticks | Reference | Grid | Sweep | Tree |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Exact supplemental | Realistic static-preserving | 1,000 | 64 | 756–758 | 67.5–69.0 | 46.4–46.5 | 22.0–23.6 |
| Exact supplemental | Long churn | 1,000 | 64 | 746–753 | 65.3–67.3 | 48.2–48.8 | 38.8–42.1 |
| Exact supplemental | Long teleports | 1,000 | 64 | 765–772 | 69.0–71.5 | 53.5–54.0 | 51.5 |
| Exact supplemental | Axis transition | 512 | 64 | 199 | 5.4–5.5 | 0.9 | 8.2–11.0 |
| Exact supplemental | Crowded clusters | 512 | 8 | 215–216 | 71.0–71.3 | 156 | 109 |
| Exact supplemental | Extreme sizes | 192 | 8 | 28.9 | 3.1–3.2 | 1.3 | 3.9–4.3 |
| Sampled | Sparse moving | 100,000 | 2 | — | 9,950–10,215 | Budget exit | 5,282–5,462 |
| Sampled | Static-heavy | 100,000 | 2 | — | 9,814–9,965 | Budget exit | 4,385–4,765 |
| Sampled | Horizontal lane | 100,000 | 2 | — | 3,600–3,624 | 639–650 | 1,014–1,054 |
| Sampled | Realistic static-preserving | 25,000 | 4 | — | 2,090–2,219 | 5,466–5,636 | 875–885 |
| Exact holdout | Mixed sizes, fixed | 1,000 | 8 | 790.7 | 189.9 | 95.9 | 140.8 |
| Exact holdout | Teleports | 10,000 | 8 | — | 770.1 | 1,514.0 | 540.3 |
| Sampled holdout | Mirrored vertical lane | 100,000 | 2 | — | 3,975.8 | 643.4 | 1,163.5 |

On 25k realistic, matched grid/tree ratios were 2.31–2.51× and
sweep/tree ratios were 6.16–6.59×. At 100k the tree
completed both general sparse fixtures and the lane. Sweep's 100k
lane lead also held on the mirrored holdout. The exact teleport
holdout confirmed the tree's 10k advantage. The fixed-density mixed
holdout confirmed the tree's small-scene disadvantage against sweep
(1.50× sweep's latency across matched blocks). The large traces
demonstrate bounded capability on these fixtures. Two or four
ticks give limited evidence about sustained behavior.

## Startup, lifecycle and tails

The table uses seed 20261130 and the median of three launch medians,
in microseconds. Each combined value first sums constructor and first
tick within the same pass. The separate stage medians can differ from
their median combined sum.

| Case | Candidate | Constructor | First tick | Combined | All-tick pair stage |
| --- | --- | ---: | ---: | ---: | ---: |
| Sparse still 100 | Reference | 0.3 | 8.2 | 8.5 | 8.1 |
| Sparse still 100 | Grid | 1.0 | 5.8 | 6.8 | 0.7 |
| Sparse still 100 | Sweep | 0.9 | 2.9 | 3.9 | 1.3 |
| Sparse still 100 | Tree | 10.5 | 1.6 | 12.0 | 1.2 |
| Sparse moving 10k | Grid | 120 | 812 | 928 | 756 |
| Sparse moving 10k | Sweep | 112 | 1,667 | 1,793 | 1,435 |
| Sparse moving 10k | Tree | 1,813 | 380 | 2,171 | 291 |
| Fixed clusters 10k | Grid | 137 | 11,328 | 11,463 | 11,125 |
| Fixed clusters 10k | Sweep | 137 | 14,474 | 14,722 | 14,935 |
| Fixed clusters 10k | Tree | 1,770 | 6,051 | 7,914 | 6,348 |
| Static-heavy 100k | Grid | 1,227 | 9,945 | 11,156 | 9,741 |
| Static-heavy 100k | Tree | 23,156 | 4,542 | 27,437 | 4,528 |

Tree construction moves cost to startup. Counting deferred work
changes the startup ordering in some fixtures. At 10k fixed clusters
the tree has the slowest constructor and fastest combined startup.
At 100k static-heavy, its combined startup was 27.4 ms and grid's
was 11.2 ms. These results matter for interactive spawning or scene
load budgets even when ordinary ticks favor the tree.

For the long traces, the table reports seed 20261130 median phase
times in microseconds. Each bucket uses the median of three launch
medians at the same phase. `phase-summary.csv` also reports remove,
insert, bounds, policy and pair stages, with per-phase sample counts
and tails where supported.

| Trace phase | Samples per launch | Grid | Sweep | Tree |
| --- | ---: | ---: | ---: | ---: |
| Realistic unchanged | 24 | 10.6 | 41.9 | 17.5 |
| Realistic partial motion | 165 | 69.4 | 46.7 | 23.1 |
| Long churn contraction | 24 | 51.2 | 46.7 | 36.7 |
| Long churn partial motion | 96 | 67.3 | 47.7 | 33.5 |
| Long churn full motion | 21 | 71.6 | 53.2 | 65.5 |
| Long churn regrowth | 24 | 75.2 | 76.9 | 155.7 |
| Long churn unchanged | 24 | 10.9 | 42.5 | 25.1 |
| Long teleport burst | 48 | 72.2 | 83.2 | 87.2 |
| Long teleport full motion | 45 | 73.0 | 54.4 | 97.4 |
| Long teleport partial motion | 72 | 70.8 | 52.5 | 38.5 |
| Long teleport unchanged | 24 | 11.1 | 44.5 | 27.3 |
| Axis transition motion | 72 | 26.1 | 4.1 | 115.0 |
| Axis transition policy-only | 24 | 3.9 | 0.9 | 6.6 |
| Axis transition unchanged | 93 | 3.7 | 0.8 | 7.2 |

The tree's 155.7 μs regrowth included median insertion and bounds
stages of 52.1 and 72.5 μs. Its 87.2 μs teleport-burst median included
55.3 μs of bounds maintenance. Axis transition motion spent
100.9 μs in the tree's bounds stage. These are examples of maintenance
cost dominating a fast pair stage. In the corresponding grid and
sweep phases, most time was in pair enumeration and repair or rebuild
inside that stage. Ordinary all-tick medians would hide these trade-offs.

The table below preserves fresh-process variation and within-process
tails separately. Values in each column span the three launches for
seed 20261130. Tails use the raw ticks inside each launch.

| Case | Candidate | Launch medians (μs) | Launch p95 (μs) | Launch p99 (μs) |
| --- | --- | ---: | ---: | ---: |
| Sparse moving 10k | Grid | 775–787 | 916–993 | — |
| Sparse moving 10k | Sweep | 1,436–1,459 | 1,678–1,947 | — |
| Sparse moving 10k | Tree | 344–397 | 1,525–1,560 | — |
| Fixed clusters 10k | Grid | 10,861–11,358 | 12,738–14,241 | — |
| Fixed clusters 10k | Sweep | 14,570–15,041 | 16,295–20,131 | — |
| Fixed clusters 10k | Tree | 6,821–6,934 | 7,753–9,125 | — |
| Realistic 1k | Grid | 68.8–69.2 | 79.1–98.6 | 131–185 |
| Realistic 1k | Sweep | 45.8–46.9 | 52.5–65.0 | 79–831 |
| Realistic 1k | Tree | 21.9–22.3 | 41.2–42.2 | 44–249 |
| Long churn 1k | Grid | 67.3–67.4 | 79.4–85.8 | 93–523 |
| Long churn 1k | Sweep | 48.1–48.5 | 78.4–84.5 | 172–901 |
| Long churn 1k | Tree | 36.9–44.5 | 164–179 | 199–3,261 |

The 10k sparse-moving tree owns the median advantage and has a
higher p95 than grid in these blocks. Long-churn regrowth is a
repeatable cost, and the raw extreme timing in one tree launch
adds variability beyond the typical regrowth cost. The evidence
cannot assign the whole extreme to scheduler interference or index
work. All valid observations remain in the archive. Four-tick lanes
and two- or four-tick sampled cases lack per-launch p95 and p99.
An eight-tick trace has 24 observations, enough for p95 only.

## Memory and candidate work

The retained capacities below are candidate proxy, index and scratch
storage, summed at the measured peak. Trace, output and verification
storage are separate. Values use seed 20261130, block 1, in MiB.

| Case | Grid retained | Sweep retained | Tree retained | Shared peak output reserved | Retained oracle pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Long churn 1k | 0.109 | 0.078 | 0.177 | 0.002 | 0.049 |
| Fixed clusters 10k | 1.750 | 1.250 | 2.813 | 4.000 | 14.884 |
| Static-heavy 100k | 11.392 | — | 17.167 | 0.016 | Sampled |

The tree's temporary ordering buffer requests 4 bytes per initial
proxy, or 4,000, 40,000 and 400,000 bytes for these cases. It has
ended before the constructor's retained-capacity snapshot. For the
100k static-heavy tree at construction, live and reserved proxies
were each 5,600,000 bytes, and live and reserved index storage were
each 12,399,944 bytes. At first and second tick it retained 1,088
bytes of scratch and the index size was unchanged. The grid's
initial index reserved 800,000 bytes. It grew to 6,345,728 after the
first tick with 5,063,420 live index bytes. The 100k static-heavy
trace reserved 6,521,232 bytes independently of the candidate.

At long churn's first peak, contraction and regrowth, all three
held 57,344 reserved proxy bytes while live proxy bytes changed
from 56,000 to 42,000 then 56,000. Tree index live bytes changed
from 123,944 to 95,944 and back while reserved capacity stayed
126,976. Grid index reserved 57,344 throughout those boundaries
and sweep reserved 24,576. Their live index bytes dropped during
contraction. At the final tick, tree index capacities matched
regrowth and the shared output still reserved 2,048 bytes. The
full memory CSV includes build, ordinary tick, motion, peak,
contraction, regrowth and final rows, and separates live from
reserved proxies, index and scratch. Retained exact pair bytes
cover the oracle pair payload, and additional transient verification
and allocator overhead lack process-level accounting.

- **Reference.** The simple contiguous exhaustive scan has very low
  setup overhead and leads on the measured small all-overlap cases.
  It remains useful as an independent development oracle. Even
  one exact replay is quadratic, which limits the testable scale.
- **Grid.** Unchanged ticks can reuse memberships. Updating or
  replacing proxies causes repeated rebuilds in this implementation.
  At 10k mixed sizes, seed 20261130 tick 8 had 157 oversized proxies,
  1,557,597 direct examinations and 13,374 outputs. At 10k fixed
  clusters, tick 2 reached maximum occupancy 323, with 1,310,486
  cell encounters and 255,116 duplicate ownership encounters. The
  crowded 512 fixture favored grid despite the 10k cluster result
  favoring tree. The fixed cell size, oversized path and duplicate
  handling are important performance variables and implementation costs.
- **Sweep.** The compact ordered arrays have low retained memory.
  The adaptive axis selected useful separation on both lanes and
  through the axis transition fixture. In the 10k sparse-moving
  example, tick 8 had 186,356 projected encounters, 150,167
  secondary-axis rejects, 575 accepted pairs and zero adjacent swaps
  that tick. The 100k failures occurred on the first projected scan,
  showing a limit even when inexpensive order maintenance is available.
  Axis changes, capped repair and fallback sorting remain relevant
  risks for other movement mixtures.
- **Tree.** Fat bounds retain many moves and hierarchical traversal
  reduces unnecessary tight pair tests in ordinary sparse motion.
  For 1k long churn, seed 20261130 block 1 pass 1, it finished with
  19,700 retained and 4,792 escaped bounds updates, 7,212 rotations
  and 142,301 refits. At tick 64, 5,128 node visits produced 123 leaf
  proposals and 55 accepted pairs. Height rose from 10 to 12, and
  mean sibling overlap rose from 0.036 to 0.111. Tree visits, sweep
  projections and grid encounters measure different operations.
  Raw diagnostic records include capacity and free slots, tree
  fat-bound inflation, overlap and perimeter, grid cells and
  memberships, and sweep axis, switches, swaps, sorts and fallback.

## Production recommendation awaiting owner approval

Use a single dynamic AABB tree as the production starting point, with
spatial median bulk construction when an authored scene can stage
its initial collider set. Keep the brute-force implementation for
reference checking. The tree offers the strongest measured balance
for unknown workloads involving ordinary movement, mostly static
geometry with some motion, scale variance, or 10k lifecycle and
locally crowded output. It also completed all sampled large cases
within the same caps. Grid trades some of those benefits for simpler
spatial partitioning and lower startup and retained memory. Sweep's
small mixed-size and lane results are real strengths, but its
projected encounter limit on two general large scene families is a
more consequential constraint for an uncertain workload.

Bulk staging is a material condition of this recommendation. Starting
with an empty world uses the incremental insertion path, whose build
cost and resulting spatial quality are unresolved here. A scene that
streams many small changes may spend more time in insertion and bounds
maintenance, and may develop poorer spatial locality even with a
balanced height. The 64-tick churn and teleport traces show overlap
growth in a bounded experiment. They cannot establish a long-term
drift rate. Authoring pipelines that can supply a whole initial set
would gain access to the measured constructor, at the cost of an
explicit staging boundary and transient ordering memory.

The tree requires more lifecycle and invariant work than the sweep's
ordered arrays. It maintains parent links, free-list slots, rotations,
tight and fat bounds, and traversal scratch. That complexity needs
structural tests at production boundaries. Hierarchical pruning is
a natural basis for future point, ray and shape queries, while a
grid can be attractive for local queries within a suitable cell
scale. Query timings remain unknown. A single default limits
the number of index implementations and deterministic pair contracts
the engine must maintain.

The current contract canonicalizes each pair by full collider IDs
while leaving order across pairs unspecified. If deterministic
sequential impulse solving needs a common global pair order, make the
ordering part of the common timed task and measure its output-dependent
cost. The dense and fixed-cluster outcomes show why that might matter.
No solver outcome, sort cost, or alternate index has been measured here.

Evidence that could reverse the choice includes a representative
incrementally authored or streamed-world trace where tree startup,
regrowth or tails exceed the integration budget, a tighter measured
memory ceiling, or solver and query results that favor a simpler
candidate on the owner's target worlds. A bounded rebuild experiment
could compare drift recovery, latency spikes and transient memory
after long churn, with an owner-approved trigger and identical
correctness contract. A secondary hardware run can test portability
of the latency differences. A hybrid needs a separate, preregistered
study with observable dispatch rules, conversion costs and a meaningful
benefit over maintaining one index.

## Validation

Workspace formatting, locked offline all-feature and all-target
checking, strict Clippy, all-feature tests and doctests, default-feature
engine release tests and doctests, and the workspace release build
passed. The workspace report records 280 passed and 6 ignored. The
release engine report records 164 passed and 4 ignored. Standalone
optimized tests passed for broad phase (39), collision geometry (13)
and physics feasibility (12). Standalone broad-phase formatting and
strict Clippy passed for the executable and tests. Four cross-binary
regressions matched 120 snapshot and verified pair rows against the
preceding executable. The sealed binary, source set and every raw
log matched its hash, and the process timestamps matched sequential
manifest order. H001 verified 16,875 files, 3,864 directories and
459,296,312 bytes. Commands, results and protected scope checks are
archived under `evidence/009a2d/`.

## Reproduction and evidence

The durable desktop archive is `evidence/009a2d/`. Its manifest,
preregistered protocol, environment records, phase checkpoints, per-attempt
JSON and raw stdout/stderr form the source record. The CSVs produced by
`analyze.py` are derived evidence. `raw-sample-index.csv` links measured
rows to raw files and line numbers. The launch, phase and matched
summaries retain integer nanosecond inputs and full calculated precision.
`memory-summary.csv` uses bytes, and `coverage-summary.csv` counts
verified ticks and neighborhood comparisons. `attempt-ledger.csv`
includes the invocation and any ineligibility or exit reason.
`broadphase.exe` in the evidence archive retains the sealed binary
outside the Cargo build directory.

Continue an existing desktop archive with the sealed executable and source
tree. Use the first phase still outstanding, in order `primary`,
`supplemental`, `large`, then `holdout`. This command validates the
archive's hashes, compiler and environment before launching any work and
skips launch IDs with terminal records.

```powershell
New-Item -ItemType Directory -Force target/009a2d | Out-Null
# Restore the archived binary here if the disposable build directory is missing it.
if (!(Test-Path -LiteralPath target/009a2d/broadphase.exe)) {
    Copy-Item -LiteralPath evidence/009a2d/broadphase.exe -Destination target/009a2d/broadphase.exe
}
powershell -NoProfile -ExecutionPolicy Bypass -File investigations/physics-broadphase/evaluation/run.ps1 -Action run -Phase primary
python -B investigations/physics-broadphase/evaluation/analyze.py evidence/009a2d
```

For a separate desktop reproduction, create a fresh evidence directory,
copy `preregistered-protocol.md` from the archive, and build
`investigations/physics-broadphase/main.rs` with
`rustc --edition 2024 -C opt-level=3 -D warnings`. Pass the new binary
and archive with `-Executable` and `-Evidence`. Run `-Action freeze`
before the four ordered run phases. The new manifest and binary
identify the reproduction. `-ExecutionPolicy Bypass` applies to that
PowerShell process.

### Compact future laptop reproduction

Use its own evidence directory and record the laptop's affinity,
compiler, active power plan and Windows build. The following subset
retains the desktop's candidate parameters, trace lifetimes, process
repetitions and coverage for one exact and one sampled case. The
PowerShell process's scheduling is inherited. The laptop is a separate
environment, and this subset has no laptop results in the desktop archive.

```powershell
$exe = 'target/009a2d-laptop.exe'
$out = 'evidence/009a2d-laptop'
if (Test-Path -LiteralPath $out) { throw 'Choose a fresh evidence directory' }
New-Item -ItemType Directory -Path $out | Out-Null
New-Item -ItemType Directory -Force target | Out-Null
rustc --edition 2024 -C opt-level=3 -D warnings investigations/physics-broadphase/main.rs -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Standalone build failed' }
& {
    git rev-parse HEAD
    git status --short
    rustc -Vv
    Get-FileHash -LiteralPath $exe
    Get-ItemProperty -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion' |
        Select-Object CurrentBuild, UBR
    (Get-ItemProperty -LiteralPath 'HKLM:/HARDWARE/DESCRIPTION/System/CentralProcessor/0').ProcessorNameString
    'PowerShell affinity = 0x{0:X}' -f (Get-Process -Id $PID).ProcessorAffinity.ToInt64()
    powercfg /getactivescheme
} | Set-Content -Encoding utf8 "$out/environment.txt"

$cases = [ordered]@{
    exact = 'observe sparse-moving 1000 8 20261130 expanding 3'
    sampled = 'observe-sampled sparse-moving 100000 2 20261130 expanding 3'
}
$config = @{
    grid = '--candidate grid --cell 6 --large 64'
    sweep = '--candidate sweep --axis adaptive --repair 4'
    tree = '--candidate tree --tree-build spatial --margin 0.1 --relative 0.05'
}
foreach ($case in $cases.GetEnumerator()) {
    $parts = $case.Value.Split(' ')
    $fixture = $parts[1..5]
    if ($case.Key -eq 'exact') {
        & $exe preflight @fixture 2>&1 | Out-File "$out/exact-preflight.txt"
        if ($LASTEXITCODE -ne 0) { throw 'Exact oracle preflight failed' }
    }
    $order = @('grid', 'sweep', 'tree')
    for ($block = 0; $block -lt 3; $block++) {
        for ($offset = 0; $offset -lt 3; $offset++) {
            $name = $order[($block + $offset) % 3]
            $setting = $config[$name].Split(' ')
            if ($case.Key -eq 'exact' -and $block -eq 0) {
                & $exe verify @fixture 0 @setting 2>&1 | Out-File "$out/exact-initial-$name.txt"
                if ($LASTEXITCODE -ne 0) { throw 'Initial-state verification failed' }
            }
            $argsForRun = $parts + $setting
            if ($case.Key -eq 'sampled') { $argsForRun += '--samples','32','--audit-seed','77219' }
            $log = "$out/$($case.Key)-$($block + 1)-$name.txt"
            "$exe $($argsForRun -join ' ')" | Set-Content -Encoding utf8 $log
            & $exe @argsForRun 2>&1 | Out-File -Append $log
            $code = $LASTEXITCODE
            "Exit code $code" | Out-File -Append $log
            if ($code -ne 0) {
                if (Select-String -LiteralPath $log -Quiet -Pattern 'Limit\(|Deadline|Alloc') { continue }
                throw "Benchmark failed, see $log"
            }
        }
    }
}
powercfg /getactivescheme | Add-Content "$out/environment.txt"
```
