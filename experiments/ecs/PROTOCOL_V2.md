# ECS comparison protocol 2

Assignment 007A.3A introduces an opt-in experimental protocol. Published
preliminary results in [SPARSE_SET.md](SPARSE_SET.md) and
[ARCHETYPE.md](ARCHETYPE.md) use [protocol 1](PROTOCOL.md). Historical
commands, workload definitions, default CLI behavior and CSV format remain
available. Use `--protocol 2` to produce new results. The
[evaluation plan](EVALUATION_PLAN.md) awaits project-owner approval.

## Comparability

Pair candidates on the exact protocol, experiment executable, workload,
seed, entity count, layout, workload options, warm-up steps, fixed measured
steps, and machine condition. Both use the same logical population, steps
and shared components. Each runs kernels using its native storage. Record
setup separately and keep the reference, correctness checks, memory scans
and output outside sample timers. Use capacity-derived memory accounting
and retain all observations, including slow samples and failed launches.

| Version 2 change | Reason | Applicability |
| --- | --- | --- |
| Explicit protocol and variant labels | Keep historical workloads and formats identifiable | Version 2 export only |
| Up to 100,000 individual measured steps per repeat | Reach a longer active window on fast cases | Version 2 only. Protocol 1 retains its 10,000-step cap |
| Configurable longer initial checks and bounded post-run replay | Verify substantially evolved state and expose coverage limits | Version 2 timing runs |
| Optional raw sample export and total logical work | Preserve outliers and show actual completed work | Version 2 timing runs |
| Expanded deterministic workloads and untimed retention checkpoints | Measure distinct query, structural and storage behaviors | New workloads only |
| Alternating Windows runner and affinity readback | Record conditions and reduce ordering bias | Runs launched by the runner |

## Timing and verification

`Instant` surrounds exactly one scenario step. Native kernel execution,
selection from prepared input, logical access, structural operations and
population restoration are inside. Setup prepares the recipe, input
lists and starting world. Setup, warm-up, work-count checks, reference
replay and reporting are outside the timer. Measurement wall time includes
time checks and sample bookkeeping. Active time is the sum of timed steps.
Per-step timer and harness costs matter when a step is very short. The
harness does not batch timings and preserves the boundaries for the
original workloads. Use fixed iterations for matched comparisons.
Duration limits of 25 ms through 30 s are checked between samples.

Each repeat reports sample count, mean, median, p95, p99, min, max, setup,
active and wall time, work per sample and in total, operations per second
and memory. The rate divides measured operations by active time.
Percentiles use nearest rank and the median averages the two middle
values for even counts. A launch can contain multiple fresh repeats,
each with its own summary row. Keep valid extreme samples and compare
complete repeats and their distributions.

The protocol 2 summary extends the protocol 1 columns with
`protocol_version`, `workload_variant`, `measurement_mode`,
`machine_control`, `sample_limit`, requested and achieved verification
coverage, replay step counts, signature and access-trace descriptors,
affected percentage, and `total_*` work counters. The retention
diagnostic has a separate CSV with one row per checkpoint.

`--samples-csv PATH` writes an optional row per measured step after
measurement. The runner enables it with `-ExportSamples` for timed
cases. Fields are `protocol_version`, `measurement_mode`,
`implementation`, `workload`, `workload_variant`, `layout`, `seed`,
`entities`, `machine_control`, `repeat`, `sample`, and `elapsed_ns`.
Repeat and sample indices start at one. Rows follow acquisition order
and cover measured steps. Keep the file alongside its own summary
and launch metadata to identify the full configuration.

The lifecycle check runs before timing. `--verify-steps` accepts 0 to
1,000 steps and defaults to 20. At populations up to 100,000, preflight
compares the initial snapshot and up to the requested number of steps,
subject to 1,000,000 entity-snapshots. For population `n`, it compares
at most `floor(1,000,000 / n) - 1` steps after the initial snapshot.
Requesting zero still compares the initial snapshot. When the budget
clips the request, the report labels it `reduced-full-state`. Above
100,000 entities it reports `lifecycle-only` and skips scenario
snapshots.

Every completed warm-up and measured step checks logical operation
counts. After each timed repeat, the verifier replays the completed
warm-up and measured steps in an independently initialized reference
world if the population is at most 100,000 and
`entities × (completed warm-up + completed measured steps)` is at
most 20,000,000. It checks the step checksums and compares the actual
measured world's final live entities, component values and query
membership. Native handles are compared via logical IDs. Float
comparison uses the original absolute-plus-relative tolerance.
The lifecycle probe exercises out-of-range and retired handles.
Structural and recycling workloads check their native outcomes.

