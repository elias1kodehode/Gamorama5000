# Production 2D collision detection

## 009B.2A implementation contract

The authoritative world continues to own all poses, body kinds and collider
descriptors. A detection call uses an exclusive world borrow and returns
read-only, world-borrowed candidates and manifolds only after the entire
pass succeeds. No physical values or time are changed. The borrow ends
before application mutations can occur. There is no public accessor for
a previous result.

Transfer the 009A.1 narrow phase and conservative tight AABBs into private
production modules. Each checked shape uses the authoritative body pose
and centered collider dimensions. Admit the production world domain.
Normals point from canonical A to B, with separate witnesses and
`dot(witness_b - witness_a, normal) <= 0`. The manifold supplies one or
two points in feature-pair order. Numerical failures are explicit.

Use the approved height-balanced dynamic AABB tree. Each axis gets
outward-rounded padding of 0.10 m plus 5% of its tight extent on each side.
Retain a fat bound until the tight bounds escape it or an axis exceeds
four times its newly required fat extent. Build the first populated index
by deterministic median partitioning on maximum center spread, with full
collider identity ties. Maintain later changes incrementally, including
after a completed contraction to zero. Failed synchronization discards
the derived index and the next call may bulk build again.

A world-local slot table stores cached geometry and indexes tree leaves
by complete slot/generation keys. The world token is implicit within
that private index. No tree node or cache entry uses authoritative dense
locations as identities. Each pass refreshes cached geometry when the
authoritative pose or shape revision changes, synchronizes filtering,
removes obsolete full identities, then applies bound changes and inserts.
Comparing the actual pose allows simulation writes to participate
without needing a separate dirty-notification API. Policy-only edits
need neither a geometry rebuild nor a tree topology change.

Traverse overlapping fat nodes using duplicate-free self traversal.
Pairs must contain distinct live colliders owned by different bodies,
pass reciprocal category/mask checks, and overlap at the inclusive
tight AABB stage. A physical pair needs a dynamic participant. If either
collider is a sensor, the pair is sensor-only, and a dynamic or kinematic
participant qualifies. Static-static pairs never qualify. Sort candidate
pairs by full identities and verify strict increase before narrow phase.
Preserve candidate ordering in the contact subset. Diagnostic counts
separate visited nodes, raw fat leaf encounters, candidates, narrow
rejections, physical and sensor manifolds, and contact points.

Limits are 100,000 live colliders, a 262,144-slot derived lookup span,
199,999 tree node slots, height/depth guard 32, 136 pending traversal
tasks, 20 million node visits, five million raw leaf encounters,
262,144 candidates, 262,144 manifolds and 524,288 points per pass. Scratch
vectors have explicit capacity limits. These are deterministic work
and storage counts. Production has no wall-clock cutoff. World creation
and lifecycle keep their existing contracts even when a world exceeds
the admitted detection population or slot span.

An error returns no result. A synchronization error drops derived
geometry and tree state. Traversal, ordering and narrow-phase failures
discard current result lengths while retaining a successfully synchronized
index. All authoritative values, identities and ownership remain valid.
Scratch capacity may change. The next pass can retry against the same
world, or succeed after the application removes the cause of exhaustion.

Tests keep an exhaustive reference independent of tree traversal. A
separate test target may import historical geometry for regression
comparison. Production builds depend only on production source.
The benchmark uses optional phase timing, and records validation
separately from the measurement. 009B.2B resolves manifold owners during solver preparation and uses
only physical manifolds for scalar responses. The diagnostic detection
API remains independent of the simulation clock and warm-start cache.
[Production simulation](PHYSICS_SIMULATION.md)

## Production API and implementation

009B.3B.2 queries the existing tree and refreshes stale proxy geometry
without enumerating pairs. Diagnostic collision passes still return
manifolds and leave the event history alone. [Events and spatial queries](PHYSICS_INTERACTION.md)

`PhysicsWorld2d::detect_collisions` returns a `CollisionDetection`
with sorted candidate pairs, sorted physical and sensor manifolds,
and work and storage counts. `points()` borrows the one or two points
in each manifold. `ColliderId` is now orderable by world token and
slot/generation. Within one world, canonicalization uses that local
slot/generation order. The compiler enforces the result lifetime.
An application can copy details for historical use; the world only
exposes the result of a new successful call. With the existing
`profiling` feature, use `detect_collisions_profiled` for stage
durations and `validate_collision_index` for an independent structural
check after a detection. The ordinary method reads no wall clock.

