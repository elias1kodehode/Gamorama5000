# Deterministic parallel contact solving

`PhysicsExecutor2d` shares one fixed set of workers between angular CCD
geometry and independent contact velocity islands. The caller selects
either phase or both. Ordinary `step` and runtime `update` remain serial.
Workers are caller-owned. Predictions continue to own private worlds
and step them serially.

## Contact order and dependencies

The discrete tick applies forces and detects contacts. Preparation
retains manifold order, point feature order, local anchors, effective
mass, mixed material coefficients and each restitution target.
Support-conditioned restitution and cache matching read the same
pre-solve state. Warm impulses apply on the caller in the established
order. The velocity stage runs each normal solve and its tangent solve
before moving to the next point, with the existing aggregate impulse
clamping and fixed iteration count. Then the caller collects detailed
impulses, advances poses with or without CCD, remeasures contacts for
position correction, refreshes the cache and publishes the tick.

In CCD, the caller finds the next cut, moves every body to the common
time, gathers the touching network, and charges the existing advancement
budget. It prepares fresh rows and records pre-solve motion. The
velocity stage consumes the current manifolds, including the touching
contacts that can transmit an impulse. The caller validates the same
dynamic velocities and emits impact observations in the existing order.
An island from this stage is local to the cut. The causal budget has
separate memory of earlier cuts and can carry depth into a future
merge. Continuous sensors continue to follow accepted segments.

The velocity solver writes only a positive-inverse-mass participant's
linear and angular velocities, plus the current row's accumulated
impulse. Static and prescribed kinematic endpoint velocities are
constant during these sweeps. Sharing a floor or a moving support does
not connect dynamic bodies. A dynamic bridge joins all components
connected through it. Two points in a manifold share endpoints and
remain in point order.

The component graph is formed from prepared groups, with union by size
and path compression on dense body rows. The graph assigns component
ordinals at first appearance in canonical group order. Dense indices
remain valid throughout a stage. Group order within an island is the
projection of the serial order, even when multiple islands are batched
on one worker. Interleaving two different components can only change
the order of operations on disjoint records, so each floating-point
operation reads the same values and applies the same rounding. Work
counts and physics budgets run before dispatch. An inactive case never
clones any world records.

## Worker protocol and public API

```rust
use gamorama5000_engine::physics::{
    PhysicsExecutionConfig2d, PhysicsExecutor2d, PhysicsWorld2d,
};

fn run_ticks(world: &mut PhysicsWorld2d) -> Result<(), Box<dyn std::error::Error>> {
    let mut execution = PhysicsExecutor2d::new(8, PhysicsExecutionConfig2d {
        angular_geometry: true,
        velocity_islands: true,
    })?;
    for _ in 0..120 {
        world.step_with_executor(&mut execution)?;
    }
    Ok(())
}
```

Use `update_with_executor` for a runtime-bound world and
`step_with_executor_profiled` for phase measurements. Change
`PhysicsExecutionConfig2d` with `set_config`. The existing
`GeometryExecutor2d` continues to serve geometry-only callers.
Both execution types accept 1–24 workers. One keeps stages on the
caller, without an OS thread. A startup error joins threads already
started. Dropping the executor joins the workers. Use separate
executors when independent callers must step simultaneously.

Stages use single-slot worker channels and finish before the next
phase. Components are assigned largest first by contact point count,
with stable ties and the least currently loaded batch. Each worker
receives only compact velocities, constraint groups and their rows.
Dynamic scatter indices belong to one batch. Fixed endpoints can
appear in different workers' buffers. The caller restores impulses by
their original row indices after every worker returns successfully.
No worker owns a world, cache, body handle, manifold list or event
channel. Explicit inspection returns transient body IDs and prepared
contact groups for the last inspected stage. Inspection also works
with serial solving and adds graph work. A failed tick clears those
diagnostics.

The ordinary eligibility test requires at least 2,048 point-iterations,
two components, and at least 1,024 point-iterations per chosen batch
based on the total work. If the largest component has more than
three quarters of the points, the solver uses the serial sweep. This
counts nominal points and configured iterations. It does not use wall
time, worker progress or the physical result of a previous step.
Buffers retain capacity for reuse. Body maps are bounded by existing
body limits, group and row buffers by prepared contact limits, and
thread count by the constructor. Each worker requests a 1 MiB stack.
The executor reports reserved vectors separately from process working
set and commit. Large static worlds can increase dense map scratch
when a large solve also qualifies for graph construction.

When a worker panics or a channel fails, the caller drains all admitted
jobs and returns `PhysicsError::SolverWorkerFailed`. No result is
scattered. If multiple physical kernel errors occur, the caller
selects the first in serial iteration and group order. The shared
kernel reports the first failing point in each group. Integration and
validation keep their existing limits and precedence. The tick
transaction restores poses and velocities on failure and discards
staged publication according to its existing policy.

