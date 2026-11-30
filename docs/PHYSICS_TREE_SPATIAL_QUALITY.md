# Dynamic tree spatial-quality investigation

Assignment 009A.2D.0 compared the committed 009A.2C tree with one
opt-in change to its initial construction. The spatial build met the
predeclared thresholds on both 10,000-collider workloads. Recommend
explicit `--tree-build spatial --margin 0.1 --relative 0.05` for the
controlled comparison, pending owner approval. The CLI default remains
`baseline`. [Candidate design](PHYSICS_BROADPHASE_CANDIDATES.md)

## Starting state and diagnosis

The work started on clean `main` at
`da1ca760f7b092bc490f47bafc6213357d692122`, aligned with
`origin/main`. This is the committed 009A.2C implementation. Its
`tree.rs` SHA-256 was
`C90CD29FD3A4CA13B65428800854FA81BF9495B4A4DEFCE60F59045F8D9AE77F`.
Full source and old binary hashes are in
`evidence/009a2d0/starting-state.txt`. Both builds use 0.10 m plus
5% of each represented tight side, added on both ends.

The original greedy insertion descends to one leaf sibling. It
compares a branch's union enlargement with a leaf's full new-parent
perimeter. Each choice prices its immediate destination and can
miss good groupings farther down the tree. Insertion in supplied
order influences the early hierarchy and subsequent choices.
Height-driven rotations guarantee the structural bound but can
move subtrees across a region even when an alternative grouping
would prune better. The starting implementation and measurements
establish that bounded height can coexist with large internal volumes.
They do not independently measure the cost of each individual
rotation or greedy decision. [Catto on incremental sibling selection](https://box2d.org/posts/2025/03/dynamic-tree-improvements/)

The 009A.2C confirmations at 10k visited 345,162 node pairs in
both sparse moving and static-heavy scenes at the combined margin.
Both scenes had zero escaped updates. The wider margin increased
visits to 351,218, so fat inflation contributed some traversal
cost. The earlier long teleport trace kept height 12 while perimeter
ratio rose from 116.543 to 133.806 and visits rose from 16,064 to
21,772. Teleports reinsert escaped leaves using the same greedy
choices, and churn also removes and inserts subtrees. The measured
drift motivated a sustained check even though the principal initial
shape could be studied without reinsertion.

## Hypothesis and implementation

The preregistration selected one hypothesis. Grouping nearby fat-box
centers when constructing the initial hierarchy should reduce
internal cross-subtree work. The implementation keeps the supplied
dense proxy order and allocates one leaf per full collider ID as
before. A temporary array of leaf indices is split into count halves.
At each split it uses the axis with widest center spread, with X
winning a tie. It partitions at the median with the center coordinate
as primary key and full collider ID as the total tie-breaker. The
median is in the right half. Exact union, height and parent links are
filled bottom-up.

```text
mixed input by collider ID      split on widest center spread
 A   F   B   E   C   D                      root
                                       /          \
                                   A B C          D E F
                              equal-sized groups, close centers
```

Each split halves the element count, giving child heights that
differ by at most one and at most 18 recursive frames at the
100k supported limit. Linear selection and axis scans per level
give O(n log n) build work. All work and the sole order-vector
allocation fall inside the constructor timer. The order vector
requests 40,000 bytes at 10k and is released before the first tick.
Both builds use the same retained node and lookup formats.
[Rust slice median partition](https://doc.rust-lang.org/std/primitive.slice.html#method.select_nth_unstable_by)

After the initial build both variants run the exact same
insertion, removal, rotations, fat-retention rules, traversal and
validator. Greedy leaf-only insertion remains appropriate for the
AVL repair path because inserting over a leaf can increase the
subtree's height by just one. Arbitrary internal-node sibling
insertion could add a height imbalance larger than that repair
assumes. It was deferred. Spatial rotations were also deferred,
since the principal problem existed without update-time rotations
and a second strategy would confound the maintenance comparison.
There is no periodic rebuild.

Untimed quality output adds the fraction of branches whose child
boxes intersect with positive area and the mean of child
intersection area divided by the smaller child's area (zero for
disjoint or zero-area intersection). Neither statistic weights
subtree population or visit frequency. Perimeter ratio uses
root normalization across all live nodes, and can move with a root
extent change or a few large boxes. Visits per emitted pair are
derived where the final pair count is nonzero. Raw proposals count
overlapping fat-leaf pairs, whereas visits include ancestors and
pruning. None of the quality scores is a substitute for traversal
or timing, and zero-area touching still belongs in the exact
overlap predicate.

## Preregistered comparison and verification

The pre-run plans and SHA-256 values are in `evidence/009a2d0/`.
The principal screen required a 20% improvement in complete tick
on each 10k case in at least two of three paired launches, a 20%
median gain across those pairs, and reduced traversal. Broader
screens flagged recurring latency (including startup and matched
lifecycle phases) or retained-memory regressions above approximately
10%. Latency flags considered an absolute 1 µs difference to keep
tiny samples in context. Exact pair correctness and full structural
validation were prerequisites. These were engineering screens.

All 32 processes used pilot seed 730201, one warm-up trace and
three measured traces, with fresh indices per pass. The ten initial
pairs alternated launch order. Two more pairs per principal case
and one more per long case were recorded before timing. An optional
regression guard repeat was unnecessary. The shared binary used
rustc 1.100.1 MSVC, edition 2024 and `-C opt-level=3`, on Windows
10.0.26300 with Intel Core i9-12900KF and 24 visible logical CPUs.
Processes ran sequentially with inherited scheduling and parent
affinity 0xFFFFFF. `powercfg` observed the same High Performance
plan before and after. Infrastructure, verification and quality
measurements remained outside timed work. The resulting cache
conditions and scheduling can still affect timings.

All 1,932 measured ticks, as well as every warm-up tick, matched
the exact oracle and passed complete structural validation.
The audit matched per-tick operation counts, state and pair digests,
raw leaf proposals and each reserved-memory category. The existing
tests plus the opt-in build's replay passed across all 18 recipes,
both development seed/density variants and four 96-tick traces.
Seven 4,096-leaf adversarial input orders reached build height 12.
Equal-center tie order was reproduced after reversing initial input.
Tests covered a sparse slot array, empty input, duplicate live
insertion, reslotting, stale identity and full validate after mutation.

A separate 100k moving development check used 96 sampled identities
at tick 2. Both variants had 5,859 sound output pairs and the same
pair digest. The independent audit checked 9,599,904 neighborhood
comparisons and found 13 pairs in the selected union for each build.
Pairs between unsampled IDs remain outside that completeness claim.

## Matched results

Initial paired median complete tick in µs, and median node visits
per tick. All timed outputs were exactly verified.

| Workload | Samples per launch | Baseline µs | Spatial µs | Gain | Baseline / spatial visits |
| --- | ---: | ---: | ---: | ---: | ---: |
| Sparse moving 10k | 12 | 2,653.30 | 328.65 | 87.6% | 345,162 / 52,464 |
| Static-heavy 10k | 6 | 2,759.60 | 296.05 | 89.3% | 345,162 / 52,464 |
| Coherent 1k | 24 | 106.30 | 20.00 | 81.2% | 16,064 / 4,962 |
| Mixed fixed 1k | 24 | 259.00 | 162.30 | 37.3% | 31,273 / 19,939 |
| Teleports 1k / 64 | 192 | 167.85 | 50.25 | 70.1% | 18,726 / 5,222 |
| Long churn 1k / 64 | 192 | 156.75 | 43.10 | 72.5% | 19,437 / 4,864 |
| Crowded 512 | 24 | 146.55 | 111.40 | 24.0% | 18,878 / 16,414 |
| Extremes 192 | 24 | 20.00 | 4.10 | 79.5% | 3,914 / 1,400 |
| Horizontal 1k | 24 | 6.80 | 6.40 | 5.9% | 2,998 / 2,998 |
| Vertical 1k | 24 | 6.90 | 6.30 | 8.7% | 2,998 / 2,998 |

The principal confirmations yielded gains of **87.6%, 89.0% and
88.5%** on sparse moving, and **89.3%, 87.9% and 87.7%** on
static-heavy. Median paired gains were 88.52% and 87.89%.
Node visits fell by 84.80% in every paired block on both scenes.
Median fat-leaf proposals were 1,047 in both, and neither needed a
reinsertion. Initial height was 16 baseline and 14 spatial.
Perimeter ratio was 538.405 vs 219.849, and mean normalized sibling
overlap was 0.0990 vs 0.0371, although the fraction of overlapping
siblings rose from 20.24% to 23.24%. With identical fat conditions
and proposals and zero reinsertion, the visit reduction is evidence
of better initial grouping. These measures do not isolate the separate
contributions of topology height and geometric overlap. On crowded,
mean sibling overlap increased from 0.9063 to 0.9638 while visits still
fell. The lanes already pruned well and their small timing gains
without a visit change should be treated as timing variation.

On the initial sparse case, median constructor time fell from
2,724.40 to 1,743.30 µs. First tick fell from 2,776.90 to
354.00 µs. The matched per-pass constructor plus first tick median
fell from 5,538.80 to 2,141.20 µs. Static-heavy startup fell from
5,684.20 to 2,049.00 µs. Startup improved in all 16 pairs.
Aggregate retained reservations were identical at all matched ticks,
including 2,966,592 bytes peak in sparse moving and 2,952,256 in
static-heavy. Contraction from 1,000 to 750 colliders left 500 free
nodes in both cases and each retained the 126,976-byte index capacity.
The only new construction scratch is the order vector, reported
separately from retained bytes and process memory.

| Long phase (initial block) | Samples each | Complete tick baseline / spatial µs | Apply phases baseline / spatial µs |
| --- | ---: | ---: | ---: |
| Teleport burst | 48 | 192.55 / 87.65 | 57.15 / 54.50 |
| Teleport trace unchanged | 24 | 131.65 / 25.60 | 0 / 0 |
| Churn contraction | 24 | 136.20 / 41.50 | 19.40 / 19.40 |
| Churn regrowth | 24 | 291.25 / 156.20 | 136.95 / 126.50 |
| Churn unchanged | 24 | 147.00 / 27.35 | 0 / 0 |

The fresh long repeats supported those directions. Both builds had
7,095 escaped updates in long teleports. Spatial ended at height 12
and 5,424 visits, versus 21,772 visits for baseline at the same
height. Post-build rotations fell from 8,759 to 7,866. Long churn
retained the same distinct contraction and regrowth timing shape,
with final visits 18,220 vs 5,254. Teleport complete-tick p95/p99
were 223.30/247.10 µs baseline and 101.80/113.30 µs spatial,
and churn p95/p99 were 298.90/348.70 vs 168.70/192.00 µs.
Percentiles follow the standard nearest-rank sample requirements.
Short 10k launches had only 6–12 samples each and do not support
p95 or p99. Raw distribution and startup time account for these
boundaries separately. No important recurring regression triggered
the decision screen.

## Reproduction and recommendation

From the repository root:

```powershell
New-Item -ItemType Directory -Force target/009a2d0 | Out-Null
$entry = 'investigations/physics-broadphase/main.rs'
rustc --edition 2024 -C opt-level=3 -D warnings $entry -o target/009a2d0/broadphase.exe
$exe = 'target/009a2d0/broadphase.exe'
& $exe observe sparse-moving 10000 4 730201 expanding 3 --candidate tree --margin 0.1 --relative 0.05 --tree-build baseline
& $exe observe sparse-moving 10000 4 730201 expanding 3 --candidate tree --margin 0.1 --relative 0.05 --tree-build spatial
& $exe sample sparse-moving 100000 2 12345 expanding 2 --candidate tree --margin 0.1 --relative 0.05 --tree-build spatial --samples 96 --audit-seed 77219
```

The evidence includes both invocation matrices, raw logs, digests,
`paired-summary.csv`, `launch-summary.csv`, `phase-summary.csv`,
`checkpoints.csv`, commands and validation. The 39 standalone tests,
prior geometry and feasibility tests, all six workspace checks, Git
whitespace and H001 verification passed. Prior grid, sweep, reference
and baseline tree outputs matched the archived 009A.2C binary on
120 snapshot and verification rows. Production source and Cargo files
remain unchanged. [Evidence preservation](EVIDENCE.md)

The evidence supports freezing **spatial build at the same fat
padding** for the tree's 009A.2D candidate, subject to owner review.
Keep the explicit baseline for comparison and reproducibility. The
pilots use one timing seed and bounded motion horizons; much longer
churn, different density or consistently huge overlapping bounds
may erode initial grouping. No result here selects a production
algorithm. The owner still needs to approve the candidate hash,
configuration and final protocol. The final and holdout seeds
were not exercised.