Above either replay bound the report records `skipped` and the reason,
with zero replayed steps. A summary row reports `passed` when the
requested preflight scope and final replay both pass. A curtailed
preflight or skipped replay yields `reduced-coverage` and retains the
specific status fields. A discrepancy blocks conclusions. Use full
verification at an affordable representative scale and supplemental
checks for larger configurations. The reference also offers diagnostic
timing and memory estimates.

## New cases

| Family | Configuration and sample boundary |
| --- | --- |
| `fragmentation` | Request 1 to 256 signatures with `--signatures` (default 32) and 0% to 100% matching with `--active-percent`. A seeded recipe uses the eleven-component schema. Native Movement runs once. |
| `structural-batch` | Add Marker to every selected row, then remove it from every selected row. The fixed seeded selection rounds `--affected-percent` up to an entity count. The default is 10%. Existing payload is Position alone or Position plus the 128-byte LargePayload. The full cycle has one timer and separate addition and removal counts. |
| `mixed-gameplay` | Use the five gameplay roles. A step runs the native Gameplay kernel, reads positions, adds and removes temporary InverseMass, and recycles selected logical IDs. Reads, edits and recycling each act on the count from rounding `--churn-percent` up. The default is 10%. |
| `random` with `--trace-lanes` | Retain hit, absent and stale semantics. Generate 1 to 64 lists, each with as many indices as the population, bounded by 4,000,000 total indices. Replay one lane per step and wrap. Lane one is the original repeated list. |
| `retention` | A separate untimed diagnostic grows, changes signatures, recycles live rows, contracts and transitions again. Six checkpoints verify logical state and distinguish populated from historically encountered signatures. |

Fragmentation rounds the matching entity count down. It divides
signature capacity proportionally between matching and nonmatching
populations and limits each group to signatures it can populate. A
mixed population needs at least two signatures, even when one is
requested. The report includes actual populated signatures, matching
signatures and entities, encountered logical signatures, and live
payload. Disordered setup temporarily omits Velocity where present,
which can increase the encountered count.

Mixed gameplay uses a fixed population and three rotating selections
from one pregenerated logical-ID permutation. Each window starts
roughly a third of the population from the previous window and moves
by the churn count at each step. The windows may overlap. The native
kernel moves and updates health for matching player and enemy roles.
Point reads contribute a checksum. Temporary component edits restore
membership, and respawns reset values to prebuilt rows with the same
logical role. The workload models a mixture of ECS operations and uses
fixed rates, role templates and synthetic access patterns.

### Retention checkpoints

`--entities` is the peak (up to 100,000). The initial population is one
quarter of peak, rounded down with a minimum of one. Growth fills the
population to peak. Five rounds widen the range of Position-based
signatures from two to 32 by adding or removing Velocity, Force, Health,
Marker and LargePayload. Four rounds recycle a seeded contiguous range of
logical rows, restoring each row's bundle. Contraction retires all but
one eighth of peak, with a minimum of one. The final phase narrows the
available combinations again. Operation counts in the CSV are cumulative.
Each snapshot compares every live component, every query, and logical
live payload/count. Every retirement exercises stale-handle rejection
and the recycling rounds repeat the check after replacement.

The candidate's `Memory` report supplies reserved, reserved-unused,
entity metadata, sparse/dense indices, archetype metadata, component
capacity, free-list and auxiliary bytes. Population and live payload
are also recorded. These estimates exclude allocator and process
overhead. Encountered signatures include intermediate logical membership
after individual edits. They describe the workload. The public contract
reports bytes per existing architecture category, so this diagnostic
cannot count retained empty tables or identify how many slots in a
particular sparse range are unused.

## Windows procedure

Run a release build on a lightly loaded machine and retain metadata
for each condition. The runner builds the package once before the
measurement series, then processes cases sequentially. It alternates
candidate order between planned launches. Use a new output directory
for each condition. Optional reference runs follow each candidate pair.
Keep machine-wide settings as they are.

```powershell
.\experiments\ecs\run-benchmarks.ps1 -Preset Smoke -IncludeReference -ExportSamples
.\experiments\ecs\run-benchmarks.ps1 -Preset Smoke -AffinityMask 0x1
.\experiments\ecs\run-benchmarks.ps1 -Preset Evaluation -PlanOnly
.\experiments\ecs\run-benchmarks.ps1 -ConfigPath .\experiments\ecs\benchmark-evaluation.example.json -PlanOnly
.\experiments\ecs\run-benchmarks.ps1 -ResumeDirectory <existing-run-directory>
```

