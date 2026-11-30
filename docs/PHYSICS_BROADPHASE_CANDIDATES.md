# Broad-phase grid, sweep and tree candidates

Assignment 009A.2B implemented the isolated grid and sweep candidates.
009A.2C adds the dynamic tree and shared sampled observation.
The 009A.1 bounds and the 009A.2A exhaustive oracle define correctness.
Production algorithm selection remains open.
[Shared broad-phase protocol](PHYSICS_BROADPHASE_PROTOCOL.md) ·
[009A.2D.0 spatial construction investigation](PHYSICS_TREE_SPATIAL_QUALITY.md)

## Common lifecycle and runner

From the workspace root in PowerShell:

```powershell
New-Item -ItemType Directory -Force target/009a2c | Out-Null
$entry = 'investigations/physics-broadphase/main.rs'
rustc --edition 2024 -C opt-level=3 -D warnings $entry -o target/009a2c/broadphase.exe
$exe = 'target/009a2c/broadphase.exe'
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

## Dynamic AABB tree

009A.2C implements an eager, incrementally maintained hierarchy.
It keeps a checked current tight AABB in each live proxy and
separate internal bounds for traversal. The 009A.1 geometry, the
shared eligibility predicate and the exhaustive oracle retain their
previous implementations. [Box2D dynamic tree reference](https://box2d.org/documentation/group__tree.html)

### Node storage and identities

The tree uses a bounded `Vec<Node>`. A node has a two-corner
`Bounds`, a parent index, a height and a tagged `Kind`. A leaf
stores the dense proxy index. A branch has two child indices.
A free record stores its next free index in the same slot.
Indices are u32 with a reserved invalid value. Node indices are
private pool positions. The collider ID retains its authoritative
slot and generation and is resolved before a change can mutate
the hierarchy. The existing dense store handles generation
checks. A separate slot-to-leaf vector finds the node. Removal
revises the dense index in the leaf of a swap-moved proxy.

```text
                 root = union(left, right)
                       /               \
             branch = union(A,B)      leaf C
                  /       \             fat C contains tight C
                leaf A   leaf B
                   \___ each leaf references one live proxy
```

The MSVC pilot measured a 56-byte node, a 56-byte proxy and a
16-byte output pair. Tree bounds occupy 32 bytes, each tree
lookup entry uses a 4-byte index, the shared dense lookup uses
8-byte entries on this target, and a traversal task uses two
u32 indices (8 bytes). Node counts obey `2N - 1` for N > 0.
Removing a leaf and its parent makes both reusable. Free slots
retain initialized records until reused. They are measured
separately from live nodes and unused reserve capacity.
Parent and child links are indices, so allocation or rotation
retains no Rust references into the vector.

### Insertion, balancing and removal

Starting at the root, greedily descend to one leaf sibling.
A branch child costs the increase in its perimeter after a union
with the incoming bounds. A leaf costs the full union perimeter,
accounting for the parent the insertion would add. Expansion of
the current common ancestor is shared by both choices. Prefer
the lower cost, then smaller height and smaller node index.
Descending to a leaf bounds the insertion to one path and keeps
the change in subtree height suitable for height balancing.
The heuristic makes local choices and can place spatially distant
objects together, especially when one large bound contains many
candidates.

```text
insert F beside S                   promote the right child P
      parent        parent                Q              P
         |             |                 / \            / \
         S       new parent             A   P    ->    Q   C
                    /   \                  / \        / \
                   S     F                B   C      A   B
```

On ascent each branch recomputes the exact child union and
`1 + max(child heights)`. If the difference in child heights
exceeds one, promote the taller child. If its inner subtree is
taller than its outer subtree, rotate that child first so the second
rotation can restore the height bound. The mirrored cases use the
same updates. The root link or the old parent's child link is
replaced before reconnecting the pivot, inner subtree and old
root. Refit the old root then the pivot. Unlike spatial quality,
height balance has a strict invariant of one between siblings.
The minimum number of leaves at height h follows 1, 2, then the
sum of the two preceding minima, giving a maximum height of
23 with 100,000 leaves. The explicit 32-level path guard leaves
room above the supported size bound and reports an error on
overrun.

To remove a leaf, reconnect its sibling to the grandparent or
make that sibling the root. Release the old parent, fix bounds
and balance upward, and release the removed leaf. Removing the
sole leaf clears the root. A geometric reinsertion detaches
the same leaf and reuses the released parent slot when needed.
There is no per-tick rebuild or persistent pair cache.

### Fat bounds and incremental updates

Set absolute expansion with `--margin` (0 to 32 m) and relative
expansion with `--relative` (0 to 1). For each axis compute
`padding = absolute + relative * tight_side_length`. Positive
padding is applied on both sides, stepping the resulting lower
coordinate downward and upper coordinate upward by one
representable value. Zero padding copies the tight corners
exactly. Both settings and results are checked. With the existing
shape limits, the largest tight half-span is about 14,143 m
and the largest permitted padding is under 28,318 m. This fits
within the checked ±1,100,000 m internal range even for a center
at the geometry limit.

```text
retained fat box
+-----------------------+
| tight before -> after |   contained movement keeps the leaf
+-----------------------+

