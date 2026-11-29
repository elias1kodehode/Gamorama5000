# Proposed final ECS evaluation

Assignment 007A.3B requires owner approval of this plan. This matrix
samples distinct trade-offs without taking the Cartesian product of
parameters. All measurements use the approved protocol 2 setup and a
recorded release executable. Existing protocol 1 measurements remain
preliminary evidence.

| Slice | Workloads and variants | Population and coverage |
| --- | --- | --- |
| Streaming kernels | Movement, Integration, and Single. Integration uses both Ordered and Disordered. | 1k, 10k, 100k, and a bounded 1m trial where practical. Movement and Single can use Ordered. |
| Mixed native queries | Gameplay, Sparse at 5% and 50%, Fragmentation at 4, 32, 128 and 256 signatures, with 5% and 80% matching in selected cases. | 10k and 100k for the broad set. Add 1k when overhead is visible. Take a supplementary 1m streaming case only if the 100k pilot supports it. |
| Structural costs | Structural with small and large payloads. StructuralBatch at 5% and 50%, small and large distributed across the slice. | 1k, 10k and selected 100k cases. Try 1m only with an affordable low-intensity case. |
| Recycling and realistic mix | Particles and Lifecycle at 2% and 30%. MixedGameplay at 2%, 10% and 30%, including one Disordered case. | 1k and 10k, with low and high churn at 100k where practical. |
| Point access | Random hits, absent component, stale handle. Include repeated and rotating traces at 10k for all three. | 10k and selected 100k cases. At 1m use at most four lanes and select a narrow case. |
| Memory retention | Retention checkpoints at 2% and 30% churn with contraction. Compare memory categories and payload at matching checkpoints. | 10k and an affordable 100k run. This diagnostic has a 100k safety limit. |

Use seed 12345 and seed 20261129 for the paired primary cases. Extend
both seeds preferentially to samples that show volatility. Document any
single-seed resource-limited follow-up. Use four single-repeat launches
per timed candidate per primary case initially. Set `passes` to four and
`--repeats` to one in each timed case so the runner alternates candidate
order between pairs. Keep a recorded single-bit mask when it can be
verified. Repeat a small subset under inherited scheduling and evaluate
that condition separately. Keep the release executable, affinity, power
plan, background load notes, raw per-step samples for selected cases and
failed attempts with the results.

## Sizing and correctness

Pilot each workload at the intended scale before fixing a step count for
both candidates. Use the slower candidate's observed wall and active
times, plus validation/setup, to fit a run budget. Aim for approximately
0.1–1 s active per repeat where feasible. Use enough warm-up to observe
stabilization. Launches with capped, sub-target or extended active times
keep their actual measurements. Capture a sustained pilot for very fast
conditions and report timer overhead if it becomes material.

| Scale | Starting pilot warm-up | Starting fixed measured steps | Full replay budget including warm-up |
| --- | ---: | ---: | ---: |
| 1k | 20–100 | 1,000–20,000 | 20,000 total steps |
| 10k | 10–50 | 500–5,000 | 2,000 total steps |
| 100k | 3–20 | 50–500 | 200 total steps |
| 1m | 1–3 | 10–50, subject to memory and coverage | Lifecycle preflight only |

Very fast cases can reach the protocol 2 sample cap. Choose one fixed
step count for each pair. At the upper ends of the pilot ranges, final
verification may exceed the replay budget. Subtract warm-up steps from
the budget to select a fully replayable timed repeat. At 1m the timing
run has lifecycle-only coverage. Pair long or large measurements
with a shorter fully replayed run where feasible and a longer, smaller
equivalent case. Label each timing with the coverage it actually
received. Stop a scaling pilot when runtime, memory growth,
access-trace size or verification coverage exceeds the approved
budget. Keep the reference out of large throughput pairs unless a
specific diagnostic needs it.

Memory at the 1m scale depends on the bundle, payload distribution,
candidate reserved capacity and state-verification mode. Replay can
hold both the candidate and reference plus query and logical-ID
scratch. Measure resource use at 100k before scheduling a 1m pilot.
Raw-sample storage is proportional to launches × repeats × measured
steps, up to 100,000 rows per repeat. Enable it selectively.

## Smoke-based resource estimates

Use the saved gate-release and finish timestamps to budget a pair.
That interval covers startup, preflight, setup, warm-up, measurement,
any final replay and output. Per-repeat setup and measurement wall
times show how much of the interval those two stages use. Keep the
one-time build cost separate. Estimate sample export space from the
observed CSV size per measured step and the number of planned steps.

The default candidate-only smoke plan schedules eight launches
across two case layouts and two passes. Each launch has two repeats
of 100 measured steps. That is 16 summaries and up to 1,600 raw
sample rows. Including the reference increases the plan to 12
launches and 2,400 measured steps.

The 007A.3A Release smoke on the i9-12900KF used 1,000 measured
steps and two repeats per 10k-entity integration launch. Across the
two scheduling conditions, setup took 0.45–2.88 ms and measurement
wall time took 5.17–28.28 ms per repeat. Gate release through finish
took 232–335 ms per launch. The full reference checks and reporting
took place within that launch interval, outside the timers. A
12-launch affinity series with 24,000 sample rows used about 2.27 MB
for summary and sample CSV, roughly 95 bytes per measured step. At
that row size, four 100,000-step launches per candidate would use
about 76 MB per paired case. Enable raw samples for selected cases.

Each candidate passed the step-count checks of a 20-step,
100,001-entity disordered integration pilot. Reserved estimates
were about 10–11 MB and the live payload was 2.80 MB. These are
workload storage estimates. They exclude allocator, process and
harness memory. The pilot used lifecycle-only preflight and skipped
final-state replay at this scale. It gives no measured memory ceiling
or correctness guarantee for 1m rows.

The 1k fast sparse probe reached the 100,000-step protocol 2 cap in
8.05 ms of a requested 200 ms window. Use that as a capped observation.
Consider a stronger calibrated sampling method if sub-tick cases
matter to the final decision.

Apply the [protocol 2 invalid-run rules](PROTOCOL_V2.md#invalid-interrupted-and-unmatched-cases)
to any interrupted, failed, mismatched or externally disturbed run.
Keep any slow valid observations and show variability before drawing
conclusions.

## Decision criteria retained from the original proposal

| Criterion | Weight |
| --- | ---: |
| Correctness and safety | 25% |
| Simulation performance | 25% |
| Maintainability | 20% |
| Structural-change performance | 10% |
| Memory efficiency | 10% |
| Extensibility | 10% |

Correctness failures are blockers. Evaluate qualitative categories against
the two maintained designs alongside the timed and memory evidence.
Approval is requested for the planned primary slices, resource limits,
verification exceptions and machine controls before any final scoring.