Launch the runner from 64-bit PowerShell on Windows. Smoke is the
default preset. It uses two passes, both layouts of 1,000-entity
integration and two repeats per launch. Evaluation loads the example
JSON. Pass `-ConfigPath` with a custom JSON file to choose cases.
`-PlanOnly` prints the plan without building or launching an executable.
`-SelfTest` exercises runner planning without launching a benchmark.
[Example configuration](benchmark-evaluation.example.json)

The JSON has a positive integer `passes` and a `cases` array. Each case
has a unique `name` of up to 64 letters, digits, hyphens or underscores,
starting with a letter or digit, and an `arguments` array of alternating
option and value strings. Put the family, entity count, seed, layout,
workload controls, warm-up, measurement limit, repeats and verification
steps in `arguments` as applicable. Use one case per parameter tuple.
For an untimed retention case, omit layout, timing and verification
options. The runner supplies the implementation, protocol, start gate,
machine-control tag and output paths. Leave those options and help or
component-layout inspection out of the JSON. `-IncludeReference`
appends the reference launch to each case. Candidate order alternates
by pass and case position. `--repeats` controls fresh repeats inside a
single launch. `passes` controls how many launches each case receives.

The session root defaults to `target/ecs-benchmarks`. `-OutputRoot`
chooses a different root. Each new session uses
`cargo build --locked --release` for the host target. It saves the
executable copy and SHA-256, Cargo output in `build.txt`,
the plan and metadata in `manifest.json`, and one invocation record
each time the runner starts or resumes. Each case/implementation/pass
has a numbered run directory and each retry gets a distinct attempt
directory. An attempt records the exact argument list and launch order,
child identity and affinity, result, raw stdout/stderr, summary CSV and
optional sample CSV. `-TimeoutSeconds` defaults to 600 seconds for each
child after gate release and accepts 1 to 3,600 seconds.

Resume requires a saved protocol 2 manifest and executable. It uses
the saved plan and output settings, checks the SHA-256, and skips a
planned launch only when
an attempt has a completed result with exit code 0 and its expected
export files. A
retry reruns the whole child invocation, including its internal repeats.
Failed or partial attempts remain alongside the retry. Resume rejects
preset, case file, output root, affinity, reference and export overrides.
You can set a different process timeout. If a prior attempt's recorded
child is still running, the runner stops before starting benchmarks.
Check the new invocation's machine metadata and read-back control
before combining resumed and earlier results.

The executed command, launch order, toolchain, build target, profile,
executable identity, source revision and dirty state, OS, CPU, power plan
and child affinity belong with every result. Missing metadata is
identified as unavailable. In a controlled condition the runner sets
affinity on its own benchmark child and reads it back **before** releasing
the start gate. Unrestricted mode leaves the inherited mask in place.
The benchmark CLI's `--machine-control` value is a report label.
An affinity mask identifies eligible logical processors. A single-bit
example is a reproducibility control and requires a valid bit on the
current machine. Core type requires trusted CPU-set topology, including
the group-relative processor index and efficiency class. Do not infer
core type from a bit number. [Microsoft's ProcessorAffinity documentation](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.processoraffinity?view=netframework-4.8.1) ·
[Windows CPU-set topology](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-system_cpu_set_information)

Temperature, system load, frequency, timer granularity and scheduler state
can still affect timings. Controlled and unrestricted measurements are
separate conditions. The procedure does not identify a cause merely
because affinity changes a distribution. The process mask procedure
targets ordinary single-processor-group comparisons. Multi-group machines
require a group-aware control design.
[Windows processor groups](https://learn.microsoft.com/en-us/windows/win32/procthread/processor-groups)

### Invalid, interrupted and unmatched cases

- A nonzero child exit, affinity mismatch, a gate timeout, or a missing
  expected export invalidates the timed attempt. Keep its command and logs.
- An interrupted attempt remains incomplete even if an export exists.
  Resume replays that launch using the same plan and executable.
- A correctness or work-count mismatch blocks the affected comparison.
  A coverage limit means the omitted check is outstanding.
- Separate unmatched machine settings, executable identities, limits or
  options. A duration run at the sample cap is a capped observation. Keep
  its work and elapsed time and avoid pairing it as a full duration window.
- External disturbances may invalidate a repeat if the reason is recorded.
  Keep the raw repeat and record any replacement separately. Long-tail
  values alone do not invalidate a repeat.

Keep raw series under the ignored Cargo `target/` directory unless
explicitly selecting documented evidence for the repository.