+-----------+     +------------+
| old fat   |     | escaped    |    detach the existing leaf,
+-----------+     | tight      |    expand at its new pose,
                  +------------+    place under a new parent
```

A changed tight box that still fits normally updates only its
proxy. If either retained fat side exceeds four times the
currently requested nominal expanded side, reinsert to shrink it.
This check limits retention after a large size reduction.
Escaped tight bounds always get a fresh expansion. Teleports use
only current geometry; displacement never inflates the next box.
Identical bounds and policy changes need no geometric work.
All geometric maintenance occurs during ordered `apply` operations
and is charged to the corresponding timing group.

### Complete traversal and integrity

The explicit stack begins with (root, root). A branch paired
with itself yields (left, left), (left, right) and (right, right).
A leaf paired with itself is ignored. Two distinct subtrees are
pruned if their fat volumes are disjoint. Otherwise split the
taller subtree (the first on a height tie), pairing each child
with the unchanged subtree. At two leaves, run exact shared
eligibility and tight overlap before emitting the canonical ID pair.

```text
                       (root,root)
      within L             cross L/R             within R
       (L,L)                 (L,R)                   (R,R)
                           /       \
                  product A/R       product B/R
                  prune disjoint    descend or filter leaves
```

The self case partitions all unordered pairs into the two
within-child sets and the cross set. Each later split partitions
a cross product into disjoint subsets. Every tight overlap also
overlaps the two fat leaf bounds and every ancestor combination
on its route. This proves completeness and uniqueness for an
intact index. No final sorting is required by the experiment.
Canonical identities alone do not determine the iteration order
for a future sequential impulse solver. If ordered output is
evaluated, sort all three candidates' final output by full IDs
inside the common timing and retain separate unordered results.

The independent validator checks candidate proxy metadata against
authority. It walks the tree and free chain, ensuring each node
belongs to exactly one, that links agree in both directions,
and that node counts balance. Each live leaf maps back to its
full collider ID and contains the current tight AABB. Branches
require two distinct children, exact unions, derived heights
and the local height bound. Leaf heights are zero, so the
validated acyclic tree makes the local height checks recursive
in meaning. Fault injections include isolated-leaf omission,
bad links or lookup, duplicate children, bad union or height,
changed metadata, undersized fat bounds and a free-list cycle.

### Work limits and diagnostics

| Tree restriction | Limit |
| --- | ---: |
| Live colliders and lookup slots | 100,000 |
| Node pool slots | 199,999 |
| Sibling descent and repair depth guard | 32-level supported height |
| Bounded pending stack | 136 node pairs |
| Node-pair visits | 20,000,000 per tick |
| Raw fat-overlapping leaf proposals | 5,000,000 per tick |
| Final tight pairs | 262,144 per tick |

Each cross-product descent decreases the sum of heights. A
self split adds at most two pending siblings, giving a
conservative stack bound below four times the height plus eight.
The 20 s cooperative deadline is checked during traversal and
outside construction. Eager construction is bounded by the node
cap and per-operation depth limits. Work, output and allocation
errors end the run with an incomplete result. Untimed validators
use separate temporary storage. Raw tree encounters count
fat-overlapping leaf proposals, while node visits include self
tasks, branch work and pruning. Neither raw count is equivalent
to grid cell encounters or sweep projected intervals.

Tree snapshots expose live leaf/internal counts, height, node
size, initialized/free/reserved slots and lookup capacities.
Traversal visits, prunes, leaf proposals, rejects, accepted pairs
and stack peak describe one tick. Insertions, removals, retained
updates, escaped and shrinking reinsertions, rotations, refits and
sibling selection visits accumulate per pass, including eager
construction. Perimeter ratio (sum of all live node perimeters
divided by root perimeter), mean/max leaf fat-to-tight perimeter
and max balance difference are calculated **outside** timing.
They are absent on an empty tree. The ratios describe hierarchy
quality, not runtime complexity guarantees.

Live memory is separate from retained capacity. The tree index
accounts for live nodes, allocated node records including free
slots, both lookup arrays, and reserved capacity. The stack
has 1,088 reserved bytes on the pilot target and its measured peak
entries are reported separately. Pair output, authoritative
traces, verification allocations and OS/allocator overhead are
separate from tree-owned storage.

### Correctness and sampled observation

All 37 standalone tests passed. The tree exact suite covers
18 workloads, two existing development seed/density combinations,
three expansion settings, 16 normal ticks and independent initial
checks. Four additional 96-tick traces exercise coherent and
static-preserving movement, teleports and churn. The rotation
fixtures explicitly exercise both single and both double cases at
and below the root. Seven adversarial insertion orders with 4,096
leaves reached these bounds:

| Order | Height | Rotations from empty | Perimeter ratio |
| --- | ---: | ---: | ---: |
| Ascending X | 12 | 4,083 | 12.734 |
| Ascending Y | 12 | 4,083 | 12.734 |
| Reverse | 12 | 4,083 | 12.734 |
| Permuted | 14 | 1,732 | 14.573 |
| Identical | 16 | 3,532 | 8,191.000 |
| Clustered | 15 | 3,194 | 271.843 |
| Unequal sizes | 15 | 2,755 | 44.822 |

The population height limit is 16. The identical-bounds ratio
illustrates that strict height balance can coexist with poor pruning.
The removal test emptied all 8,191 allocated nodes, then regrew
without adding a new slot. Analytical tests verified tight contact
beginning and ending within unchanged fat bounds, equal endpoint
touches and immediately adjacent gaps, static edits, large-to-small
shrink, small-to-large expansion, rotations, policy changes and
stale IDs. Injected lower budgets tested separate traversal, raw and
stack failures; the real output cap also returned an incomplete result.

| Development audit | Tick | Sampled IDs | Comparisons | Covered pairs | Sound final pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Realistic 25k | 4 | 96 | 2,399,904 | 17 | 1,469 |
| Horizontal 100k | 1 | 32 | 3,199,968 | 0 | 0 |
| Sparse moving 100k | 2 | 96 | 9,599,904 | 13 | 5,859 |
| Mixed 25k | 4 | 96 | 2,399,904 | 1,013 | 33,967 |

The 25k realistic and 100k horizontal results match the 009A.2B
pair digests. These were independent neighborhood audits, not
exhaustive completeness checks. Full 100k exact verification and
an oversized repeated sampled audit correctly failed preflight.

The shared `observe-sampled` mode also times large cases for
grid, sweep and tree. It checks soundness and index integrity
on every tick, and exhaustively checks sampled neighborhoods
on the first and last normal tick of each pass. Every audit uses
predetermined indices and deterministic, independently selected
IDs. The work planner bills each sampled comparison including
warm-up. At other ticks pair completeness is not audited.
The exact `observe` mode remains unchanged in coverage.

```powershell
$exe = 'target/009a2c/broadphase.exe'
& $exe verify boundaries 100 2 12345 expanding 0 --candidate tree --margin 0.1 --relative 0.05
& $exe sample mixed 25000 4 77123 expanding 4 --candidate tree --margin 0.1 --relative 0.05 --samples 96 --audit-seed 77219
& $exe observe-sampled realistic 25000 4 730201 expanding 3 --candidate tree --margin 0.1 --relative 0.05 --samples 48 --audit-seed 77219
```

### Tuning and representative observations

The 56 fresh pilot launches used seed 730201, one warm-up and
three measured passes, fixed optimized rustc 1.100.1 MSVC
(edition 2024 and `-C opt-level=3`), Windows 10.0.26300 and
Intel Core i9-12900KF. They ran sequentially with inherited
scheduling. The parent mask was 0xFFFFFF and no affinity or
power plan was overridden. The campaign has 2,646 exactly
verified timed ticks and 42 timed ticks under sampled
coverage. Full phase rows, counters, IDs, binaries' recorded
hash, capacity and deterministic plan files are in
`evidence/009a2c/`. Timed work excludes fixture construction,
independent verification and quality reporting.

| Fat setting (meters + relative side fraction) | Coherent 1k | Mixed 1k | Teleports 1k | Vertical 1k |
| --- | ---: | ---: | ---: | ---: |
| 0 + 0 | 178.20 | 272.85 | 203.45 | 7.00 |
| 0.025 + 0 | 160.30 | 286.25 | 238.90 | 6.85 |
| 0.10 + 0.05 | 104.40 | 273.60 | 148.45 | 6.50 |
| 0.30 + 0.10 | 115.75 | 230.70 | 135.15 | 6.50 |
| 0 + 0.12 | 117.15 | 277.10 | 145.95 | 7.10 |

Times are median complete ticks in µs. Zero padding still retained
38 coherent updates within unchanged envelopes, but 3,212 escaped.
Combined and wide retained all 3,250 coherent bounds operations
that changed. Wide retained more updates in mixed and teleports.
Packing geometry also changes insertion choices, so wider expansion
can change visits in either direction.

| Combined tree case | Samples | Build median µs | Build + first median µs | Tick median µs | Final pairs/tick |
| --- | ---: | ---: | ---: | ---: | ---: |
| Sparse still 1k | 24 | 237.00 | 370.60 | 103.70 | 52 |
| Sparse moving 10k | 12 | 2,933.00 | 5,926.50 | 2,638.80 | 545–562 |
| Coherent 1k | 24 | 232.80 | 354.90 | 105.60 | 49–52 |
| Mixed 1k | 24 | 234.40 | 509.40 | 261.45 | 1,357–1,430 |
| Clusters 1k | 24 | 238.00 | 425.40 | 173.85 | 1,079–1,561 |
| Static-heavy 10k | 6 | 2,811.20 | 5,444.40 | 2,549.55 | 66 |
| Teleports 1k | 24 | 227.90 | 359.10 | 153.25 | 44–54 |
| Churn stable 1k | 24 | 238.30 | 381.80 | 140.70 | 47–53 |
| Horizontal 1k | 24 | 147.90 | 156.90 | 9.70 | 0 |
| Vertical 1k | 24 | 143.10 | 151.20 | 6.85 | 0 |
| Dense 250 | 24 | 44.60 | 539.10 | 383.65 | 31,125 |
| Extremes 192 | 24 | 41.20 | 68.00 | 14.05 | 63 |
| Crowded 512 | 24 | 107.80 | 294.30 | 147.30 | 6,582 |
| Realistic 1k / 64 | 192 | 229.00 | 348.40 | 115.65 | 41–52 |
| Long churn 1k / 64 | 192 | 246.10 | 379.50 | 156.90 | 19–57 |
| Axis transition 512 / 64 | 192 | 82.70 | 86.60 | 10.85 | 0–127 |
| Teleports 1k / 64 | 192 | 242.70 | 397.40 | 161.20 | 34–69 |

Startup combines each pass's constructor and first complete tick
before aggregation. The tree constructs eagerly while grid and
sweep allocate and build their indices on first enumeration.
Use matched startup cost alongside the component timings.
Fresh selected exact context used the owner-accepted grid
6 m/64 and adaptive/4 settings:

| Scenario | Grid tick / startup µs | Sweep tick / startup µs | Tree tick / startup µs |
| --- | ---: | ---: | ---: |
| Sparse moving 10k | 781.85 / 947.40 | 1,371.25 / 1,712.90 | 2,638.80 / 5,926.50 |
| Crowded 512 | 74.35 / 161.20 | 157.75 / 221.50 | 147.30 / 294.30 |
| Long churn 1k | 67.70 / 106.70 | 48.60 / 89.90 | 156.90 / 379.50 |

At 25k realistic, sampled observations on matching input gave
grid/sweep/tree median ticks of 2.105/5.643/9.912 ms. At each
audited boundary, all three agreed on 48 selected IDs, pair
digest and sampled completeness. At the 100k sparse-moving
pilot, the tree had height 20 and used 199,999 live nodes.
It visited 6,643,558 node pairs at each of the two ticks and
reported 5,928–5,939 pairs. Median build, tick and combined
startup were 39.553, 59.085 and 99.700 ms. Thirty-two IDs per
audited boundary required 3,199,968 comparisons and covered
four and three pairs. These are sampled pilot observations
under inherited scheduling, not a controlled ranking.

| Confirmation case | Combined median µs | Wide median µs |
| --- | ---: | ---: |
| Sparse moving 10k | 2,672.40 | 2,711.80 |
| Static-heavy 10k | 2,628.00 | 2,740.90 |
| Extremes 192 | 18.75 | 16.85 |
| Realistic / 64 | 115.65 | 113.25 |
| Long churn / 64 | 156.90 | 142.35 |
| Teleports / 64 | 161.20 | 152.95 |

Propose **0.10 m + 5% per axis** as the initial tree setting
for the later comparison. It limited visits at 10k where both
settings retained all changes, and performed well in short
coherence tests. Keep **0.30 m + 10%** for sensitivity. Wider
padding reduced 64-tick churn escapes from 4,840 to 1,692 and
post-build rotations from 8,683 to 4,533, at a mean final fat
ratio of 1.624 versus 1.241. Its higher p99 on some longer
runs illustrates variance. These capacities and timings do
not establish a production tuning policy.

### Behavior over longer traces

At combined long-churn contraction, pool live node bytes fell
from 111,944 to 83,944. The 28,000-byte difference remained as
500 initialized free nodes and was reused after regrowth.
Unused node capacity was 2,744 bytes throughout those
checkpoints. The index retained 126,976 bytes. Proxy
payload fell from 56,000 to 42,000 bytes with 57,344 bytes still
reserved. Reuse avoids reallocating on cyclic growth, at the
cost of preserving the prior high-water reservation.

In long teleports, the combined tree stayed at height 12
while the pass-one perimeter ratio rose from 116.543 to
133.806. The first quiet update had 16,064 visits, the
first teleport burst 18,016, and the final idle boundary
21,772. This is quality drift even with height balance.
No rebuild was triggered. In long churn, unchanged/partial/
full/structural medians were 151.7/142.9/202.4/215.15 µs.
The 192-sample p95/p99 were 305.4/429.1 µs. Distinct phase
groups and per-tick changes remain in the evidence. There
are no p95 values below 20 samples or p99 below 100.

The tree can later prune AABB or point queries against subtrees,
clip ray intervals against bounds, and widen coarse tests for a
shape cast. Fat bounds still require tight checks or shape tests.
A grid can exploit locality for compact queries and regular
cells, and sweep can exploit its sorted axis for interval searches.
These are architectural possibilities. No query performance
was measured and no production query APIs were implemented.

## Proposed 009A.2D comparison

The owner approved grid 6 m / 64 memberships and sweep adaptive / 4
for comparison. The proposed third setting is tree spatial build
with 0.10 m / 0.05 relative padding, pending owner review. The tree
CLI retains baseline by default. The grid and sweep each received five primary tuning
settings on coherent, mixed, teleports and vertical in 009A.2B.
The tree received five settings on the same four workloads in
009A.2C. Each received bounded confirmation work. Freeze candidate
source hashes and settings before the final trials. Retain grid 3 m,
sweep adaptive / 1 and tree 0.30 m / 0.10 for separately labeled
sensitivity if the owner approves it in advance. Cell crowding
and large fallback, wrong-axis encounters, and loose or drifting
tree bounds are distinct risks and deserve distinct diagnostics.

Use the existing proposed matrix and the same two proposed final
seeds, 20261130 and 416993, after review. Use 100 for analytical
boundaries and small cold cost, 1k for regular and churn,
10k for selected expanding sparse, static-heavy and fixed-density
stress, and 100k only as an explicitly bounded supplementary tier.
Density-insensitive lane and dense fixtures retain their documented
placement. Retain the provisional independent holdouts mixed 1k
fixed (seed 9191829), teleports 10k expanding (724151), and the
mirrored 100k lane. Use the same trace and counts for every
candidate. Preflight output, oracle, per-candidate work and memory.
Use the already documented smaller dense limits and report all
larger cases that exit incomplete. [Evaluation matrix](PHYSICS_BROADPHASE_PROTOCOL.md#candidate-design-and-configuration)

Use full exact and integrity coverage where the budgets permit.
For large timed cases require exact smaller companions, an
independent lane check where applicable, and the same predetermined
first/last sampled neighborhoods at the same seed and population.
Capture completeness scope separately from soundness, and never
treat an incomplete run or an unsampled neighborhood as exact.

Use matched cold constructor, first complete tick and their
per-pass sum, changed and unchanged ticks, and phase-separated
lifecycle costs. Propose one complete warm-up trace and three
timed traces per fresh process, three fresh repetitions per case,
and cyclic candidate launch order across repeats. For long traces,
report per-workload and per-phase latencies with sample counts,
min/max/mean/median and the existing tail minimum counts. Choose
one shared verified CPU affinity mask and record power plan and
background-load conditions where available. If pinning is
unavailable, keep inherited runs separate and record the condition.
Retain every attempt, including clock, memory and incomplete exits.
For fast cases whose results fall near clock resolution, report
that limitation or freeze a common batching experiment first.

Keep unordered output as the primary contract. A separate common
globally ordered run could sort every result by full IDs inside the
timed candidate boundary. Use the same sort for every candidate.
Show live and reserved capacity at build, first tick, sustained
movement, contraction and growth. Compare startup, sustained
throughput, tails, robustness to sizes and density, retained memory,
model complexity and future queries. Keep budget outcomes visible
as incomplete rather than latencies. No aggregate weights,
production ranking or final execution is approved by this handoff.
