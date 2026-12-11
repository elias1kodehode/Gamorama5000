# Physics queries and contacts verification

The working tree was clean at `5e8b08e3bb8d5b5a86bb1473ed5d8cbc6638b835`
on `feature/physics-materials-and-impulses`. That revision includes the
previous material and impulse work. The pre-edit tests, release
binary identity, replay digests and timing samples were preserved before
changing the engine. The candidate adds no dependencies.
[API, capability matrix and owner controls](PHYSICS_QUERIES_AND_CONTACTS.md)

## Analytical and regression coverage

- Placement and expansion checks reject genuine intersections while
  ignoring the body being edited. A rotated overlap fixture visits an
  AABB candidate and rejects it in narrow phase. Queries observe radius,
  dimension, material, position and rotation edits, creation,
  destruction and kinematic integration.
- The existing query suite exercises a separate polygon and quadratic
  reference, tangent and corner handling, deterministic ties and handle
  filters. The typed query suite adds shape selection, fractions,
  witnesses, initial-overlap checks, four shape pairings, post-filter
  closest selection and very short and nonfinite inputs.
- A radius 0.25 circle moving from `[-2, 0.65]` by `[4, 0]` past a box
  with half-extents `[0.5, 0.5]` entered at `[-0.7, 0.65]` with normal
  `[-0.8, 0.6]` and witness `[-0.5, 0.5]`, within `1e-13`. Two 0.005 m
  disks with a 20 m sweep gave fraction 0.4995 while both endpoint
  overlaps missed. The fixture passed at zero and 99,900 m world X.
  A 0.1 µm cast against the same disk gave approximately 0.5 fraction.
- Seeded checks compared 180 circle casts with an independent
  quadratic reference and 240 box casts with analytic wall support
  distances for independently rotated rectangles and reversed approaches.
- A 1 kg disk hitting a static disk showed pre-solve normal speed
  −4 m/s. Minimum restitution yielded coefficient 0.5, target
  2 m/s and final normal impulse 6 N·s. The glancing fixture also
  confirmed mixed friction 0.6 and the per-point tangent impulse.
  Detail tests cover two-point geometry, sensor rows, persistent
  and renewed contact, removal, filter, kind and geometry changes,
  and publication only after a successful tick.

The baseline passed 551 tests and doctests. The candidate passed 565
with all features, 459 in the no-default workspace and 328 in the
engine-only no-default run. The all-feature run retained 15 existing
ignored tests. Formatting, all-target checks, strict Clippy with and
without optional features, debug and release builds and nine release
geometry and stability tests passed.
[Validation status](../evidence/physics-queries-contacts/verification-status.txt) ·
[Query tests](../evidence/physics-queries-contacts/query-tests.log) ·
[Contact detail tests](../evidence/physics-queries-contacts/details-tests.log)

## Deterministic replay

Separate locked release binaries matched every per-tick digest in ten
600-tick workloads. Five used default free, sparse, stacked, dense mixed
and static/kinematic bounce fixtures. Three exercised Minimum, Average
and Multiply, and two exercised native center and off-center impulses.
The digest includes every body's pose and velocity bits and contact
and warm-start counts. The runtime test also matched authoritative
state and legacy transitions for 630 ticks with and without repeated
casts and detailed tracking. It exercised queries both before and
inside tick inputs. All comparisons ran on one host and toolchain.
[Replay digests](../evidence/physics-queries-contacts/replay/summary.json)

## Performance

Release runs used Rust 1.100.1, x86-64 MSVC, Windows 26H2 build
26300.9974 and an Intel Core i9-12900KF. Step cases ran twelve
independent 256-tick trials in seeded shuffled order. The first 32
samples of each trial were excluded. Query cases ran eight independent
1,152-call trials, with 128 warm-up calls per trial. Percentiles are
nearest rank. Step timings use profiled physics steps. Query timings
cover the full profiled query call, including index refresh and
excluding the preceding edit in the edit fixture.

### Default step and optional contact detail

| Workload | Baseline mean / p50 / p95 / p99 (µs) | Candidate mean / p50 / p95 / p99 (µs) |
| --- | ---: | ---: |
+| Free, 512 bodies | 5.54 / 5.40 / 5.60 / 5.80 | 5.58 / 5.50 / 6.20 / 6.70 |
| Sparse, 512 colliders | 111.07 / 113.70 / 123.30 / 151.10 | 113.86 / 115.80 / 128.90 / 159.20 |
| Twelve six-body stacks | 92.89 / 90.80 / 102.30 / 121.20 | 94.35 / 91.80 / 99.90 / 143.30 |
| Dense pile, 651 bodies | 1080.83 / 1060.20 / 1177.00 / 1455.60 | 1080.56 / 1065.10 / 1148.30 / 1342.40 |
| Four bounce lanes | 1.38 / 1.20 / 1.70 / 3.40 | 1.40 / 1.20 / 1.70 / 2.80 |

