# Archetype ECS candidate

Assignment 007A.2 implements `ArchetypeWorld` in the isolated ECS
experiment. It uses the shared component schema, oracle, workloads,
measurement harness and version-1 protocol.
[Comparison protocol](PROTOCOL.md)

## Signatures and tables

A `u16` signature has one bit for each of the eleven component types.
Each distinct signature resolves to a stable `u16` table ID through a
2,048-entry direct lookup. The mapping uses 4,096 heap bytes, including
sentinels for signatures that have yet to be created. This fixed memory
cost makes signature resolution constant-time and avoids hashing. Table
headers are created lazily. Signature zero is the empty-entity table,
created on demand.

A table owns a dense `Vec<Entity>` and an optional typed vector for each
component. A column is present exactly when its bit is set. Each present
column has the same length as the entity column. An entity and all its
values share a row. An absent column has no payload allocation. A marker's
zero-sized values preserve row count without allocating value bytes.

Tables and their capacities are retained after they become empty.
Repeated transitions can reuse previously allocated storage, and dense
table IDs stay stable as the table vector grows. Many distinct
signatures increase table headers, retained capacity and query scan cost.

## Identity and locations

The allocator keeps a `Vec<Slot>` and LIFO free list. Each slot holds a
32-bit generation and a location with a 16-bit table ID and 32-bit row.
The location's reserved table ID indicates vacancy. A checked conversion
bounds new indices and rows to the `u32` range. The closed schema bounds
table IDs well below the vacancy sentinel.

One slot lookup checks bounds, generation and occupancy. Destruction
clears occupancy and advances the generation, or retires the slot at
maximum generation. Empty live entities point to the empty table.
Migration changes only the location, preserving the original handle.

## Spawn, destroy and migration

Bundled creation resolves the signature and appends values directly
to the final table. Batched creation resolves the ID once and shares the
borrowed input bundle. The empty table appends identities without doing
column work. Batch destruction uses the shared loop over the same
validated single-entity removal operation.

Destruction swap-removes the entity and every present column at the
same row. The allocator clears the removed handle and repoints the row
of any entity swapped from the end. No following rows shift.

Adding an absent component sets its bit. Removing a present component
clears its bit. After resolving the destination, safe
`get_disjoint_mut` borrows two distinct tables from the vector. Each
present source column swap-removes the migrating row. Shared values
append directly to their typed destination columns. A single removed
component is returned through the shared tagged value, or a single new
value is appended to its new column. The identity moves in parallel.
The world repairs only the migrating location and any swapped source
row. Replacement and same-kind modification edit in place, and an
absent removal returns immediately.

The transfer path moves each existing typed value directly. It avoids a
temporary full component bundle. Moving a row with many columns or a
`LargePayload` still copies or moves the stored payload, and source
swap removal moves the last row's data when it fills a hole. Marker
transitions move the entity and its other values while contributing zero
marker payload bytes.

| Operation | Cost |
| --- | --- |
| Validate, locate, get, replace | Constant time for the closed schema. |
| Spawn or destroy | Per-column work proportional to the row's components, with amortized vector growth on spawn. |
| Insert or remove a type | Constant-time signature lookup plus typed transfer and swap removal proportional to the row's components and payload sizes. |
| Query or kernel | Scan the table headers, then traverse matching dense rows sequentially. |

## Native queries

Membership checks the requested bits against each table signature.
Each kernel checks its required typed columns once per table and zips
their aligned values. It processes matching supersets as well as exact
signatures. Rust can lend different fields of the column collection
independently, including mutable Position and Velocity beside shared
Force and InverseMass. The kernel loops keep the shared mathematics and
use no point lookups. Single-component checksum traverses Position
directly. Particle iteration reads an identity only when a row expires
and appends it to harness-owned scratch. The harness recycles those
entities after the loop releases its borrows.

The direct signature lookup handles structural transitions without
transition caches. Queries scan the current table vector, so a new
signature is visible on the next call. A query cache could reduce
repeated table scans for highly fragmented worlds, at a cost in
maintenance and reserved storage.

## Memory accounting

All bytes are capacity estimates under protocol version 1. Entity
metadata is slot-vector capacity times slot size, which includes each
location and padding. The free list has its own capacity line.
Archetype metadata includes the entire table-vector capacity and boxed
signature lookup. The table headers include the inline entity vector
and optional component vector headers. Dense identity and component
capacity counts include only those vectors' heap payloads. Auxiliary
bytes count the inline world object and its headers and counter.

The absent signature entries, spare table-header capacity and spare
allocator, identity and typed column capacity contribute to
reserved-unused as a subset of total capacity. Vacant allocator slots
still use their generation metadata. Retained empty tables keep their
registered lookup entry, header and any unused row capacity. Live
payload sums initialized typed values. Allocator rounding, process
working set and benchmark scratch stay outside the estimates.

