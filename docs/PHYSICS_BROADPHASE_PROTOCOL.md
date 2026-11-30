# Broad-phase research protocol

Assignment 009A.2A establishes the shared contract, deterministic traces,
exact brute-force oracle and reference measurements. Assignment 009A.2B
adds the grid, sweep and an integrity-checked runner. Assignment
009A.2C adds the dynamic tree and sampled observation. The protocol uses
the existing checked circle and oriented-box shapes.
Production filtering and algorithm selection remain open.
[Physics architecture](PHYSICS_ARCHITECTURE.md) ·
[Collision geometry](PHYSICS_GEOMETRY.md)

## What the broad phase compares

A collider's **proxy** holds the smallest information this experiment
needs to compare it with other colliders. It contains a collider ID,
the associated body ID, filter metadata and the current axis-aligned
bounding box (AABB). Geometric contact is work for the narrow phase.
Two overlapping AABBs can enclose shapes that miss each other.

```text
 checked shapes → current conservative AABBs → authoritative trace
                                                     │ same inputs
                                             ┌───────┴────────┐
                                             v                v
                                     candidate index    nested pair scan
                                             │                │
                                      final pair set     exact reference
                                             └───────┬────────┘
                                                verify pairs
```

The standalone Rust executable imports the 009A.1 `math.rs` and
`shapes.rs` modules by path. It uses the actual `Shape::aabb()` and
`Aabb::overlaps()`, including outward rounding and inclusive
comparison. The shape constructors enforce `f64` geometry, radius and
half-extents of `[1e-4, 1e4]` m, centers in `[-1e6, 1e6]` m per component,
and finite angles within ±TAU. Coordinates are Y-up with counterclockwise
radians. AABB boundaries are the represented values. Equal endpoints are
overlapping, with no numerical ambiguity band.

## Shared contract and lifecycle

`Candidate::configured(&[Proxy], settings)` creates a fresh candidate. Each owns
its own proxy storage, acceleration structures and scratch. A fresh
build also provides reset. A candidate may defer internal maintenance
until enumeration, as long as its result represents the post-change
state and its timing includes all deferred work. The runner calls
`apply(Change)` in recorded order and hands `enumerate` a cleared,
reusable final pair buffer. Indices, endpoint arrays, sparse cells and
temporary pairs are candidate implementation choices.

A proxy is checked by construction from a valid `Shape`. `Change::Bounds`
takes the precomputed `Aabb` value. The experiment's authoritative
state uses a slot vector and LIFO free list. A collider ID contains a
32-bit slot and 32-bit generation. The first generation is 1. Destruction
returns a reusable slot with the generation advanced. Overflow retires
the slot. Replacements get new collider IDs even when the logical body
is unchanged. Missing or stale changes are rejected by the authority.
Candidate inputs are the already-validated shared trace. Candidate
implementations must apply the full IDs when resolving live updates
and removals. They do not allocate new experimental IDs.

The body ID is a separate recipe-level identity. Several proxies can
share one body. The trace carries policy on each proxy, so a change of
body kind for a shared body would need to update the participating
proxies in one tick. The implemented kind-change recipe chooses only
single-collider bodies. The slot authority models proxy lifecycle
without a production body allocator.

Tick 0 is initial state. A tick has ordered groups of removals,
insertions, bounds changes and policy changes. Updates are applied
immediately to logical state. Pair enumeration observes the state
after all groups complete. The trace stores one initial collection,
the changes and small per-tick metadata. It does not store a full
proxy snapshot for every tick. Position, rotation and checked shape
construction happen before any timed candidate operation.

### Eligibility

First require distinct collider IDs and different body IDs. For
categories and masks, both
`a.category & b.mask != 0` and `b.category & a.mask != 0` must hold.
Then apply this body-type table. The sensor column means either
collider is a sensor, including two sensors.

| Body types | Both solid | Either sensor |
| --- | --- | --- |
| Static / static | Exclude | Exclude |
| Static / kinematic | Exclude | Include |
| Static / dynamic | Include | Include |
| Kinematic / kinematic | Exclude | Include |
| Kinematic / dynamic | Include | Include |
| Dynamic / dynamic | Include | Include |

The exception lets a moving kinematic proxy participate in sensor
queries even without a dynamic body. It leaves two static colliders
out. The table is an experimental policy and specifies neither
events nor effects.

## Exact reference and failure detection

