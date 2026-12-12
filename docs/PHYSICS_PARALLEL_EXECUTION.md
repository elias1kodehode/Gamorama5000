# Deterministic parallel physics execution

The serial baseline was pinned at
`70420e12906e556c8adfa90acce30b1dc895ef47` on
`feature/physics-materials-and-impulses`. Existing serial callers use
the same entry points and create no workers. The new geometry and
prediction executors are explicit and independent. Neither changes the
serial authoritative contact solver.

The subsequent solver assignment adds a combined executor that can
explicitly enable velocity islands while retaining the existing
geometry-only and default entry points. [Parallel contact solving](PHYSICS_PARALLEL_SOLVER.md)

## Angular geometry

Create `ccd::GeometryExecutor2d` once and reuse it. The portable executor
accepts 1–24 configured workers. One uses the caller without starting
a thread. Explicit counts stay fixed. The constructor returns an IO
error for invalid counts or startup failure, and joins any workers
already started. Drop joins the threads. A world never owns an executor.

```rust
use gamorama5000_engine::physics::{
    PhysicsWorld2d, ccd::{CcdAdvancement2d, GeometryExecutor2d},
};

fn advance(world: &mut PhysicsWorld2d) -> Result<(), Box<dyn std::error::Error>> {
    let mut ccd = world.ccd_config();
    ccd.advancement = CcdAdvancement2d::CausalGroups;
    world.set_ccd_config(ccd)?;
    let mut geometry = GeometryExecutor2d::new(8)?;
    for _ in 0..120 {
        world.step_with_geometry(&mut geometry)?;
    }
    Ok(())
}
```

Runtime-bound worlds can use `PhysicsRuntime2d::update_with_geometry`.
This preserves existing input, cache, event delivery and scheduler
semantics, including the preceding opt-in runtime rejection policy.
The lab captures profiling with `step_with_geometry_profiled`.

### Ordered search

1. The caller builds the current swept tree and collects candidates
   in the legacy traversal order. Analytical translation remains serial.
   The same starting bound defines the full angular search horizon.
2. For eligible angular batches, evaluate eight pairs in order to
   discover an initial cutoff. Then freeze that cutoff for one wave of up
   to 256 pairs. Ranges with fewer than 48 pairs run serially. Each task
   owns shape values, linear and angular motion, initial orientation,
   the search window and a Boolean for the previous accepted solve.
   A worker cannot change body state or send an observation.
3. Collect each range and consume the answers in the original
   candidate order. Each result may participate only if its prefix
   matches the prefix the serial algorithm would use at that position,
   and its separation count and exhaustion agree with the remaining
   logical budget. Re-evaluate on the caller otherwise. Stop dispatching
   for the remainder of the tick once more than a quarter of dispatched
   pairs have required re-evaluation. This uses ordered counts and
   never depends on worker completion order.
4. Keep the original uncertainty precedence, simultaneous witness checks,
   stable contact ordering, manifold build and touching-network solve.
   Rebuild trajectory inputs from the accepted state before the next
   chronological cut. Continuous sensors visit accepted segments on
   the caller, including rebound paths and coverage events.

Serial accounting preserves the existing per-pair limit of 8,192 and
per-tick budget of 262,144 angular samples. Each wave reserves a
deterministic per-task sample cap. Worker sampling across a tick is
additionally bounded to 262,144 even if all work is discarded. Actual
separation evaluations are logical samples plus worker samples minus
the worker samples admitted to serial reduction. Exploratory worker
evaluation does not spend an authoritative sample. Tests cover angular
budget exhaustion and compare rollback state and rejection cause under
different thread counts. A worker panic becomes
`PhysicsError::GeometryWorkerFailed` after the other dispatched
ranges return. The original tick rollback path discards staged state.
The executor's work buffers are scratch and absent from snapshots.

Ranges use fixed ownership and are collected in dispatch order. Runtime
times include dispatch, wait, reduction, sum of worker elapsed times and
the longest observed worker range. Worker elapsed times overlap and
cannot be added to elapsed physics time. The benchmark also records
actual process CPU time and peak working set on Windows.

## Independent predictions

`PhysicsWorld2d`, `PhysicsWorldSnapshot2d`, `PhysicsBranch2d` and
`PhysicsRuntime2d` satisfy `Send + Sync`, checked by tests. Geometry
uses read-only value descriptions. Simulation mutation still requires
exclusive access to one world. The existing relaxed, checked atomic
world counter only issues unique identifiers. It does not publish or
share world state. A worker fork copies authoritative records and
caches with independently allocated storage and issues fresh identities.
Translate source handles with the supplied map. Consistent normalized
physics results do not depend on concurrent token allocation order.

