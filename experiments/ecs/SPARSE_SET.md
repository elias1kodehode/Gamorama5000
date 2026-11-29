# Sparse-set ECS candidate

Assignment 007A.1 implements `SparseSetWorld` in the isolated ECS
experiment. It uses the shared schema, oracle, workload generator,
measurement harness and version-1 protocol.
[Comparison protocol](PROTOCOL.md)

## Entity allocation

The world maintains a vector of entity slots and a LIFO free list. Each
slot stores a `u32` generation and a `u16` state. Eleven low bits track the
closed component schema. A high live bit distinguishes an occupied empty
entity from a vacant slot. The slot occupies eight bytes on Windows
x86-64, including alignment padding.

Allocation pops a reusable slot or appends a new generation-zero slot.
Validity checks the index, generation and live bit in constant time.
Destruction takes the membership mask, advances the generation and
clears the live state. The world removes each component indicated by the
mask. A maximum generation retires the slot. This keeps stale handles
invalid even when another entity reuses the same index.

The world accepts at most `u32::MAX` slots, numbered from zero through
`u32::MAX - 1`, to keep all possible dense positions below the sparse
sentinel. Index exhaustion returns `None`. This ceiling exceeds the
experiment's one-million-entity limit.

The mask adds two bytes of state plus possible slot padding and makes
destruction skip absent columns. It also lets query membership check
several types with one word. Spawning a batch computes the mask once
and borrows one bundle for all rows. Batch destruction uses the shared
loop over the same constant-time destroy operation. Both preserve the
contract's partial counts and skip invalid or repeated handles.

## Typed storage

Each component has a `SparseSet<T>` with three parallel structures.

| Structure | Contents |
| --- | --- |
| Sparse vector | A `u32` dense position per covered entity index, with `u32::MAX` meaning absent. |
| Dense entity vector | World-local `Entity` handles, including generations. |
| Dense value vector | Actual values of `T`. |

Every dense entity and value share a position, and the sparse entry at
that entity's index points back to the position. Active slots and stored
identities agree. Public point access validates the handle once. Native
joins work with indices read from live dense entities. Keeping the full
entity in dense storage costs eight bytes per row on this target. It
makes identity and generation available during iteration, including
when the particle kernel emits an expired handle.

Lookup checks the sparse vector's range and sentinel and then addresses
the dense value. Replacement writes the existing slot. Insertion appends
both dense vectors, extending the sparse range with sentinel entries
when necessary. Removal swap-removes both dense entries, clears the
removed entity's sparse entry and repoints any moved last row. All of
these preserve dense storage without per-component heap allocations.
Point edits borrow the existing typed value once across one point
lookup. Tagged component values are used for the shared call boundary.

| Operation | Cost |
| --- | --- |
| Validate, get, replace, remove | Constant time. |
| Spawn or insert | Amortized constant time for the fixed schema, plus sparse-range growth when required. |
| Destroy | Constant time for the fixed schema. Storage work follows attached components. |
| Single-component iteration | Sequential in the dense vector. |
| Multi-component iteration | Linear in the smallest required store with a fixed number of sparse probes per candidate. |

## Native queries and borrowing

Movement drives from the shorter of positions and velocities.
Integration considers positions, velocities, force and inverse mass.
Gameplay considers position, velocity, health and gameplay presence.
Particles consider position, velocity and lifetime. Each uses its
driver's dense values when the kernel needs those values, then finds
other required values by typed sparse access. Missing components skip
the row. Position checksum traverses the dense position values directly.
The outer match chooses a kernel and driver before entering the loop.

Each type lives in a different field of `Stores`. Rust can lend mutable
position and velocity columns alongside shared force and inverse-mass
columns. Borrowed entity and value slices let a mutable driving column
advance without another lookup through that column. Static generic
iteration keeps callback dispatch outside the runtime cost of a trait
object.

The particle loop updates positions and lifetimes and appends expired
handles to the harness's reused scratch vector. It completes before the
harness destroys and respawns particles, so removal never invalidates
the current dense iteration. The same simulation math and population
restoration rules apply through the shared harness.

## Memory estimates

Reserved bytes are based on capacities. Entity metadata includes slot
generation, state, mask and padding. Free-list storage is counted once.
Each typed store adds sparse-index capacity, dense identity capacity and
typed value capacity. `size_of::<SparseSetWorld>()` includes the inline
vector headers and live counter as auxiliary bytes. A zero-sized marker
still needs indices, but its value capacity and live payload contribute
zero bytes.

Reserved-unused covers spare capacities and sparse holes without a
component. Vacant entity slots still retain generation or retirement
state. Live payload sums occupied typed element sizes. These estimates
exclude allocator bookkeeping, allocator rounding, and harness tables.
They describe storage capacity rather than process memory.

Flat sparse tables can reserve a large range for a rarely present
component at a high index. Swap removal changes dense order. This can
make cross-component probes less local after disordered insertion and
churn. Retained vector capacity trades a stable steady-state allocation
pattern for space after removal. Processor caches, warm-up and short
sample sizes also affect smoke timings.

## Run the candidate

```powershell
cargo test -p gamorama5000-ecs-experiment
cargo run --release -p gamorama5000-ecs-experiment -- --implementation sparse-set --family movement --entities 1000 --layout disordered --warmup 3 --iterations 100 --repeats 2
cargo run --release -p gamorama5000-ecs-experiment -- --implementation sparse-set --family particles --entities 10000 --churn-percent 12 --warmup 3 --iterations 1000 --repeats 3
```

Omitting `--implementation` uses the reference. Both selectors use the
same generic harness. CSV exports support independent comparison using
a fresh path.

## Preliminary release verification

