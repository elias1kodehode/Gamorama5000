# Gamorama5000 ECS experiment

This package provides the shared contract, seeded workloads, reference
model, verification and measurements for the ECS architecture experiment
and its proposed final evaluation. It is an independent workspace
member with no dependencies.

[Historical protocol 1](PROTOCOL.md) · [Comparison protocol 2](PROTOCOL_V2.md) ·
[Evaluation plan](EVALUATION_PLAN.md) · [Controlled evaluation results](EVALUATION_RESULTS.md)

The CLI selects `reference`, `sparse-set` or `archetype` with
`--implementation`. The default is `reference`.
[Sparse-set design and release verification](SPARSE_SET.md) ·
[Archetype design and release verification](ARCHETYPE.md)

## Quick checks

```powershell
cargo test -p gamorama5000-ecs-experiment
cargo run --release -p gamorama5000-ecs-experiment -- --component-layouts
cargo run --release -p gamorama5000-ecs-experiment -- --family gameplay --entities 1000 --layout disordered --warmup 3 --iterations 20 --repeats 2 --csv target/ecs-gameplay.csv
cargo run --release -p gamorama5000-ecs-experiment -- --family particles --entities 1000 --churn-percent 12 --warmup 3 --seconds 0.05 --repeats 2
```

Use a fresh CSV path per invocation. `--help` describes all arguments.
The default is a quick 1,000-entity movement case. Use 1,000, 10,000,
100,000 and 1,000,000 as the intended comparison sizes. Increase size
gradually and use short iteration limits at larger sizes. A complete
correctness check holds two worlds at once. The reference reserves space
for its full optional component row in every slot. The commands above
use protocol 1 and its 10,000-sample cap. Select `--protocol 2` for
expanded workloads, bounded final-state verification, optional sample
exports and up to 100,000 samples per repeat.

Try the Windows runner or inspect its larger preset without launching it.

```powershell
.\experiments\ecs\run-benchmarks.ps1 -Preset Smoke -IncludeReference
.\experiments\ecs\run-benchmarks.ps1 -Preset Evaluation -PlanOnly
```