The port keeps the historical circle, box and clipping algorithms.
It changes the manifold dispatch key to the full local identity
and shares the authoritative world admission constants. Witness
separation consistency is checked with a scale-aware rounding
tolerance. This validation does not enlarge exact shape overlap.
The cached copy of each checked shape is reused for all of its pairs.
Pose comparison is authoritative even when a pose change does not
advance a teleport revision. Material edits are read from the
authoritative collider by subsequent solver preparation. Sensor
and mask/category updates already affect detection immediately on
the next pass without refreshing unchanged shape geometry.

The transferred tree stores each leaf's full local collider ID,
eliminating the research tree's dense proxy row relocation repairs.
The derived slot record links directly to its leaf and owns checked
shape, tight bounds, cached pose/revision and filtering data. There
is no second authoritative proxy store. Normal synchronization
scans live colliders and the retained derived slot span once each.
This is a deliberate cost in mostly static or highly contracted
worlds. No shrink or periodic rebuild heuristic was introduced.
The 100,000 cap covers simultaneous live colliders. The separate
slot-span cap can stop detection in a long-lived world whose live
handles occupy slots at or above 262,144.

The diagnostic validator checks node reachability, every free slot,
root and parent links, branch unions, exact heights, height balance,
fat containment of tight bounds and the bidirectional mapping of
every live leaf to its authoritative collider generation. It also
compares cached geometry and filtering to the current source data.
Tests exercise it on every step of a 360-change randomized trace,
as well as bulk, contraction and reuse. An independent exhaustive
pair loop checks completeness, soundness, ordering and uniqueness.
It covers all 36 combinations of ordered body kinds and sensor
flags before and after breaking either direction of filtering.
A cross-world test compares 8,128 dense pairs by local identity and
checks that distinct world tokens remain distinct. Within a single
world, swap-removal and rebuilding preserve the same output for the
surviving full identities.

## Production benchmark

On the i9-12900KF desktop, Windows build 26300.9974, the benchmark used
verified process and child affinity mask 0x1, the High Performance
power plan, and a 10 MHz monotonic clock. The build used Cargo's
optimized release profile, Rust 1.100.1, LLVM 23.1.5 and the MSVC
x86-64 target. Each case used three sequential fresh processes.
Normal launches used one cold pass, two excluded warmups and five
steady samples. Growth launches used four position-stable stages,
with an initial quarter-population bulk build and three incremental
quarters. Application construction, edits, result export and
oracle/structural audits are outside detection timing.

The deterministic lattice uses small separated circles for sparse,
mostly static, coherent, churn and growth workloads. Coherent motion
updates all poses together by a small offset. Mostly-static movement
only visits 10% of the authored bodies. Mixed fixtures combine
rotated boxes, circles, large shapes, body types, sensors and filters.
Moderate-density circles have tight-AABB candidates in adjacent
lanes as well as actual overlaps. The teleport fixture moves 20% of
centers by a large alternating offset. The churn fixture destroys
and recreates approximately 1/64 each pass using the public API.

| Fixture | 1k steady (μs) | 10k steady (μs) | 10k cold (μs) | 10k steady process medians (μs) |
| --- | ---: | ---: | ---: | ---: |
| Sparse moving | 82 | 1,143 | 4,197 | 1,020–1,298 |
| Mostly static | 31 | 434 | 3,919 | 427–437 |
| Mixed sizes/kinds | 265 | 3,018 | 5,897 | 2,944–3,182 |
| Moderate density | 416 | 5,305 | 11,836 | 4,981–5,412 |
| Coherent | 40 | 600 | 3,795 | 509–693 |
| Teleports | 112 | 1,578 | 3,204 | 1,574–1,721 |
| Churn | 24 | 422 | 3,395 | 418–422 |

Times are medians of the three per-process medians. At 100k sparse
moving, cold detection took 35.96 ms and steady detection 14.66 ms
(14.56–14.78 ms across processes). At 100k mostly static, cold took
36.32 ms and steady took 6.95 ms (6.85–7.14 ms). Both selected
100k lattices had empty output. This measures sparse index work.
It does not measure high-density 100k output costs. The 10k growth
fixture took 0.950 ms to bulk-build and detect 2,500 initial objects,
followed by 1.219, 1.156 and 1.894 ms as each 2,500-object tranche
was inserted and the new population detected.