Support matching, warm starts, position correction, cache insertion and
observations run on the caller. The existing position sweeps remeasure
each prepared pair in order from the poses after CCD. A worker version
would need an independent gather against the refreshed world state,
ordered failure handling and a separate measurement to justify moving
it. Solver workspaces are absent from snapshots. Warm stacks restored
from a snapshot use the same persistent contact cache as serial steps.

## Connected components research

The benchmark extracts real prepared groups with optional inspection.
For each component it compares deterministic first-fit colors with
ordered dependency waves. A group depends on the last group that
read or wrote either dynamic endpoint. Its ordered depth is one plus
the maximum depth of those predecessors. A barrier between waves
preserves body order across the sweep. Iteration boundaries still
require care, since the final write in one sweep feeds the first read
in the next.

The 256-body connected pile began with 721 groups. It admitted eight
greedy colors, with 527 reversed direct dependencies, while preserving
the serial order required 118 waves with a peak of 27 contact points.
The uneven fixture's 128-body stack needed 128 ordered waves and
had a peak width of two points. These are graph measurements for
one sweep. Even with an ideal static partition, dispatching a wave
in each of 16 sweeps would require many more synchronizations than
partitioning independent islands once.

A four-mass frictionless example demonstrates the numerical difference
between colored Gauss–Seidel and serial order. A Jacobi variant reads
the previous iteration's velocities and also yields different impulses
and convergence. The raw experiment records velocities, residual
closing speed, kinetic energy and momentum at 1, 2, 4, 8 and 16
iterations. The example excludes angular inertia, friction, position
correction and penetration metrics. The equivalent production mode
keeps the current numerical contract. A colored, Jacobi, or block
solver would require separate friction, stability, energy and
restitution validation before any production proposal.
[Sequential impulses](https://box2d.org/files/ErinCatto_UnderstandingConstraints_GDC2014.pdf)
[Simulation islands](https://box2d.org/posts/2023/10/simulation-islands/)
[Graph coloring and SIMD](https://box2d.org/posts/2024/08/simd-matters/)

## Performance and limitations

The comparison pinned `c738abbd76dcd21d7be4bfd1eac7c8ca775099a3`
on the specified feature branch. Fresh release baselines, executable
hashes, repeated raw samples, CPU eligibility, timings, worker memory,
and replay comparisons are archived under
`evidence/physics-parallel-solver/`. The fixture tables use the median
of three trial statistics. Timings measure the whole step and phase
costs. The hot row timer measures normal and tangent work together
so a clock call cannot distort every point's impulse calculation.

| Fixture | Serial median | Worker median | Serial P95 | Worker P95 |
| --- | ---: | ---: | ---: | ---: |
| 512 bodies, independent stacks, 8 iterations at 8 workers | 0.726 ms | 0.605 ms | 0.876 ms | 0.745 ms |
| 1,024 bodies, independent stacks, 16 iterations at 8 workers | 1.876 ms | 1.300 ms | 2.123 ms | 1.513 ms |
| 512 bodies on moving supports at 8 workers | 0.882 ms | 0.634 ms | 1.031 ms | 0.794 ms |
| 1,024 simultaneous translational impacts at 4 workers | 2.108 ms | 2.024 ms | 2.394 ms | 2.257 ms |
| 256-body connected pile at 8 workers | 0.677 ms | 0.686 ms | 0.916 ms | 0.921 ms |

Start with four to eight workers for large independent stacks on the
tested i9-12900KF. In the eight-iteration 512-body case, requested
counts above eight selected the same number of batches. In the
high-work 1,024-body case, 24 workers slightly improved P95 while
reserving about 610 KiB of solver vectors, versus about 454 KiB at
eight. For the original dense rotor factory and interconnected loads,
geometry and causal rejection limits can dominate. The separate
512-rotor fixture measured 4.085 ms serial, 2.061 ms geometry-only and
2.099 ms with both at eight workers. Its velocity stage still fell
from 0.087 to 0.062 ms when adding solver work to the geometry pool.
The committed/rejected split matters more than the cost of a rejected
step. Branch pools share CPU with a runtime if both are active.
Use measured frame cost and CPU consumption when selecting counts.

### Experiment register

| Experiment | Hypothesis and boundary | Finding and disposition |
| --- | --- | --- |
| Independent prepared velocity islands | Fully executing separate components can preserve accumulated impulses because they never write another component's velocities. | Retained. Across 1–24 workers and varied completion, tests matched warm-cache entries, detail impulses and state bits. Whole-step gains were strongest in independent stacks. |
| Shared static and moving support | Removing fixed endpoints from connectivity preserves independence during an impulse sweep. | Retained. Moving support body state stays prescribed and identical. The 512-body fixture median fell from 0.882 to 0.634 ms with eight workers. |
| Small and dominant-island fallback | Tiny sweeps and a dominant connected component may cost less on the caller. | Retained. The original 72-body twelve-stack workload keeps serial solving. The 256-body connected pile kept serial solving after its graph inspection, with a 0.009 ms median increase. |
| Synchronized impact islands | Independent CCD velocity sweeps can reuse the same kernel after touching-network discovery and causal accounting. | Retained. An equal-mass exchange test used 256 simultaneous pairs and compared impact fractions and impulse bits. The 1,024-lane benchmark saved 0.084 ms median at four workers. |
| Reused phase workers | A single pool can process angular tasks and contact groups sequentially. | Retained. Combined results match all work and replay counters. The added solver phase did not consistently lower the rotor-grid step time. Prediction jobs still use their independent serial stepping policy. |
| Connected coloring and ordered waves | Coloring exposes disjoint endpoints, while ordered waves can preserve numerical dependencies. | Research only. The graph experiment measured reversed dependencies, ordered depth and width. The analytical example shows finite-iteration differences. No connected scheduler or full alternative-gravity solver was benchmarked. |
| CPU eligibility and resource scaling | P-core affinity might help at some worker counts. | Research only. At eight workers the P-core mask slightly improved P95 on this host. At sixteen the OS policy gave the lowest measured P95. Exact CPU migrations were outside the captured telemetry. |
| Existing serial and sustained factories | The disabled mode should remain comparable, and throughput should count committed steps. | Default medians were close across the standard cases. All 360 attempts at 4% CCD committed. The 25%, 50%, 75% and 100% cases kept 103, 108, 17 and 7 commits per trial, respectively, with the same causal-path rejections. None dispatched a solver batch in these runs. |

The prototype and pre-metrics trials are preserved alongside the final
trials. The report includes mean, tail percentiles, trial ranges, peak
working set and work-distribution measurements. Graph and gather costs
were timed separately. False sharing, allocator call counts, per-core
worker residency and a long-running process-memory soak were outside
the telemetry. The native control playback samples the full process
around executor replacement, including renderer and allocator memory.

## Native solver lab

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text,profiling -- --physics-parallel-solver --preset=stacks --count=512 --workers=8
cargo run --offline --locked --release -p gamorama5000-sandbox --features text,profiling -- --physics-parallel-solver --preset=rotors --count=256 --workers=8 --geometry
```

Use 1–9 to select the named scenes, B or C for body and stack count,
H for height, F for frequency, W for workers, G for geometry, and S for
solver mode. Use P to pause, Space to step once, and R to reset.
Numbered dots and contact lines come from actual prepared
components. For the owner smoke test, start in independent stacks and
confirm that worker batches are nonzero. Switch to serial and verify
the counter reaches zero. Increase stack count and height. Switch to
small islands and the connected pile to observe fallback. In the rotor
grid with both phases active, check solver batches and angular worker
pairs. Reset, pause, step once, change worker count twice and resume.
The capture script verifies these controls on the release process and
preserves frame intervals, committed rates and native screenshots.

The native 512-body stack release run measured step P95 at 1.179 ms
with serial solving and 0.877 ms with eight workers. Both configurations
committed 59.99 ticks/s at the 60 Hz target. Frame P95 was 17.076 and
17.086 ms respectively under presentation pacing. The native timings
include real component inspection in both modes. Capture and input
automation target the owned sandbox client window.

## Reproduction

```powershell
cargo build --offline --locked --release --workspace --all-targets --all-features --target-dir target/physics-rotational-ccd/candidate-build
python -B benchmark/physics_parallel_solver.py verify
python -B benchmark/physics_parallel_solver.py scaling
python -B benchmark/physics_parallel_solver.py existing
python -B benchmark/physics_parallel_solver.py stability
python -B benchmark/physics_parallel_solver.py sustained
python -B benchmark/physics_parallel_solver.py connected
python -B benchmark/physics_parallel_solver.py topology
python -B benchmark/validate_physics_parallel_solver.py
python -B benchmark/report_physics_parallel_solver.py
python -B sandbox/tools/capture_physics_solver.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
python -B sandbox/tools/capture_physics_solver.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe --controls
```

Build the pinned revision separately and place its release examples
under `target/physics-parallel-solver/baseline`. The graph and
alternative schedules are reproducible from the benchmark commands.

## Future directions

The measured connected-island widths do not justify turning every
dependency frontier into a worker phase. Consider an event-driven DAG
only if profiling on a workload with broad frontiers and expensive
exclusive work supports its overhead. Parallel broad-phase work could
help geometry-dominated loads once pure candidate filtering and stable
output order are isolated. TOI caching may remove repeated work if
records are keyed to exact trajectory revisions, the cut window,
and the existing work limits. Independent advancement clocks remain a
separate architecture problem with coupling, observation ordering and
rejection implications. Do not carry solver island assumptions into
that proposal. Keep geometry and solving on the same phase worker set
and independent predictions on their bounded pool. An engine-wide
pool would need queue priorities and workload measurements before its
additional lifetime and nesting rules are justified.

Suggested commit message is `Parallelize independent contact velocity islands`.
