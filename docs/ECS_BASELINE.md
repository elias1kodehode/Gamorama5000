# Production ECS baseline

Assignment 007B.5 starts at `4cb3b0c5d2ab6591c878b715f313c6028020f504`
with the sandbox integration, diagnostic API and measurement sources in
the working tree. Measurements used an i9-12900KF, Windows x86-64 build
26300, Rust 1.100.1 and LLVM 23.1.5. Processes inherited affinity,
priority and power settings. These are local observations. Machine load
and scheduling were not isolated.

## Production reproduction

```powershell
cargo test --offline --locked -p gamorama5000-sandbox ecs_demo::simulation
cargo test --offline --locked -p gamorama5000-engine ecs::world::tests::diagnostics
cargo test --offline --locked --release -p gamorama5000-sandbox ecs_demo::simulation::observations::production_observations -- --ignored --nocapture
```

Each timed group records five batches, excluding initialization,
verification and printing. Where appropriate, unused results are passed
through `black_box`, a compiler barrier for benchmark inputs or outputs.
Dense traversal warms for eight steps in each freshly built world and
times 1,024, 102 or 10 steps at 1k, 10k or 100k rows. The simulation and
traversal use a fixed delta of 1/64 s for reproducibility. Traversal divides
elapsed time by row visits. Values below are median [min–max].

| Dense query | Rows | Encountered / populated / matching tables | ns per row |
| --- | ---: | ---: | ---: |
| Movement | 1,000 | 1 / 1 / 1 | 0.14 [0.14–0.14] |
| Movement | 10,000 | 1 / 1 / 1 | 0.15 [0.15–0.18] |
| Movement | 100,000 | 1 / 1 / 1 | 0.25 [0.24–0.41] |
| Movement, fragmented | 10,000 | 18 / 17 / 16 | 0.21 [0.19–0.26] |
| Movement, fragmented | 10,000 | 66 / 65 / 64 | 0.27 [0.26–0.27] |
| Movement and handle comparison | 10,000 | 1 / 1 / 1 | 0.31 [0.31–0.43] |
| Four-column integration | 10,000 | 1 / 1 / 1 | 0.38 [0.38–0.47] |

Fragmented fixtures have real marker signatures plus a populated
nonmatching table and a retained empty table. The handle workload
compares each entity with a fixed pivot and verifies one match per
step. Dense position checksums at 10k are 145880683157065728 for movement
and 679682411967575678 for integration. Checksums are checked against
independent scalar arithmetic. Extra per-table setup and the pivot
comparison change the measured cost. The timings do not isolate type
resolution, handle creation or identity traffic individually.

Rotating point access uses 10,000 handles in a deterministic permutation,
with a different start per trial. All old slots have been recycled.
A 512-read warm-up precedes each batch. Each measured category performs
10,000 operations. The checksum is 49995000 for both valid reads and
previous values from replacement. All absence and stale checks matched.

| Point operation | ns per operation |
| --- | ---: |
| Present registered value | 14.43 [14.29–23.77] |
| Absent registered component | 12.84 [12.71–15.58] |
| Prior generation | 3.13 [3.01–3.37] |
| Replace existing value | 16.39 [16.26–42.06] |

In migration, insert a `u32` into 5,000 rows and then remove it. Each
row also holds a shared `u64` or 1 KiB array, verified after both passes.
One untimed trial preceded five cold/retained pairs. The cold path
creates and fills its destination. The retained path reuses both table
capacities after the first pair of edits. The checksums are 12497500
and 1599680000 for the small and large payloads respectively.

| Migration | Cold ns/op | Retained ns/op |
| --- | ---: | ---: |
| Small shared payload | 84.68 [79.79–90.68] | 78.57 [78.32–88.38] |
| 1 KiB shared payload | 379.93 [362.68–448.90] | 168.64 [142.00–180.50] |