The oracle visits every unordered live pair once through nested loops.
Order the pair by the full collider IDs. Emit it precisely when
`eligible(a, b) && a.bounds.overlaps(b.bounds)`. The diagnostic
counters partition all `n*(n-1)/2` examinations. Ineligible pairs
include all common policy rejections. Disjoint pairs passed policy
and failed the inclusive AABB check. Accepted pairs passed both.
The oracle emits directly into final output, so its raw count equals
accepted. It shares the eligibility and bounds values intentionally,
and uses no candidate traversal, pruning or deduplication.

A candidate may do additional spatial work and emit duplicate or
non-overlapping internal proposals. Report the raw emission count
before final candidate filtering and deduplication using the
candidate's documented emission boundary. Enumeration finishes with
an exact set of ascending pair keys and no duplicates. A candidate's
final output order across keys can vary.

The verifier reads the original final output to detect invalid and
stale IDs, noncanonical and self-pairs, ineligible or disjoint entries
and inconsistent raw and accepted counts. It sorts a canonical-key
copy outside timing while retaining duplicate entries, then
compares against the sorted oracle for omissions and extras. It reports
the count and a sample pair for each violation. A reversed key alone
can cover the same unordered pair and still fails the canonical
contract. Exact outputs and expected analytical counts are checked
by tests. Fault fixtures inject reversed, duplicate, missing, stale,
self, disjoint and policy-ineligible output.

State and pair digests use FNV-1a on fixed-width little-endian words.
State includes full IDs, body ID, filter metadata and the four AABB
values' `f64::to_bits()`. Pair digest uses the sorted canonical pairs.
Digests diagnose reproduction and do not replace exact comparison.
A failed verification reports the tick and original arguments.

## Workload recipes

Recipes use SplitMix64 and the upper 53 bits of each result for
uniform draws. Record family, initial count, ticks, seed and density
policy. New objects consume draws from the same deterministic stream.
The same executable and input produce the same trace. Recheck digests
across platforms because trigonometric implementations may round
rotated boxes differently.

For ordinary recipes the initial center square extends to
`±4*sqrt(N)` m on each axis under **expanding** policy, using at least
one for N. Its area grows with N, keeping expected center density
approximately constant. **Fixed** uses the N=1,000 square for all
counts. Shapes can extend outside that center square. Boundaries,
axis lanes and dense overlap have their own geometry and ignore the
density flag for placement. Count alone misses cluster crowding,
length of overlaps on a sweep axis, grid cells spanned by each box,
body policy, motion and the amount of inherent pair output.

Unless noted, circles and boxes alternate, radius or half-extents are
uniform in `[0.45, 0.85)` m, and initial box angles are uniform in
`[-3, 3)` rad. Body kind follows three static, two kinematic and
15 dynamic indices per 20. Every 97th index and its successor share
one body where applicable. Categories cycle through three bits.
Every 11th collider initially masks only its own category and every
17th is a sensor. Generated snapshot rows report actual static,
kinematic, dynamic and sensor counts, occupied AABB envelope and
min/mean/max of the larger AABB side.

| CLI family | Spatial shape and lifecycle |
| --- | --- |
| `sparse-still`, `sparse-moving` | Uniform center square. Stationary variant leaves all proxies unchanged. Moving variant uses incremental motion. |
| `clusters` | Eight local squares in a 4×2 arrangement with jitter half-width 7.5% of the ordinary square's half-width. Every 31st collider traverses toward an opposite cluster and back over the cycle. |
| `mixed` | One large circle per 64 proxies at radius 24–55 m. The following 15 indices use 1–3 m radii or half-extents. Other proxies use 0.12–0.35 m. |
| `static-heavy` | Uniform square with roughly 90% static, 5% kinematic and 5% dynamic. Only nonstatic proxies move. |
| `coherent` | Uniform square, slower translation and small rotation increments to preserve ordering. |
| `teleports` | Uniform initial square. At ticks congruent to 2 modulo 4, a deterministic seventh of indices relocates within the square. Others use incremental motion. |
| `churn-stable` | Remove and replace max(1, floor(N/32)) colliders per active tick, with a rotating start index. The population stays constant and generations advance. |
| `churn-pulse` | Remove the first max(1, floor(N/4)) recipe objects at ticks congruent to 2 modulo 8. Refill at ticks congruent to 5 modulo 8. Surviving objects keep their IDs. |
| `horizontal`, `vertical` | Stationary center lanes at 3 m spacing. All proxies overlap in projection on one axis and are disjoint on the other. |
| `boundaries` | Three independent circle pairs per row. Includes exactly equal represented bound endpoints on negative X, real touching across −32 m, and tiny dyadic circles beside the valid coordinate limit. Pairs have unique dynamic bodies and full masks. |
| `dense` | 0.2 m center square with ordinary sizes. Unique dynamic bodies and compatible masks make every pair overlap. Cap at 256, or 32,640 pairs. |