Use the protocol 2 procedure to set up process affinity, resume a
session, export raw samples, or provide your own JSON case list.
[Windows runner](PROTOCOL_V2.md#windows-procedure)

## Protocol 2 CLI examples

The new workload families are `fragmentation`, `structural-batch`,
`mixed-gameplay`, and the untimed `retention` diagnostic. The
`random` workload can also rotate pregenerated access lanes. The
following commands select small fragmentation and retention cases.

```powershell
$tag = Get-Date -Format 'yyyyMMdd-HHmmss-fff'
cargo run --release -p gamorama5000-ecs-experiment -- --protocol 2 --implementation sparse-set --family fragmentation --entities 1000 --signatures 32 --active-percent 5 --warmup 3 --iterations 100 --repeats 1 --csv "target/ecs-fragmentation-$tag.csv" --samples-csv "target/ecs-fragmentation-$tag-samples.csv"
cargo run --release -p gamorama5000-ecs-experiment -- --protocol 2 --implementation archetype --family retention --entities 1000 --churn-percent 10 --csv "target/ecs-retention-$tag.csv"
```

For controlled comparisons, pair the exact options and executable with
the other candidate through the runner. The summary records actual
preflight and replay coverage for each timed repeat. A skipped check
has a reason in the report.
[Workload definitions and verification limits](PROTOCOL_V2.md)

## Entity and component contract

`Entity` contains a 32-bit index and 32-bit generation scoped to one
world. Handle bits can coincide in separate worlds. Keep each handle
with its issuing world. Fresh slots start at generation zero. A successful
despawn clears all components and advances the generation immediately.
Reuse a free slot before allocating a new one. Allocation order among
free slots is implementation-defined. Despawning at maximum generation
retires the slot permanently. Stale and out-of-range handles are invalid.
Double despawn returns false and has no effect.

Inserting a component adds it or replaces the existing component of that
type, returning the prior value. Removal returns the removed value or
`None` if it was absent. Both mutations return `InvalidEntity` for an
invalid handle. `get` returns `None` for invalid entities and absent
components. `modify` edits a present value, returns false for absence,
and rejects type changes. Batch spawn and despawn report successful
operation counts. On index exhaustion, spawn returns `None`.

`Components` is a setup bundle. `Component` is a tagged value for point
access. Each candidate owns its storage. `World::for_each_match` exposes
membership for correctness, and `World::execute` lets each candidate
run a kernel over native storage. The methods use generic callbacks or
static dispatch. Multi-component kernels need no per-entity point
lookup to satisfy the contract. Iteration order is unspecified.

### Shared schema on Windows x86-64

| Component | Contents | Size in bytes | Alignment in bytes |
| --- | --- | ---: | ---: |
| Position | Two coordinates, `f32` | 8 | 4 |
| Velocity | Two rates, `f32` | 8 | 4 |
| Force | Two force values, `f32` | 8 | 4 |
| InverseMass | `f32` | 4 | 4 |
| Lifetime | Remaining ticks, `u32` | 4 | 4 |
| Health | `u32` | 4 | 4 |
| Radius | `f32` | 4 | 4 |
| Sprite | Image ID and layer, `u16` and `i16` | 4 | 2 |
| Gameplay | Faction and score, two `u16` values | 4 | 2 |
| Marker | Presence flag, zero-sized | 0 | 1 |
| LargePayload | Sixteen `u64` values | 128 | 8 |

Use `--component-layouts` on the target build. The setup bundle and
tagged union have different storage sizes from the individual payloads.

## Protocol 1 workloads

| CLI family | Sample behavior |
| --- | --- |
| `movement` | Add velocity × 1/64 to every position. |
| `integration` | Apply force × inverse mass × 1/64 to velocity, then integrate position using the new velocity. |
| `gameplay` | Cycle player, enemy, projectile, pickup, and scenery profiles. Move and saturating-decrement health for entities with position, velocity, health and gameplay data. |
| `sparse` | Give every entity Position. Distribute Velocity periodically at `--active-percent`, rounded down over the population. |
| `particles` | Integrate movement and decrement lifetime. Recycle a fixed short-lived prefix in batches. The remaining particles stay alive within the supported window. |
| `structural` | Add and remove Marker on each entity. Use `--payload large` for a 128-byte component already present. |
| `random` | Use a seeded point-access list. Hit edits Position, absent reads missing Velocity, and stale tries Position on a replaced handle. |
| `lifecycle` | Despawn and respawn an empty prefix in batches at `--churn-percent`. |
| `single` | Traverse Position and sum its packed float bits modulo 2⁶⁴. |

SplitMix64 uses wrapping integer arithmetic. Per-entity inputs depend
on seed and logical index. The shuffled insertion order and point-access
list use separate derived seeds. The random list contains one index per
entity and is replayed each sample. Stale probes use up to 1,024 retired
handles from setup. Particle and lifecycle churn round up and create the
same number of entities as they destroy. New particle rows are identical
within a batch. Their handles map to recycled logical IDs so native
expiration and allocation order can vary.

The ordered setup spawns complete rows in logical order. Disordered
setup delays insertion of Velocity for movement-like families and
Position for the other nonempty families, inserts that component in
seeded shuffled order, then removes and reinserts it for every fifth
logical entity where present. The logical final state is equivalent.
Empty lifecycle entities have no component ordering to perturb.

## Reference, correctness and reports

The reference uses a vector of optional full rows and a LIFO free list.
The row is easy to inspect and directly supports membership predicates.
The comparison uses logical IDs to read every live component and
canonicalize every query into membership flags. Queried entities must
map back to distinct live IDs. Floating-point components use
`1e-6 + 1e-5 × max(abs(a), abs(b))` per axis, and nonfinite values fail.
Other values compare exactly. Checksums supplement direct state checks
and expose read-only work.

Under protocol 1, a seeded 256-operation lifecycle probe and three full
workload steps must pass before any timed repeats. Fresh repeats build new worlds,
execute untimed warm-up samples, and then time sample bodies using
`Instant`. Setup wall time includes recipe generation and initialization.
The timed samples include only the operations described above, including
population restoration for churn workloads. Input lists, correctness
comparisons, result aggregation, and output are outside sample timers.
Warm-up changes values where the workload naturally evolves. Counts
are checked after each sample. Each successful kernel match, point
lookup/write, insertion/removal, and spawn/despawn contributes one
operation to the reported rate. Hits are also recorded separately.

CSV uses one row per repeat with a header, escaped text fields, and
human-readable output alongside it. All durations ending in `_ms` are
milliseconds. Median averages the middle pair when even. Percentiles
use nearest rank `ceil(p × count)`. Throughput divides the total logical
operations by the sum of timed sample durations. Measurement wall time
also includes clock checks and sample bookkeeping. Build labels follow
Cargo's default debug and release profiles via the debug-assertions flag.
CPU identification is read from the environment when available.

The reference's reserved bytes are a capacity estimate. It splits
co-located slot data into entity metadata and storage for full optional
component rows, and includes reserved free-list entries and inline
world/vector headers. Live payload sums sizes of present components.
Reserved-unused includes storage not occupied by live payload, unused
slot metadata beyond the current slot length, and unused free-list
capacity. These values describe the reference's structure, excluding
the harness tables, allocator rounding and process memory.
[Memory accounting rules](PROTOCOL.md#memory-accounting)

## Protocol 1 reference smoke results

Release measurements on Windows x86-64 used seed 12345, Rust 1.100.1
and an Intel Core i9-12900KF with 24 logical CPUs. Each invocation ran
the lifecycle probe and verified full logical state and query membership
through three workload steps before timing.

| Case | Repeat | Samples | Mean ms | Median ms | p95 ms | p99 ms | Min ms | Max ms | Ops/s | Reserved bytes | Payload bytes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| gameplay | 1 | 20 | 0.001910 | 0.001900 | 0.002000 | 0.002000 | 0.001800 | 0.002000 | 209,424,084 | 237,616 | 23,200 |
| gameplay | 2 | 20 | 0.002015 | 0.002000 | 0.002100 | 0.002100 | 0.001900 | 0.002100 | 198,511,166 | 237,616 | 23,200 |
| particles-deadline | 1 | 7369 | 0.003342 | 0.003300 | 0.003600 | 0.003700 | 0.003200 | 0.075400 | 371,023,226 | 238,128 | 20,000 |
| particles-deadline | 2 | 7383 | 0.003322 | 0.003200 | 0.003500 | 0.003700 | 0.003200 | 0.079700 | 373,255,814 | 238,128 | 20,000 |
| particles | 1 | 10000 | 0.003366 | 0.003300 | 0.003500 | 0.004100 | 0.003200 | 0.165600 | 368,435,753 | 238,128 | 20,000 |
| particles | 2 | 10000 | 0.003267 | 0.003200 | 0.003300 | 0.003500 | 0.003200 | 0.048400 | 379,541,489 | 238,128 | 20,000 |
| structural-large | 1 | 8 | 0.046888 | 0.047150 | 0.048200 | 0.048200 | 0.044700 | 0.048200 | 426,552,919 | 3,801,136 | 1,360,000 |
| structural-large | 2 | 8 | 0.052125 | 0.052500 | 0.053100 | 0.053100 | 0.049000 | 0.053100 | 383,693,046 | 3,801,136 | 1,360,000 |

Gameplay used 1,000 entities in disordered layout and visited exactly
400 matches per sample. Particles used 1,000 entities, with exactly
120 successful spawns and despawns and 1,000 visits per sample.
The `particles-deadline` run requested 25 ms and stopped after
25.000 and 25.002 ms of measured wall time. The 50 ms particle run
hit the 10,000-sample cap in both repeats after 34.183 and 33.241 ms.
The 10,000-entity large structural case performed 10,000 insertions
and 10,000 removals per sample and restored component presence each
time. All runs retained the requested live populations.

The timings demonstrate measurement and reporting only. Very short
samples and few repeats are sensitive to clock and scheduler variation.
The reference's capacity estimates apply to the reference's row layout.
The 1,000,000-entity setting was checked in the parser and the full
benchmark matrix is deferred to the later evaluation. CSVs and logs
are in ignored `evidence/007a0/`.

## Protocol 2 Windows smoke results

Assignment 007A.3A verified 75 sequential launches across the runner
preset, the two integration conditions and the expanded workloads.
The 138 timed repeats passed measured-world replay, and 36 retention
checkpoint rows passed their untimed comparisons. Matched cases
agreed on logical work and live payload. The controlled series read
back process mask `0x1` before the gate. Unrestricted children
inherited `0xFFFFFF`. The logical processor's core type was unavailable.

10k-entity integration still showed run-to-run and tail variation. The
controlled disordered archetype medians were 6.2–6.4 µs, and one
step took 8.54 ms. The controlled ordered sparse-set medians spanned
17.0–26.3 µs. Keep these samples when reviewing the distribution.
The controls do not identify the cause of variation.

The raw sessions, per-step sample files and metadata are under ignored
`evidence/007a3a/`. The proposed plan uses those runs to budget future
case sizes and verification coverage.
[Proposed final evaluation plan](EVALUATION_PLAN.md)