At 10k moderate density one cold and final sampled row each had 39,400
candidates, 19,799 manifolds and 19,799 points. The steady geometry,
maintenance, traversal, ordering and narrow-phase medians were
approximately 158, 157, 1,291, 1,524 and 1,847 μs. This identifies the
output-sensitive ordering and geometry cost on a nonempty workload.
For mixed 10k, the final row of the first process recorded 154,412 visits,
17,154 raw leaf encounters, 9,369 candidates, 4,490 physical and 849
sensor manifolds, and 5,548 points. It retained 7,593 changed fat
bounds and reinserted 407 escaping ones with tree height 15. The
coherent 10k case retained all 10,000 changed bounds on that pass.
The teleport case reinserted 2,000 and churn removed and inserted
156 each. The 100k sparse final pass visited 590,052 nodes at
height 18 and reinserted 5,195 colliders.

Of the 408 timing rows, 108 first/final or growth-boundary exact checks
used independent exhaustive pair enumeration. The other 12 audit
boundaries sampled 32 deterministic identities against every other
live collider (3,199,968 examinations per boundary), checked all
published pairs for eligibility and uniqueness, and validated tree
integrity. Sampled checks do not establish completeness for pairs
between unsampled identities. Timed steady rows without those
oracle checks retain the production bounds and validations.

| Byte estimates | 10k moderate live / reserved | 100k sparse live / reserved |
| --- | ---: | ---: |
| Authoritative body vectors | 1,480,000 / 1,480,000 | 14,800,000 / 14,800,000 |
| Authoritative collider vectors | 840,000 / 840,000 | 8,400,000 / 8,400,000 |
| Checked geometry and mapping | 1,600,000 / 2,621,440 | 16,000,000 / 20,971,520 |
| Tree nodes | 1,119,944 / 1,119,944 | 11,199,944 / 11,199,944 |
| Pair and manifold output | 4,428,640 / 7,340,032 | 0 / 0 |
| Retained scratch capacity | 0 / 2,622,528 | 0 / 16,001,088 |

The 100k peak spatial permutation requested another 400,000 transient
bytes during bulk build. It was released at the end of construction.
The scratch capacity is dominated by staged full geometry refresh records
kept for reuse. No normal steady fixture grew this scratch after its
initial pass. The growth cases can increase capacity as new tranches
arrive. Storage excludes allocation overhead, process stack and
external oracle and fixture data. For 009B.2B, retained scratch
volume is a measurable memory cost to assess on integrated workloads.

### Relationship to the earlier research

The historical tree's 10k sparse-moving and static-heavy medians were
356–378 μs and 279–289 μs. The 100k historical sparse-moving range was
5.28–5.46 ms. Those figures time the candidate's ordered changes and
unordered tight-pair output while assuming checked bounds are already
supplied. This production benchmark starts with authoritative world
records and times derived geometry, index synchronization, full
generational handles, sorting and manifolds. Its lattice motion,
reinsertion counts and sparse outputs also differ from the historical
traces. The two reports have different memory boundaries, including
the extra authoritative stores and staging buffers here. These
comparisons explain changed costs and do not estimate a tree regression
or full physics-step performance. [Frozen candidate results](PHYSICS_BROADPHASE_EVALUATION.md)

## Reproduction and remaining integration

```powershell
cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_collision
& target/release/examples/physics_collision.exe moderate 10000
powershell -NoProfile -ExecutionPolicy Bypass -File benchmark/physics_collision/measure.ps1
python -B benchmark/physics_collision/run.py audit
```

Use the archived executable at its original target path to resume the
same sealed run. `benchmark-manifest.json`, `raw/` and the archived
binary preserve the input identity, launch order and actual records.
`benchmark-summary.csv`, `launch-summary.csv`, `samples.csv`,
`coverage.csv` and `attempt-ledger.csv` preserve exact data and
coverage. High-contact sorting and manifold costs and 100k scratch
capacity are measured limitations. The collision pass reads current
authoritative poses and leaves the simulation clock, velocity and
warm-start history alone. The complete step has a separate release
baseline. [Production simulation](PHYSICS_SIMULATION.md)

## Validation

Formatting, locked offline workspace compilation and strict Clippy
passed. All-feature workspace tests and doctests had 301 passing
and six ignored. Feature-disabled engine tests and doctests in
debug and release each had 185 passing and four ignored. The
standalone historical geometry, broad phase and solver suites had
13, 39 and 17 passing tests, respectively. The release workspace
and benchmark builds passed. The audit matched 191 protected file
hashes and the sealed executable and production sources. H001
verified 16,875 files, 3,864 directories and 459,296,312 bytes.
See the external review for exact commands and evidence.