`physics::prediction::PredictionExecutor2d` runs 1–24 dedicated workers
and permits a fixed 1–64 waiting jobs, in addition to active workers.
Jobs accept a transferred branch or share an immutable `Arc` snapshot
and fork it on the worker. Capture and submit on the caller, apply
hypothetical inputs on the private branch, then advance 1–4096 serial
ticks. A job may return a tracked trajectory and the completed branch.
Each trajectory contains its initial pose and one pose per committed
tick. A full queue returns `QueueFull` immediately. Submitting a
prepared branch consumes it even when admission fails. Workers never
run nested geometry within their automatic stepping loop.

```rust
use std::sync::Arc;
use gamorama5000_engine::physics::{
    BodyId, PhysicsWorld2d,
    prediction::{PredictionExecutor2d, PredictionRequest2d, PredictionTicket2d},
};

fn submit_trajectory(
    pool: &mut PredictionExecutor2d,
    live: &PhysicsWorld2d,
    projectile: BodyId,
    scene_revision: u64,
    input_revision: u64,
) -> Result<PredictionTicket2d, Box<dyn std::error::Error>> {
    let image = Arc::new(live.capture_snapshot()?);
    let ticket = pool.submit_snapshot(image, PredictionRequest2d {
        horizon: 120,
        scene_revision,
        input_revision,
    }, move |branch| {
        let body = branch.handles.body(projectile)?;
        branch.world.apply_impulse(body, [8.0, 0.0])?;
        Ok(Some(body))
    })?;
    Ok(ticket)
}
```

Call `try_take` during subsequent updates while live simulation continues.
`Ok(None)` means the result is pending. Compare the returned source tick,
scene revision, input revision and job ID against the application's
current preview policy. Nothing applies a prediction to the live world
automatically. A ticket can be consumed only once and may be waited on
explicitly outside the time-sensitive update. A completion occupies at
most one result slot on its ticket. The executor does not maintain an
additional completion queue. The caller controls how long it keeps
finished tickets and branches.

Cancel removes a queued job immediately or signals a running job to stop
before the next engine tick. A racing completion may already be ready.
Dropping the ticket requests cancellation without joining a worker.
At shutdown, pending jobs receive `ExecutorClosed`, active jobs stop at
a boundary, and threads join. The engine cannot interrupt the
application's hypothetical-input callback; callbacks must return promptly
and should not wait on this executor. The engine reports errors and
completed-tick counts under the owning job ID. Failure or cancellation
does not return a partial branch. Panic isolation uses Rust unwind builds.

## Architecture and resource trade-offs

| Alternative | Findings |
|---|---|
| Scoped standard-library threads | Sound for one borrowed batch. Spawning at each CCD cut would multiply startup and join latency. The prediction laboratory measures scoped creation as an isolated control. |
| Persistent purpose-specific workers | Retains reusable memory and avoids per-tick thread creation. Geometry uses one bounded mailbox per worker and a synchronous wave. Prediction uses a bounded FIFO and caller-owned tickets. Neither pool can wait on work from the other by default. |
| Rayon | Provides a configurable data-parallel pool and scoped operations. The deterministic reducer, budget accounting and queue ownership would still be engine work. The retained design uses the standard library and adds no third-party dependency. |
| Application-owned execution | Worlds, immutable images and complete branches are movable. Developers can also schedule serial branch steps using their own executor without a Gamorama5000 pool. |