Measurements used Rust 1.100.1 on Windows x86-64, an Intel Core i9-12900KF
with 24 reported logical CPUs, and seed 12345. The harness verified its
256-operation lifecycle trace and three full workload steps before each
invocation. All timed samples passed work-count checks. Raw CSVs and logs
are in ignored `evidence/007a1/` and include setup time, memory and every
repeat's distributions.

### Workload smoke tests

Two release repeats of 100 timed samples followed 3 warm-up samples.
Each entry averages two per-repeat means. The CSVs retain each run's
tail percentiles. N is the configured population. The random-hit case
reports hits and edits, while throughput counts one operation for
each lookup and successful write. Empty lifecycle rows use the ordered
setup.

| Case | 1k ordered µs | 1k disordered µs | 10k ordered µs | 10k disordered µs | Work per sample |
| --- | --- | --- | --- | --- | --- |
| movement | 0.535 | 2.422 | 5.371 | 5.694 | N visits |
| integration | 3.959 | 1.484 | 18.752 | 16.347 | N visits |
| gameplay | 0.504 | 0.533 | 5.704 | 5.704 | 40% of N visits |
| sparse | 0.149 | 0.051 | 0.546 | 0.760 | 5% of N visits |
| particles | 3.404 | 3.235 | 34.621 | 34.660 | N visits + 10% spawns + 10% despawns |
| structural-small | 9.465 | 9.076 | 93.106 | 96.935 | N inserts + N removals |
| structural-large | 9.745 | 9.188 | 91.627 | 92.525 | N inserts + N removals |
| random-hit | 1.599 | 1.567 | 31.055 | 25.231 | N lookups + N hits + N writes |
| random-absent | 1.602 | 1.648 | 15.630 | 15.881 | N lookups, zero hits |
| random-stale | 1.140 | 1.139 | 11.321 | 11.248 | N lookups, zero hits |
| lifecycle | 0.843 | — | 8.196 | — | 10% spawns + 10% despawns |
| single | 0.172 | 0.178 | 1.551 | 1.546 | N visits |

### Requested 10,000-particle workload

This exact workload ran with 12% churn, 3 warm-up samples, 1,000 timed
iterations per repeat and 3 repeats. Each sample visited 10,000 particles,
destroyed 1,200 and spawned 1,200, for 12,400 logical operations. Every
repeat retained 10,000 live entities.

| Repeat | Samples | Mean µs | Median µs | p95 µs | p99 µs | Min µs | Max µs | Logical operations/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1000 | 38.754 | 37.500 | 40.700 | 59.300 | 37.100 | 179.300 | 319,969,448 |
| 2 | 1000 | 39.044 | 37.700 | 39.800 | 55.400 | 37.200 | 309.800 | 317,587,971 |
| 3 | 1000 | 39.243 | 37.500 | 39.700 | 88.300 | 37.100 | 309.600 | 315,976,699 |

| Requested particle storage | Bytes |
| --- | --- |
| Entity slots | 131,072 |
| Sparse indices | 196,608 |
| Dense identities | 393,216 |
| Typed component capacity | 327,680 |
| Free-list storage | 8,192 |
| Inline world and vector headers | 848 |
| Total reserved | 1,057,616 |
| Reserved-unused within total | 416,768 |
| Live payload within total | 200,000 |

### Representative 100,000-entity runs

The three bounded scale checks used 3 warm-up samples and two 50-sample
repeats. Particles used 12% churn.

| Case | Samples per repeat | Mean µs, both repeats | p95 µs range | Work per sample | Live payload B | Reserved B |
| --- | --- | --- | --- | --- | --- | --- |
| Movement, ordered | 50 | 56.996, 58.540 | 61.800–62.900 | 100,000 visits | 1,600,000 | 6,292,304 |
| Integration, disordered | 50 | 300.568, 287.746 | 452.200–490.000 | 100,000 visits | 2,800,000 | 11,016,176 |
| Particles, ordered | 50 | 425.562, 418.250 | 518.100–603.600 | 100,000 visits, 12,000 spawns, 12,000 despawns | 2,000,000 | 8,454,992 |

### Timing follow-up

The short smoke runs showed inconsistent 1,000-entity movement,
integration and sparse-activity timings. Four invocations of 1,000
samples each used the same 3-step warm-up and the order
ordered/disordered/disordered/ordered.

| Case | Ordered mean µs, both invocations | Disordered mean µs, both invocations |
| --- | --- | --- |
| Movement 1,000 | 0.539, 0.543 | 0.501, 0.533 |
| Integration 1,000 | 1.465, 1.584 | 1.810, 1.447 |
| Sparse activity 1,000 | 0.049, 0.059 | 0.046, 0.102 |
| Integration 10,000 | 27.153, 26.691 | 16.551, 16.952 |

The large initial movement and integration gaps at 1,000 entities did
not reproduce. Sparse-activity samples this small showed sensitivity to
timer resolution and occasional slow samples.

At 10,000 entities, the integration layout difference did reproduce in
both pass directions. The ordered medians were 26.400–27.100 µs with
26.900–27.500 µs p95; disordered medians were 16.400–16.600 µs with
16.800–17.100 µs p95. Each row had the same logical values and work
counts. The integration kernel uses Position on tied store lengths
for both setups. The ordered layout reserved 15,800 more sparse-index
bytes, all recorded as unused capacity. Dense and component capacities
matched. Both layouts cover the same live entity index range. The setup
changes Velocity order and allocation history, so capacity alone cannot
explain the timing difference. These runs establish the effect on this
host for the tested configurations. Cache placement, layout locality
and machine state remain possible factors. The hardware cause is open.

These are preliminary single-candidate smoke timings. Short runs,
physical allocation layout and common harness costs limit their
interpretation. The complete million-entity matrix and candidate
comparison are future assignments.