Lifecycle batches spawn or despawn 10,000 entities holding a `u64`.
The direct path collects the IDs in a reserved vector. The deferred
path includes enqueue, report construction and flush. Extracting IDs
from the retained report happens afterward. The first spawn includes
table and slot growth, and the first despawn includes scratch/free-list
growth. The second pair reuses capacities. A warm-up pair precedes five
trials per path, alternating which path runs first. All spawn checksums
were 49995000 and all despawn batches finished at zero live rows.

| Lifecycle | Cold ns/op | Retained ns/op |
| --- | ---: | ---: |
| Direct spawn | 62.81 [60.96–75.26] | 48.51 [48.05–53.03] |
| Deferred spawn | 107.19 [100.23–115.75] | 84.57 [84.06–97.58] |
| Direct despawn | 19.14 [18.79–22.62] | 18.73 [18.42–23.08] |
| Deferred despawn | 37.62 [34.91–45.31] | 31.48 [31.35–31.54] |

The headless application runs the exact sandbox simulation, including
movement, aging, half-life marker inserts, expired row destruction and
replacement spawns. Each repetition uses the same seed and 64 warm-up
steps followed by 256 measured steps. Churn is the count of despawns
divided by target population and four measured simulation seconds.
Spawns match despawns, and one marker migration per replacement was
observed over this interval. Whole step times include report inspection.
Flush is a subphase and includes report creation. No drawing occurs.

| Population | Lifetime | Churn / sim second | Each of spawn, despawn, migration | Whole µs/step | Flush median µs/step | Final checksum |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 2 s | 50% | 2,000 | 10.12 [9.95–10.33] | 2.74 | 7777155804788866181 |
| 1,000 | 8 s | 12.5% | 500 | 7.78 [7.70–24.31] | 0.75 | 16390607018832096116 |
| 10,000 | 2 s | 50% | 20,000 | 101.98 [99.94–102.99] | 25.83 | 6985697484891949025 |
| 10,000 | 8 s | 12.5% | 5,000 | 77.50 [75.50–79.48] | 7.14 | 2144922671430758065 |

### Retention

The retention sequence starts with registered types in an empty world.
It fills the normal signature, migrates the entire cohort into the
bright signature, then exercises expiration and reuse before shrinking
the target to 1,000. The snapshot measures backing capacity. The live
payload drops on contraction while reserved row storage persists.

| Stage | Live | Allocated slots | Populated / empty tables | Live inline B | Reserved inline B | Scratch payload B | Estimated total B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Empty | 0 | 0 | 0 / 0 | 0 | 0 | 0 | 448 |
| Growth | 10,000 | 10,000 | 1 / 0 | 280,000 | 458,752 | 0 | 852,896 |
| Expansion | 10,000 | 10,000 | 1 / 1 | 280,000 | 917,504 | 0 | 1,442,960 |
| Churn | 10,000 | 10,000 | 1 / 1 | 280,000 | 917,504 | 112 | 1,508,828 |
| Contraction | 1,000 | 10,000 | 1 / 1 | 28,000 | 917,504 | 112 | 1,508,828 |