[Rust scoped thread documentation](https://doc.rust-lang.org/std/thread/fn.scope.html)
[Rust synchronous channels](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html)
[Rayon thread pool controls](https://docs.rs/rayon/latest/rayon/struct.ThreadPoolBuilder.html)

The test host reports 8 higher-performance cores with SMT and 8
efficiency cores, 24 logical processors, and 31.8 GiB of physical
memory. Windows CPU Set data is preserved alongside the processor mask
experiments. Production code is portable and leaves affinity to the
application and OS. Each dedicated thread requests a 1 MiB stack. The
recorded request is distinct from committed memory and from measured
peak working set. Trial JSON includes working set and CPU time, and
engine diagnostics expose reserved geometry vector payload, prediction
queue payload and optional snapshot/path storage. [Windows CPU Set attributes](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-system_cpu_set_information)

The sensors and discrete constraint passes retain their existing serial
order. The evidence includes a mixed physical/angular-sensor lab. An
interval-worker prototype was deferred because maintaining segment
identity, coverage gaps and failure precedence would require a separate
ordered reduction. Public batched queries remain application-scheduled.

## Measured results

The pinned serial executable, candidate replay files and raw timings
accompany the review. Headless estimates below are medians of three
trial statistics on the i9-12900KF. Compiler, power, topology and
process metadata are saved with the raw data.

| Workload | Serial median | Worker median | Serial P95 | Worker P95 |
| --- | ---: | ---: | ---: | ---: |
| Dense 32-paddle / 256-circle factory, 16 workers | 4.041 ms | 3.172 ms | 4.330 ms | 3.600 ms |
| Dynamic rectangle pairs, 16 workers | 1.779 ms | 0.726 ms | 1.945 ms | 0.943 ms |
| Mixed motion, 8 workers | 1.058 ms | 0.699 ms | 1.268 ms | 0.986 ms |
| Wide 96-paddle factory, 12 workers | 12.874 ms | 9.991 ms | 13.121 ms | 10.839 ms |
| Sixteen 120-tick predictions, 16 workers | 73.858 ms | 9.388 ms | 75.811 ms | 9.962 ms |

The dense factory retains 5,592 candidates, 1,290 full angular
searches, 26,440 logical separation samples, 1,454 prefix exclusions,
384 impacts and 12 advancement batches per tick. At 16 workers its
reusable executor vectors occupy about 128 KiB and all 25,386 worker
separation samples contribute to the ordered result. The per-tick
exhaustion case retained the 262,144 logical sample count, plus 50,688
additional executed samples at eight workers. That fixture is a
failed-step comparison.

Eight workers are a reasonable starting point for repeatable, dense
angular work on this host. Four captured most of the mixed workload's
median improvement. Sixteen helped the dynamic and prediction
fixtures. At 24 workers, the 16-job prediction batch slowed to
9.690 ms and used more committed memory. One 30-tick prediction gained
no latency benefit from the pool. Use the frame and process CPU data
when running both pools in one application. The engine leaves worker
selection to the caller. The optional masks limited the entire child
process. At 16 workers the OS placement had 3.542 ms P95, compared
with 3.735 ms for the 16 performance-core logical threads and 3.780 ms
for one thread per performance core.

In the release lab, transferring prediction batches off the UI thread
lowered native frame P95 from 63.691 ms to 17.042 ms while the live
world committed about 60 ticks/s in both modes. This rehearsal offered
the same submission rate in both modes. Headless batches measured
maximum throughput separately. Eight cancellation/replacement cycles
ended with the renderer and live world still running. Post-join commit
rose from 384.75 to 385.68 MB across that short run, which measures
the whole native process and its allocator. A longer memory soak would
be needed to establish a steady-state process-memory bound.

### Experiment register

| Experiment | Hypothesis and correctness boundary | Result and decision |
| --- | --- | --- |
| Dedicated branch workers | Private serial branches from shared immutable snapshots can run concurrently with versioned completion. | Retained. Normalized trajectories matched across counts. Capacity, rollback, cancellation and panic remained job-local. Sixteen 120-tick jobs reached 1,704 predictions/s with 15.70 MB peak working set. |
| Scoped prediction threads | Fixed sets of transient threads could match dedicated workers on large batches. | Benchmark-only. Eight scoped threads reached 13.886 ms versus 13.513 ms for eight persistent workers in the primary batch. A scope would also keep its caller blocked until the batch exits. |
| Fixed angular waves | Freeze a cutoff, preserve prefix accounting in ordered reduction and measure replay costs. | Initial experiment retained up to 256 owned tasks per wave. The initial staggered rejection ran about 33 to 44 ms as replays accumulated. A final deterministic replay-ratio fallback reduced the eight-worker case to 30.726 ms versus 31.127 ms serial with identical rejection. |
| Reusable geometry buffers | Compact results and retained vector capacity reduce copying and allocations after warm-up. | Retained. Initial dense-factory scratch was about 229 KiB. The compact 16-worker path used about 128 KiB. The raw record includes separate per-worker elapsed intervals, dispatch, wait and reduction. Allocator call counts and hardware false-sharing counters were outside the captured telemetry. |
| Small and sparse geometry | Skip queues where angular candidate count makes dispatch unlikely to pay. | Retained. The single rotor among 10,000 statics used zero worker tasks at 0.320 ms median in both modes. Translation-only, single-graze and short rebound cases also bypassed the queues. |
| Process affinity | Faster cores alone may improve tail latency. | Research-only. The OS default had the lowest measured 16-worker tail. CPU Set data identifies eligible cores and SMT, while exact placement and migrations remain unmeasured. |
| Interconnected factory | If angular work dominates, geometry workers may improve committed step throughput. | At 4% CCD all 360 attempts committed. The 25/50/75/100% configurations committed 103/108/17/7 per trial at every tested count and hit the same causal path limit afterward. Committed throughput remains limited by scene behavior. |
| Nested work and sensor interval pool | Separate layers could offer additional work at the expense of shared CPU and queue contention. | Deferred. Automatic branch steps remain serial. There is no measured nested-pool or parallel interval prototype. The native contention trial covers a serial live world and background branch workers. |

All four reference laboratories were byte-identical, including the 41
inherited rotational velocity rejections and 39 angular-sensor
coverage gaps. The 182-configuration workload grid matched for both
advancement policies outside timing. Dedicated worker tests compare
binary body state, impact fractions and witnesses, sensor transitions,
work counters and rollback under varied worker completion. This
equivalence evidence is for the tested release host and workloads.

With workers disabled, the paired serial comparison measured causal
factory medians of 3.935 ms at the pinned build and 3.980 ms in the
candidate. Global factory medians were 6.446 and 6.625 ms. Default
discrete medians were close across the tested fixtures. The traces
show wider tail variation in some serial sensor and sparse scenes,
and a 4.5–4.8% increase in capture median for the 10,000-body
snapshot across the three paired trials. These measurements include
normal host and code-layout variation. The capture path is unchanged
by the executor.

The full distributions, per-trial ranges, raw rows and failure
classifications are in `evidence/physics-parallel-execution/`.
`comparative-results.md` summarizes the experiments, `gates/results.json`
records validation status, and `native/checks.json` binds screenshots
and timings to the release binary.

## Reproduction and launch

```powershell
cargo build --offline --locked --release --all-features --workspace --all-targets --target-dir target/physics-rotational-ccd/candidate-build
python -B benchmark/physics_parallel_execution.py verify
python -B benchmark/physics_parallel_execution.py geometry --trials 3 --label geometry-final
python -B benchmark/physics_parallel_execution.py prediction --trials 3
python -B benchmark/physics_parallel_execution.py sustained --trials 3
python -B benchmark/physics_parallel_execution.py topology --trials 3
python -B benchmark/physics_parallel_execution.py default_overhead --trials 3
python -B benchmark/physics_parallel_execution.py serial_angular --trials 3
python -B benchmark/physics_parallel_execution.py sparse_geometry --trials 3
python -B benchmark/report_physics_parallel_execution.py
```

Preserve the earlier pinned executables under
`target/physics-parallel-execution/baseline`. If recreating them, build
the baseline revision separately with the same locked offline release
flags and keep the resulting examples and sandbox. The geometry
comparison uses identical fixture settings, 50 warm-up samples per
launch, and alternating worker-count order. Branch batches warm three
times before sampling. Headless medians can change with process
placement and unrelated host work.

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text,profiling -- --physics-parallel --workers=8
cargo run --offline --locked --release -p gamorama5000-sandbox --features text,profiling -- --physics-parallel --branches --workers=8 --jobs=8 --horizon=240 --auto
python -B sandbox/tools/capture_physics_parallel.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
python -B sandbox/tools/capture_physics_parallel.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe --controls
python -B sandbox/tools/capture_physics_parallel.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe --lifecycle 8
```

G opens geometry and B opens predictions. Geometry uses 1–5 for rotors,
mixed motion, lanes, small fallback and sensors. W cycles worker counts,
S switches serial execution, and R resets the selected scene. In
predictions, N submits a batch, J changes batch size, H changes horizon,
T invalidates the current scene revision, X cancels pending predictions,
and A toggles sustained submission. Draw measurement is CPU submission.
Frame intervals also include redraw and presentation pacing. The
prediction scene simulates additional factory lanes beyond the visible
viewport in both execution modes.

For a smoke test, switch geometry from serial to eight workers and
verify the angular task counter is positive. Switch to the small
fixture and confirm the fallback. Submit predictions while the live
tick count advances. Change the scene revision while jobs run and
observe the stale counter. Submit a large batch, cancel pending jobs
and switch back to geometry to exercise shutdown.

## Subsequent parallel solver research

The current velocity sweep updates body velocities in canonical row
order. Independent components of the full current constraint graph
could be tested for bitwise equivalence if exclusive body ownership and
row order within each component are preserved. Static and kinematic
records alone do not create dynamic dependencies. Initial force and
warm-start computations must retain their established order wherever
they write the same bodies. Graph coloring within a component risks
changing Gauss–Seidel iteration dependencies, especially for friction
and support-conditioned restitution. Benchmark disjoint-component
solving first, including CCD touching networks and simultaneous
impacts, before proposing a colored alternative with a separate
numerical contract.

Box2D discusses how contact-order dependence interacts with warm starts
and how an ordered event merge enables multithreaded determinism. Its
graph-coloring solver uses a different update order and is a research
reference for a separately specified alternative. [Box2D simulation islands](https://box2d.org/posts/2023/10/simulation-islands/) [Box2D determinism](https://box2d.org/posts/2024/08/determinism/) [Box2D 3.0 solver architecture](https://box2d.org/posts/2024/08/releasing-box2d-3.0/)

Suggested commit message is `Parallelize angular CCD and bound background physics predictions`.