The dense mean was effectively flat. Sparse mean increased by 2.5%
and stack mean by 1.6% on this run. Some upper percentiles moved more
than the means. The measurements were taken without CPU isolation.

The observation fixture held 512 physical manifolds and 768 solver
points. Detailed tracking added 26.61 µs to the mean step, about
5.6%. Compact transition tracking was close to the untracked cost.

| Tracking | Mean / p50 / p95 / p99 (µs) | Peak reserved observation bytes |
| --- | ---: | ---: |
+| Off | 473.13 / 467.00 / 504.60 / 611.70 | 0 |
| Compact transitions | 471.68 / 464.80 / 497.50 / 558.90 | 163,608 |
| Detailed contacts | 499.74 / 491.80 / 528.00 / 602.30 | 704,040 |

[Default step samples](../evidence/physics-queries-contacts/default-steps.csv) ·
[Tracking samples](../evidence/physics-queries-contacts/detail-steps.csv)

### Query costs by workload

Each cell is mean / median / p95 / p99 in µs. Fixtures mix body kinds,
sensors and rotations. Each case has 8,192 post-warm-up samples.

| Query | Small (12) | Mixed (576) | Sparse (10,000) | Dense overlaps (600) |
| --- | ---: | ---: | ---: | ---: |
+| Point | 0.21 / 0.20 / 0.30 / 0.30 | 0.28 / 0.30 / 0.30 / 0.40 | 0.26 / 0.30 / 0.30 / 0.30 | 1.39 / 1.40 / 1.80 / 1.90 |
| Circle overlap | 0.25 / 0.30 / 0.30 / 0.40 | 0.36 / 0.40 / 0.40 / 0.50 | 0.29 / 0.30 / 0.40 / 0.50 | 3.58 / 3.70 / 4.80 / 5.10 |
| Box overlap | 0.29 / 0.30 / 0.40 / 0.40 | 0.44 / 0.40 / 0.60 / 0.60 | 0.31 / 0.30 / 0.40 / 0.50 | 4.77 / 4.80 / 6.40 / 6.80 |
| Closest ray | 0.47 / 0.50 / 0.60 / 0.60 | 2.25 / 2.20 / 2.40 / 2.70 | 5.77 / 4.30 / 9.80 / 10.40 | 10.21 / 9.90 / 13.20 / 14.00 |
| All ray hits | 0.47 / 0.50 / 0.60 / 0.60 | 2.43 / 2.40 / 2.60 / 2.80 | 5.84 / 4.30 / 10.40 / 10.90 | 11.87 / 11.60 / 15.20 / 16.00 |
| Closest circle cast | 0.59 / 0.60 / 0.70 / 0.70 | 3.45 / 3.60 / 3.90 / 4.30 | 5.39 / 4.70 / 10.50 / 11.80 | 20.38 / 20.70 / 26.80 / 28.50 |
| Closest box cast | 0.74 / 0.70 / 0.90 / 1.00 | 4.47 / 4.40 / 4.80 / 5.70 | 7.16 / 8.30 / 13.60 / 15.10 | 26.29 / 26.90 / 33.80 / 36.00 |
| Point after each edit | 0.48 / 0.40 / 0.50 / 0.50 | 2.77 / 2.70 / 3.10 / 3.40 | 80.93 / 79.20 / 92.40 / 101.90 | 3.13 / 3.10 / 3.30 / 3.60 |

The 600-collider all-hits ray averaged 174 candidate leaves, 137
narrow tests and 133 hits. The closest box cast averaged 320
candidate leaves and 291 narrow tests. The 10,000-collider point
after each edit averaged one narrow test and 80.60 µs spent
synchronizing the existing index. All sampled result vector capacities
stabilized during warm-up. Closest queries reserved one 128-byte hit
and dense all-hits rays reserved up to 32,768 bytes. These observations
cover retained result capacity.

```powershell
python -B benchmark/physics_queries_contacts.py
```

[Full counters and timing distributions](../evidence/physics-queries-contacts/queries-summary.json) ·
[Raw query samples](../evidence/physics-queries-contacts/queries.csv)

## Native verification and review

The text-feature release executable presented through Vulkan on an
RTX 5070 at a captured 1180 × 675 client size and closed with exit
code zero. The smoke test exercised all seven modes, sensor and static
filtering, closest selection, zero-fraction initial overlap, shape
movement and rotation, actual pointer aiming and a physical separation
after two manual ticks. Eleven screenshots and the live result trace
were preserved.
[Native checks](../evidence/physics-queries-contacts/native/checks.json) ·
[Box cast](../evidence/physics-queries-contacts/native/box-cast.png) ·
[Detailed contacts](../evidence/physics-queries-contacts/native/contacts.png) ·
[Separation observation](../evidence/physics-queries-contacts/native/contact-end.png)

Apply the archived changes over the pinned baseline for independent
source review. The ZIP includes baseline source context, raw measurements
and a per-entry SHA-256 manifest.

Suggested commit message

```text
Add authoritative physics shape queries and detailed contact batches
```