Raw production timings and snapshots are in `evidence/007b5/production.txt`.
The ZST marker adds no inline bytes. Reserved totals exclude allocator
bookkeeping, map buckets, component-owned heap allocations and graphics
resources. [Diagnostics semantics](ECS_ARCHITECTURE.md#capacity-diagnostics-and-extension)

## Paired experimental comparison

The standalone adapter links both workspace libraries without adding a
Cargo dependency or editing the prototype. The Windows PowerShell
commands below use the Cargo rustdoc link arguments from the current
build. Run from the workspace root as in the original measurement.

```powershell
$out = 'target/007b5'
New-Item -ItemType Directory -Force $out | Out-Null
cargo build --offline --locked --release -p gamorama5000-ecs-experiment
cargo test --offline --locked --release -p gamorama5000-engine --doc -vv 2>&1 |
    ForEach-Object { $_.ToString() } | Set-Content "$out/engine-link.txt"
$line = Get-Content "$out/engine-link.txt" |
    Where-Object { $_ -match 'rustdoc\.exe .*--test .*--extern gamorama5000_engine=' } |
    Select-Object -Last 1
$engine = [regex]::Match($line, '--extern gamorama5000_engine=(\S+\.rlib)').Groups[1].Value
$search = foreach ($m in [regex]::Matches($line, '-L ((?:dependency|native)=\S+)')) {
    '-L'
    $m.Groups[1].Value
}
rustc --edition 2024 -C opt-level=3 -D warnings --extern "gamorama5000_engine=$engine" --extern "gamorama5000_ecs_experiment=target/release/libgamorama5000_ecs_experiment.rlib" @search sandbox/tools/ecs_comparison.rs -o "$out/ecs-comparison.exe"
& "$out/ecs-comparison.exe" | Tee-Object "$out/comparison.txt"
& "$out/ecs-comparison.exe" | Tee-Object "$out/comparison-repeat.txt"
```

The same experimental component types, initial values, arithmetic and
one matching signature are used on both sides. Warm-up is 32 steps,
followed by 4,096, 409 or 40 steps at 1k, 10k or 100k rows. Five trials in
each of two runs alternate execution order. Setup and comparison stay
outside timing. The adapter checks counts and compares every final
position and velocity with the scalar reference. Prototype kernels use
fixed schema columns. Production uses public generic query validation
and binding. The callbacks ignore handles in this comparison. The
adapter measures dense arithmetic only, with its own small reproducible
fixture. Prototype point and structural benchmarks have different public
validation and reporting boundaries. Compare those work types through
the independent production baseline above.

| Kernel | Rows | Production ns/row | Prototype ns/row | Verified checksum |
| --- | ---: | ---: | ---: | ---: |
| Movement | 1,000 | 0.165 [0.152–0.238] | 0.136 [0.130–0.169] | 17506761666876801024 |
| Movement | 10,000 | 0.150 [0.145–0.178] | 0.146 [0.144–0.149] | 13612276082404820992 |
| Movement | 100,000 | 0.273 [0.216–0.297] | 0.236 [0.220–0.286] | 161515025499095040 |
| Integration | 10,000 | 5.499 [5.381–5.681] | 0.548 [0.507–0.627] | 1459705026683394240 |

Movement retained similar traversal throughput for these cases.
Integration had a repeatable slowdown in the paired build. Its
generated loop stored both velocity coordinates separately, then issued
a combined velocity load before updating position. A diagnostic-only
callback in `evidence/007b5/adapter-pair-diagnostic.rs` kept both results
in locals through the position update and then stored velocity. The
same checked kernel took about 0.39 ns per row in that run with matching
values. Separately, the sandbox observer's four-column case measured
0.38 ns per row, which also shows sensitivity to compilation context.
Partial store forwarding and optimization of typed slice loops are
plausible areas to investigate. CPU counters were not collected, so
the exact hardware cause remains unverified. A focused code-generation
study with representative application callbacks would be more useful
than a storage redesign based on this one result. The engine query and
prototype remain as they were. Raw variants and assembly are preserved
under `evidence/007b5/`.

## Windows native evidence

The Release profiling build launched on an RTX 5070 with Vulkan.
Targeted window captures show blue squares and gold triangles at
different positions between frames, a resized client at 964 × 581,
and particles after minimize/restore. The window began at 1280 × 720.
Console logs recorded successful presentations and continuous lifecycle
changes, including a summary with 504 spawns, 504 despawns and 500
migrations at 1,000 live entities. The default camera, primitive and
sprite modes each displayed their expected scene. All four modes
closed via the normal window request with exit code 0.

Windows refused foreground activation for the automation. Targeted key
messages did not produce observed input effects. Native pause, reset,
camera movement, population controls and the 50,000 preset remain for
the owner smoke check. The underlying simulation controls were tested
headlessly. The renderer measurements were CPU times on a paced run.
They do not measure GPU execution or peak render throughput.
[Launch commands and controls](../README.md#ecs-particle-sandbox)