Moving families normally update all eligible moving poses on ticks
congruent to 1 modulo 4 and a rotating quarter on other active ticks.
Every eighth tick has no changes. Coherent translation uses
0.013 m step scale instead of the normal 0.06 m. Updated boxes rotate
0.008 rad. A designated subset flips sensor and mask bits on ticks
congruent to 3 modulo 4. Some independent single-collider bodies
also change kind in those ticks. The static-heavy recipe retains
its original body-type mix. Displacements, rotations, contractions
and expansions stay in the checked geometry contract.

## Candidate design and configuration

| Candidate | Allowed policy choices | Useful diagnostics |
| --- | --- | --- |
| Uniform grid or spatial hash | Cell size, sparse cell representation, multi-cell coverage, duplicate suppression, rebuild or incremental updates and a path for exceptionally large bounds. Include signed coordinates and correct boundary coverage. | Cell occupancy distribution, memberships, maximum cells per proxy and duplicate encounters. |
| Sweep and prune | Sorted minima or endpoints, rebuild or incremental order and explicit single-axis or multi-axis policy. Begin intervals before ending them at equal coordinates where endpoints are used. | Axis, endpoints, active intervals, ordering work and pair encounters. |
| Dynamic AABB tree | Node pooling, insertion heuristic, balancing and fat-bound margins with documented reinsertion. Verify final overlaps against current tight supplied bounds. | Node/leaf count, height, area metrics, visits and reinsertions. |