## Run the candidate

```powershell
cargo test -p gamorama5000-ecs-experiment
cargo run --release -p gamorama5000-ecs-experiment -- --implementation archetype --family particles --entities 10000 --churn-percent 12 --warmup 3 --iterations 1000 --repeats 3
cargo run --release -p gamorama5000-ecs-experiment -- --implementation archetype --family integration --entities 10000 --layout ordered --warmup 3 --iterations 1000 --repeats 3
cargo run --release -p gamorama5000-ecs-experiment -- --implementation archetype --family integration --entities 10000 --layout disordered --warmup 3 --iterations 1000 --repeats 3
```

The CLI defaults to `reference` and accepts `sparse-set` and `archetype`.
All selectors call the same generic harness. CSV paths should be fresh
to preserve earlier observations.

## Preliminary release verification

Runs used Rust and Cargo 1.100.1 on Windows x86-64 MSVC, OS build 26300,
with an Intel Core i9-12900KF, 24 reported logical CPUs, and the active
High performance power plan. Seed 12345 applied to every case. Runs
were sequential. The usual OS scheduling and power configuration were
left in place. Toolchain and machine details, unfiltered CSVs and
console logs are under ignored `evidence/007a2/`.

The shared lifecycle trace and three full logical verification steps
passed before every run. Every timed sample passed the original
work-count checks. Tables report per-iteration times. The harness rates
count logical operations even where multiple component accesses implement
one visit.

### Ordinary smoke matrix

Each configuration used three warm-up samples and two repeats of 100
timed samples. The table averages the per-repeat means. N denotes the
population. Empty lifecycle uses the ordered setup. Raw CSVs retain every
repeat's timing distribution, categories of estimated memory and exact work.

| Case | 1k ordered µs | 1k disordered µs | 10k ordered µs | 10k disordered µs | Work per sample |
| --- | --- | --- | --- | --- | --- |
| movement | 0.174 | 0.169 | 1.815 | 1.817 | N visits |
| integration | 0.587 | 0.505 | 5.139 | 5.279 | N visits |
| gameplay | 0.131 | 0.146 | 1.188 | 1.364 | 40% of N visits |
| sparse | 0.032 | 0.032 | 0.094 | 0.087 | 5% of N visits |
| particles | 1.479 | 1.464 | 16.948 | 15.646 | N visits, 10% each spawn/despawn |
| structural-small | 21.332 | 20.837 | 212.188 | 220.686 | N inserts, N removals |
| structural-large | 29.554 | 30.448 | 310.838 | 405.363 | N inserts, N removals |
| random-hit | 2.713 | 2.743 | 37.736 | 38.418 | N lookups, N hits, N writes |
| random-absent | 2.061 | 2.079 | 22.169 | 21.473 | N lookups, zero hits |
| random-stale | 2.651 | 1.419 | 15.377 | 15.040 | N lookups, zero hits |
| lifecycle | 0.510 | — | 4.734 | — | 10% each spawn/despawn |
| single | 0.097 | 0.098 | 0.829 | 1.335 | N visits |

### Requested particle and integration runs

Each command used 10,000 entities, three warm-up samples and three
1,000-sample repeats. The particle case used 12% churn and recorded
10,000 visits, 1,200 spawns and 1,200 despawns per sample. Each integration
sample recorded 10,000 visits. All repeats finished with 10,000 live entities.

| Case | Run | Samples | Mean µs | Median µs | p95 µs | p99 µs | Min µs | Max µs | Logical ops/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Particles, requested | 1 | 1000 | 18.391 | 17.900 | 19.300 | 21.800 | 17.300 | 127.700 | 674,231,838 |
| Particles, requested | 2 | 1000 | 18.059 | 17.000 | 19.500 | 31.300 | 16.800 | 172.500 | 686,649,648 |
| Particles, requested | 3 | 1000 | 18.645 | 17.600 | 18.700 | 25.400 | 17.300 | 251.200 | 665,054,089 |
| Integration ordered, requested | 1 | 1000 | 5.500 | 5.000 | 6.000 | 9.300 | 5.000 | 103.000 | 1,818,115,705 |
| Integration ordered, requested | 2 | 1000 | 5.428 | 5.100 | 6.200 | 6.300 | 5.000 | 105.000 | 1,842,333,131 |
| Integration ordered, requested | 3 | 1000 | 5.317 | 5.100 | 6.000 | 6.400 | 5.000 | 107.300 | 1,880,901,328 |
| Integration disordered, requested | 1 | 1000 | 5.154 | 5.100 | 5.800 | 6.200 | 5.000 | 16.000 | 1,940,090,020 |
| Integration disordered, requested | 2 | 1000 | 9.878 | 9.400 | 10.700 | 14.200 | 9.300 | 87.500 | 1,012,330,182 |
| Integration disordered, requested | 3 | 1000 | 9.515 | 9.400 | 10.000 | 10.600 | 9.300 | 15.300 | 1,051,027,379 |

| Memory category | Particle bytes | Ordered integration bytes | Disordered integration bytes |
| --- | --- | --- | --- |
| Entity slots | 196,608 | 196,608 | 196,608 |
| Dense identities | 131,072 | 131,072 | 262,144 |
| Archetype headers and lookup | 5,280 | 5,280 | 5,280 |
| Typed component capacity | 327,680 | 458,752 | 786,432 |
| Free list | 8,192 | 0 | 0 |
| Inline world and allocator headers | 88 | 88 | 88 |
| Total reserved | 668,920 | 791,800 | 1,250,552 |
| Reserved-unused within total | 268,534 | 311,414 | 769,868 |
| Live payload within total | 200,000 | 280,000 | 280,000 |

No sparse indexes are allocated. The disordered integration setup
retains capacity in the table that lacks Velocity, while the active
integration table holds the same live payload as the ordered case.

### Representative 100,000-entity checks

These cases used two 50-sample repeats after three warm-up samples.
Particles used 12% churn.

| Case | Run | Samples | Mean µs | Median µs | p95 µs | p99 µs | Min µs | Max µs | Logical ops/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Movement, ordered | 1 | 50 | 46.538 | 24.000 | 90.200 | 856.400 | 21.900 | 856.400 | 2,148,781,641 |
| Movement, ordered | 2 | 50 | 29.400 | 27.200 | 29.200 | 155.900 | 23.000 | 155.900 | 3,401,360,544 |
| Integration, disordered | 1 | 50 | 76.972 | 73.350 | 77.900 | 262.600 | 60.500 | 262.600 | 1,299,173,726 |
| Integration, disordered | 2 | 50 | 73.404 | 74.250 | 89.000 | 99.000 | 58.500 | 99.000 | 1,362,323,579 |
| Particles, ordered | 1 | 50 | 219.522 | 208.450 | 254.500 | 504.900 | 192.000 | 504.900 | 564,863,658 |
| Particles, ordered | 2 | 50 | 220.162 | 209.750 | 266.000 | 484.500 | 192.700 | 484.500 | 563,221,628 |

| Scale case | Visits/sample | Spawns/sample | Despawns/sample | Live payload bytes | Reserved bytes |
| --- | --- | --- | --- | --- | --- |
| Movement, ordered | 100,000 | 0 | 0 | 1,600,000 | 4,723,960 |
| Integration, disordered | 100,000 | 0 | 0 | 2,800,000 | 9,966,840 |
| Particles, ordered | 100,000 | 12,000 | 12,000 | 2,000,000 | 5,313,784 |

### Timing investigation and interpretation

Disordered integration initially recorded medians of
5.100, 9.400, 9.400 µs at 10,000 entities,
with identical work, storage estimates and aligned loops across the
three repeats. One same-settings confirmation invocation measured
medians of 5.100, 5.100, 5.100 µs.
It kept the original slow repeats alongside the confirmation.

| Case | Run | Samples | Mean µs | Median µs | p95 µs | p99 µs | Min µs | Max µs | Logical ops/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Integration disordered, confirmation | 1 | 1000 | 5.425 | 5.100 | 5.400 | 6.200 | 5.000 | 230.600 | 1,843,419,913 |
| Integration disordered, confirmation | 2 | 1000 | 5.169 | 5.100 | 5.300 | 6.500 | 5.000 | 65.600 | 1,934,610,176 |
| Integration disordered, confirmation | 3 | 1000 | 5.160 | 5.100 | 6.100 | 6.200 | 5.000 | 7.400 | 1,937,909,383 |

The original 100,000-entity movement run had a 24.000 µs first-repeat
median and a single 856.400 µs maximum, which heavily affects a 50-sample
mean. Its second-repeat median was 27.200 µs. The 1,000-entity stale
case also varied by setup despite rejecting stale generations before
table access. The larger stale runs had overlapping times. These
short runs leave the causes of the spikes and bimodality unresolved.
The unchanged logical counts and constant capacities across matching
repeats rule out extra entities or changing storage reserves within those
observations. They do not diagnose CPU frequency, scheduling, or cache
placement.

Large structural edits are a separate cost from dense iteration.
For the 10,000-entity large-payload case, both layouts applied 10,000
inserts and removals, retaining 1,360,000 live payload bytes. The
ordered runs reserved 2,561,848 bytes and the
disordered runs reserved 4,790,072 bytes. The disordered
recipe temporarily removes Position for setup, leaving additional table
capacity. Each marker transition moves the existing payload, even
though the marker itself has zero value bytes.

The owner reported that their independent measurements did not reproduce
the original sparse-set ordered/disordered integration anomaly. These
archetype-only results preserve their own observed spread. Controlled
cross-candidate evaluation and machine-controls experiments belong to
007A.3.