These are design options for the experiment. The published tree
interface and comparative descriptions provide examples of the
mechanisms and calculations. [Box2D dynamic tree](https://box2d.org/documentation/group__tree.html) ·
[Le Grand, GPU Gems 3 broad phase](https://developer.nvidia.com/gpugems/gpugems3/part-v-physics-simulation/chapter-32-broad-phase-collision-detection-cuda)

Keep development fixtures, shared correctness, pilot tuning, frozen
comparison and holdout reporting distinct. Development starts with
analytical scenes and the 100-proxy eight-tick suite at seed 12345.
Use 730201 for pilot sizing and candidate tuning. Record candidate
revision, permissible parameters, trial count, settings tried,
tuning rationale and sensitivity. Freeze configs before accessing
comparative measurements. Allow a workload-dependent rule only when
its inputs would exist in a production application and the selection
rule is frozen before evaluation. Use equal tuning opportunity and
compare sensible implementations.

The following is the proposed frozen comparison matrix for owner
approval before 009A.2D. It proposes fixed recipe choices and seed separation.
Determine common warm-up and repeat counts after sizing pilots, before
comparison. Each row uses seeds 20261130 and 416993, where resources
allow both.

| Slice | Family | Population | Ticks | Density |
| --- | --- | --- | --- | --- |
| Cold and still | Sparse still | 100, 1,000 | 8 | Expanding |
| Ordinary movement | Sparse moving | 1,000, 10,000 | 8 | Expanding |
| Local density | Clusters | 1,000, 10,000 | 8 | Fixed, with the 10k row only after output preflight |
| Wide sizes | Mixed | 1,000, 10,000 | 8 | Expanding |
| Large mostly static | Static heavy | 10,000, 100,000 | 8 | Expanding, 100k bounded pilot first |
| Ordering sensitivity | Coherent and teleports | 10,000 | 8 | Expanding |
| Lifecycle | Churn stable and churn pulse | 1,000, 10,000 | 8 | Expanding |
| Sweep extremes | Horizontal and vertical | 10,000 | 4 | Recipe-specific |
| Boundary correctness | Boundaries | 100 | 2 | Recipe-specific |
| Inherent output | Dense | 100, 250 | 8 | Recipe-specific |

Proposed holdouts use seed 9191829 on mixed/1k/fixed and seed 724151
on teleports/10k/expanding, plus the mirrored sweep axis at 100k
after its bounded trial. Run the holdouts with frozen implementations.
Record any omitted or budget-ineligible configuration and reason.
The 100k row is supplementary unless its achievable verification
coverage is reviewed.

## Timing, memory and execution

Produce a release binary with fixed compiler options and record its
hash, toolchain, host, CPU, logical cores, OS and scheduling policy.
The reference observations use a single untimed warm-up pass and
three measured passes per launch. Each pass starts with a fresh
index and empty output. Output allocation and growth are part of the
first pair stage that uses them. Later ticks reuse capacity within
that pass. Record cold build, each ordered change group, pair stage,
and complete tick. Empty change groups contribute a raw zero. The
complete tick includes all apply work, verification-independent
index maintenance, sorting, canonicalization, deduplication,
filtering, output reset and growth. The pair stage includes deferred
maintenance and emits complete final output before returning.

The clock is `Instant`. Read the input and result through
`std::hint::black_box` at the measurement boundary. Fixture creation,
shape trigonometry, oracle, verification, state replay, report
construction and memory sampling are outside candidate timings.
The reference checks its deadline per outer row, not per pair. Tick
timing includes grouping and phase clock overhead. Separate AABB
recomputation and narrow-phase timing may be added as diagnostics,
using their own clocks. No such timings are included here.

Raw rows preserve operations, counters, timings, memory estimates
and digests. Summaries include sample count, min, max, arithmetic
mean and the exact sample median (mean of two middle values for even
counts). Tail percentiles use nearest rank `ceil(p*N)`: p95 requires at
least 20 samples and p99 at least 100. Fewer samples report `n/a`.
Mixed-phase percentiles describe the sampled tick mix. Keep enough
samples or group fast observations into batches for timer resolution.
Future comparisons should use balanced or rotating candidate launch
order, common warm-up, multiple fresh processes and common stable
affinity where available. Record any affinity mask, power plan and
disruptions. Keep slow valid samples, failed attempts and skipped
conditions visible. Compare within matching build and scheduling
conditions. [ECS evaluation protocol](../experiments/ecs/PROTOCOL_V2.md)

Capacity estimates include live proxy storage, reserved proxy
storage, reserved index and scratch bytes, and live and reserved
output bytes. Report capacity retention at matched checkpoints
after contraction and regrowth. Shared authoritative registry and
trace capacity are separate, and stored exact oracle bytes are
reported separately. Estimates use capacity × element size where
observable. They exclude allocator metadata, alignment outside the
element layout, executable and stack use, unobservable collection
capacity, verification scratch and process peaks. Raw density is
raw emissions divided by possible unordered pairs and can exceed
one in a duplicate-heavy algorithm. Accepted density uses final
output as the numerator. A zero-pair universe reports zero.

| Implemented resource limit | Bound |
| --- | ---: |
| Live colliders and authoritative slots | 100,000 |
| Dense recipe live colliders | 256 |
| Ticks and stored trace operations | 120 ticks, 1,000,000 operations |
| Final pairs per tick and oracle pairs retained for observation | 262,144 per tick, 1,048,576 total retained |
| Analytical pair examinations across complete reference run | 600,000,000 including oracle, warm-up and measured passes |
| Optimized candidate raw encounters | 5,000,000 per tick, plus separate candidate index and maintenance limits |
| Sampled neighborhoods | 128 live identities per audited tick, 60,000,000 comparisons per run |
| Tree-specific limits | 199,999 node slots, 136 pending tasks, 20,000,000 node-pair visits per tick |
| Observation passes and samples | One warm-up, at most 12 measured passes, at most 1,440 raw timed rows |
| Wall-clock guard | 20 s, cooperative checks at trace ticks and each oracle outer row |

Count arithmetic divides before multiplying and uses checked
operations. Exceeding a limit emits an incomplete status and a
nonzero exit. Partial rows from an incomplete run are diagnostic.
No truncated pair set is accepted as correct. Output and trace limits
also bound raw evidence size for the reference. The recorded pilot
logs are small; apply a separate file-size cap in the future runner
when scheduling larger matrices or verbose candidate diagnostics.
The current loop guard does not preempt a blocked process.

## Verification coverage

Require full pair-set comparisons for analytical, small and moderate
runs. Run the same operation trace through the authority and every
candidate. Verify current proxy state and index structure outside the
timing at every checked boundary. Selected-tick reproduction enumerates
every ordinary tick through the requested tick, and runs exact oracle
comparison only where requested. Tick 0 is a separate initial check.
The work planner charges actual exhaustive reference scans, including
replayed reference boundaries and the independent oracle. It charges
optimized encounters and sampled neighborhoods separately. Verify each
final observation or fail the run. For very
large cases, first pass exact tests on reduced equivalent recipes
and large analytical distributions. Then audit lifecycle invariants,
audit exact neighborhoods of independently sampled live IDs or use
exact oracle snapshots at preselected affordable scales, and
record both state and output digests. Full 100k oracle snapshots cost
almost five billion comparisons each and exceed this protocol's
budget. An independent analytical expected set can cover a large
axis lane completely. Otherwise any large sampled result must label
the exact snapshots or companions used, coverage gaps and confidence
limits. The neighborhood auditor also checks every emitted pair for
validity, eligibility, represented overlap, canonical identity and
uniqueness. Size-only checks and matching hashes do not establish full
pair correctness. Before interpreting large timings, require
complete reduced companion verification, large lifecycle validation
and exact checks on the large output where an analytical oracle fits,
or an explicitly approved sampled scope.

## Reference observations

Release run on Windows 10.0.26300, Intel Core i9-12900KF, 24 logical
processors visible, rustc 1.100.1 / LLVM 23.1.5,
`x86_64-pc-windows-msvc`, Rust 2024, `-C opt-level=3` and `-D warnings`.
Sequential processes inherited the session scheduling. The PowerShell
parent mask was `0xFFFFFF`; child affinity was not pinned or measured.
The pilot seed was 730201. Three measured passes per launch gave
204 timed ticks. Exact output was checked outside every timed tick.
The table shows actual elapsed values and counts. Examinations and
operations are totals per pass. Operations are ordered remove,
insert, bounds and policy. Times are milliseconds.

| Recipe / population / ticks | Examined | Operations | Pairs/tick | Median tick [min, max] | Run wall |
| --- | ---: | --- | ---: | ---: | ---: |
| Sparse still / 100 / 8 | 39,600 | 0 / 0 / 0 / 0 | 4 | 0.00810 [0.00800, 0.01500] | 0.792 |
| Clusters / 1,000 / 8 | 3,996,000 | 0 / 0 / 3,374 / 54 | 1,079–1,561 | 0.79855 [0.73960, 1.43150] | 39.782 |
| Mixed fixed / 1,000 / 4 | 1,998,000 | 0 / 0 / 1,750 / 27 | 1,412–1,430 | 0.78995 [0.74880, 0.97380] | 20.600 |
| Coherent / 1,000 / 8 | 3,996,000 | 0 / 0 / 3,250 / 54 | 49–52 | 0.74270 [0.71630, 0.78000] | 33.272 |
| Coherent fresh repeat / 1,000 / 8 | 3,996,000 | 0 / 0 / 3,250 / 54 | 49–52 | 0.76375 [0.72120, 0.82840] | 34.545 |
| Teleports / 1,000 / 8 | 3,996,000 | 0 / 0 / 3,466 / 54 | 44–54 | 0.75435 [0.72080, 1.04520] | 35.224 |
| Churn pulse / 1,000 / 8 | 3,340,125 | 250 / 250 / 3,062 / 47 | 26–54 | 0.75245 [0.42890, 1.26200] | 31.108 |
| Horizontal / 1,000 / 4 | 1,998,000 | 0 / 0 / 0 / 0 | 0 | 0.72450 [0.70080, 0.80770] | 17.055 |
| Boundaries / 100 / 2 | 9,900 | 0 / 0 / 0 / 0 | 50 | 0.00895 [0.00880, 0.00920] | 0.298 |
| Dense / 250 / 8 | 249,000 | 0 / 0 / 0 / 0 | 31,125 | 0.08285 [0.08150, 0.20850] | 111.833 |
| Static-heavy / 10,000 / 1 | 49,995,000 | 0 / 0 / 1,000 / 0 | 66 | 80.57010 [80.19120, 82.98880] | 423.558 |
| Sparse moving / 10,000 / 1 | 49,995,000 | 0 / 0 / 10,000 / 0 | 562 | 74.61280 [74.10170, 81.68980] | 392.032 |

The dense fixture used 14,000 bytes of live proxy slots and 498,000
bytes of live pair output, with pair capacity reaching 524,288 bytes.
The horizontal fixture used 56,000 bytes of proxies and no pair
allocation. Churn fell from 1,000 to 750 live proxies. At contraction
live proxy data dropped to 42,000 bytes while 56,000 bytes remained
reserved; output capacity in pass one stayed at 1,024 bytes. The
coherent launch and its fresh repeat had the same pair counts and
about 2.8% difference between tick medians. Neither is a candidate
ranking. Workload shape changed the amount of accepted output by
orders of magnitude without requiring more colliders. In the 10k
runs the nested scan dominated tick time. Differences between them
can reflect filtering, memory access and system variability.

Only two 10k timing recipes were run to bound exhaustive work.
The 100k state-only replay applied 100,000 bounds operations and
finished in about 37.8 ms without enumerating pairs. The 100k exact
request was refused by budget preflight. All other recipe variants
received full small-scale automated verification, including vertical
and steady churn. Raw timing samples, counts, build times, memory,
metadata, reproduction commands and the frozen pilot matrix are under
`evidence/009a2a/`. [Local evidence policy](EVIDENCE.md)

## Reproduction

Run from the workspace root in PowerShell. The 009A.2A observations
above use the historical reference binary. Use a fresh output
directory when reproducing with the current runner.

```powershell
New-Item -ItemType Directory -Force target/009a2c | Out-Null
$entry = 'investigations/physics-broadphase/main.rs'
rustfmt --edition 2024 --check $entry
rustc --edition 2024 -C opt-level=3 -D warnings --test $entry -o target/009a2c/broadphase-tests.exe
rustc --edition 2024 -C opt-level=3 -D warnings $entry -o target/009a2c/broadphase.exe
clippy-driver --edition 2024 --emit=metadata -D warnings --test $entry -o target/009a2c/broadphase-tests.rmeta
clippy-driver --edition 2024 --emit=metadata -D warnings $entry -o target/009a2c/broadphase.rmeta
& target/009a2c/broadphase-tests.exe
& target/009a2c/broadphase.exe --help
& target/009a2c/broadphase.exe verify boundaries 100 2 730201 expanding 0
& target/009a2c/broadphase.exe observe churn-pulse 1000 8 730201 expanding 3
& target/009a2c/broadphase.exe inspect coherent 100000 1 730201 expanding
```

Invoke without arguments for a small exact smoke. To reproduce a
failure, use the logged family, population, total trace ticks, seed
and density. Add the failing tick as the final control argument to
`verify`. Control zero inspects the initial pair set. The program
replays through the selected tick. Append the logged candidate flags
for a grid, sweep or tree reproduction. The default candidate remains
reference. Measurement logs use tagged comma-separated rows. Read
each tag's accompanying `*_columns` row for field order. The 009A.2B
chapter lists supplemental recipes, audit flags, index limits and
observed configuration sensitivity. `observe-sampled` audits first
and last normal boundaries and checks soundness and integrity
throughout. Its comparison budget includes every warm-up and
timed pass. Exact observation remains available. Because the tree
builds eagerly and other candidates defer their indices, measure
constructor, first complete tick and their matched sum. [Candidate details](PHYSICS_BROADPHASE_CANDIDATES.md)

## Requirements for the next assignments

- **009A.2A** established the contract, reference and workload seeds.
- **009A.2B** implemented and piloted the isolated grid and sweep.
- **009A.2C** implemented and piloted the isolated dynamic AABB tree
  and verified its structure, fat bounds, complete traversal and
  lifecycle. Shared sampled observations and startup reporting are
  available to the optimized candidates.
- **009A.2D.0** measured an opt-in spatial tree build against the
  009A.2C default at identical fat padding. The recommendation
  awaits owner approval. Freeze the explicit build flag with the
  other candidate settings. [Spatial build evidence](PHYSICS_TREE_SPATIAL_QUALITY.md)
- **009A.2D** uses the owner-reviewed frozen matrix and configurations.
  Preflight resources and correctness for every interpreted case.
  Preserve raw attempts and actual coverage. Evaluate exactness
  first, then steady throughput, tails and worst cases, build,
  lifecycle, static-heavy behavior, density and size sensitivity,
  memory retention, setup robustness, implementation complexity
  and future spatial queries. Keep weights and any production verdict
  subject to separate approval. A single default, workload-selectable
  configuration or a hybrid needs evidence from the actual trade-offs.

Narrow-phase follow-ups remain separate. Preserve `UnusableManifold`
as an error and count it explicitly in any optional audit. Verify
deepest support representation before using depth in solver research.
Use longer evolving feature traces before judging warm-start
stability. Record axis ordering and input distribution when interpreting
narrow-phase early rejection. No such processing enters this comparison.
