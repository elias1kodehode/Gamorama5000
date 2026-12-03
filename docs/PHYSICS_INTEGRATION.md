# 2D physics runtime integration

## 009B.3A implementation contract

The optional physics runtime owns one ECS world, one authoritative physics world and one registry of owned entity/body associations. Full world-scoped handles remain distinct. Dense binding rows and lookup indexes support iteration and uniqueness. A bound entity owns its body and attached collider. Explicit unbind leaves the body live. Destroying the body leaves the entity live and clears its derived presentation. Unbound bodies and ordinary ECS entities are supported.

The runtime gives applications low-level ECS access. Before admitting time it reconciles stale entities and repairs missing engine-owned presentation components. An explicit command-flush boundary reconciles deferred despawns. Physics structural operations go through the runtime. Bind and combined spawn preflight registry capacity. A returned construction failure leaves the previously live objects and relationships intact. An attempted construction may consume internal capacity or generations. If an ECS destructor panics after despawn, reconciliation on the next explicit boundary completes physical cleanup.

The scheduler multiplies delivered elapsed nanoseconds by the fixed integer frequency and keeps a fraction scaled against 1,000,000,000 units per tick. It uses checked arithmetic and a default four-tick catch-up limit. Extra whole ticks are reported as discarded. A failed tick and any planned ticks after it are separately reported and are dropped from the schedule. The fractional part remains. The native application already caps delivered delta at 100 ms. The scheduler accounts only for the delivered duration. Pausing ignores incoming elapsed durations and preserves the previously admitted fraction. Manual stepping while paused adds exactly one requested tick independently of the accumulator. Reset replaces both worlds and the scheduler.

Application edits and deferred commands precede reconciliation. Each scheduled tick can run a callback limited to authoritative velocity or force edits. The application consumes one-shot input only on the first relevant tick and can retain it when no tick runs. The last completed physical poses publish after the catch-up sequence, including a partial success followed by failure. A failure stops remaining work for that update. Edits already committed at a gameplay boundary persist. No update-wide transaction or automatic retry is provided. Presentation membership is made ready before the first tick.

Published positions are `[x * scale, -y * scale]` in presentation units and rotation is the negative of the physical angle. Shape dimensions multiply by the same positive scale. Valid configured scales and admitted physical values keep conversion representable. Cameras operate on the resulting presentation geometry. The derived ECS component continues to carry the latest committed pose. [Optional render interpolation](RENDER_INTERPOLATION.md) reads runtime-owned committed history through a separate sampler. Physics, rendering and ECS remain usable independently.

## Developer workflow

Enable contact tracking only for games that use it. After an update,
`UpdateReport.event_batches` counts newly committed observations and
`contact_batches()` yields them in tick order. Current-pose queries are
available on the runtime without exposing mutable physics ownership.
[Events and spatial queries](PHYSICS_INTERACTION.md)

For authored objects, use the staged [physics scene instantiator](PHYSICS_SCENES.md).
It adopts the generic scene's existing ECS world and binds validated
bodies to its authored entities through this runtime.

1. Construct `physics::runtime::PhysicsRuntime2d` from `StepConfig2d`, `PresentationScale2d` and a catch-up limit. `spawn_bound` creates a body, an optional collider and a new ECS entity with an initial presentation. Register and insert application components separately. Use `bind` to associate existing objects. `body_for` and `entity_for` check entity liveness and return current associations.
2. Apply gameplay edits and `flush` deferred commands before `update`. Use `inputs` to set force or velocity and `teleport` for a pose discontinuity. Teleport republishes to ECS on the next update, including a zero-tick update. The live pose sampler sees it immediately. Arbitrary writes to an ECS transform never teleport a body. Despawning an entity through the owner removes its body. Destroying its body retains the entity. `unbind` transfers responsibility for the live body back to the caller and clears its former presentation component.
3. Pass the application callback's `Duration` to `update`. The fixed-tick callback can observe the last successful tick and set force or velocity. Keep a one-shot input in application state until a tick consumes it. A force persists until overwritten, including across updates without a new input. A successful input edit remains committed even when a later input edit or physics step fails.
4. Inspect `UpdateReport`, especially `failure` and `last_step`. The latter describes the latest successful step in this update and reports contacts used before its integration. Use the runtime's `presentation` accessor or the prepared ECS component to render after the update. Authoritative poses can be read via `physics().body(id)`. The [compiled example](../crates/engine/src/physics/runtime/mod.rs) demonstrates a bound falling circle and its published pose.

Low-level ECS edits can temporarily leave a physical body owned by a stale entity. Registry lookups stop returning that association immediately. `reconcile` destroys the orphan at the next explicit boundary, even after an ECS destructor panic that committed the despawn. Missing presentation slots are repaired before time admission. Repair can fail before any tick runs. Structural work already committed remains in place. Applications should treat `PhysicsPresentation2d` as engine-owned data. Raw ECS access can move a component to another entity. `presentation(entity)` verifies the registry association before reading it.

`FixedStepScheduler` can also be used independently. It accepts integer frequencies 30–240 Hz and limits 1–32 ticks per update. A default scheduler uses 60 Hz and four ticks. A single running call supports `Duration` values whose scaled whole-tick budget fits in `u64`. The intermediate computation uses checked `u128` arithmetic. Overflow leaves the schedule unchanged. On an admitted running update, `previous_remainder + elapsed_ns * frequency` equals `(discarded + planned) * 1_000_000_000 + remainder`. Planned ticks equal completed plus failed plus unexecuted. Only successful physics steps advance the authoritative tick. The caller can fix a failure and submit new elapsed time, or pause and explicitly retry a single tick. No failed or unexecuted tick is queued for automatic replay.

Choose a finite scale in `[10⁻⁶, 10⁶]` presentation units per meter. At scale 40 a radius of 0.25 m becomes 10 units, and half-extents `[0.75, 1.25]` become `[30, 50]`. A positive quarter turn moves a right-pointing marker up on the rendered screen. The camera pans and zooms independently of physical values. The optional interpolation sampler applies this same conversion to its result.

## Headless release baseline

```powershell
cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_runtime
& target/release/examples/physics_runtime.exe 10000
powershell -NoProfile -ExecutionPolicy Bypass -File benchmark/physics_runtime/measure.ps1 -Output evidence/009b3a/new-baseline
python -B benchmark/physics_runtime/measure.py evidence/009b3a/final-benchmark --audit
```

The final campaign ran nine sequential processes, three per population. Each process alternated direct and integrated measurement order across 17 identical evolving physical ticks. One cold tick and six warm-up ticks precede ten measured ticks. Setup and output are outside the update timings. The harness compared each pose and velocity across worlds and verified publication after all 153 paired ticks. The eight-body fixture produced five physical manifolds and ten constraints at the measured steps. The two larger fixtures have separated circles and zero contact output. The host ran Windows build 26300.9974 on an i9-12900KF, with inherited affinity mask 1, High Performance power plan and a 10 MHz monotonic timer. Cargo release used Rust 1.100.1 and LLVM 23.1.5 on x86-64 MSVC.

| Bodies | Direct step (µs) | Complete integrated update (µs) | Integration excluding its physics (µs) | Reconcile (µs) | Publish (µs) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 7.25 | 7.55 | 0.50 | 0.20 | 0.20 |
| 1,000 | 42.30 | 72.50 | 29.15 | 12.00 | 17.00 |
| 10,000 | 685.90 | 884.50 | 293.30 | 121.55 | 169.50 |

Values are medians of the three per-launch medians. Integration overhead is computed per sample as complete integrated update minus the nested measurement of its own physics step. Direct and integrated physics timings vary between launches, especially at 10k. At 10k the integrated launch medians ranged from 864.25 to 1,052.35 µs, and its nonphysics overhead ranged from 290.25 to 303.40 µs. Reconciliation and presentation publication accounted for most of that overhead. The separate synthetic scheduler loop took about 4.06 ns per admission on this machine. Timed reconciliation used live bindings with prepared presentation slots. Structural churn and the repair path are outside this timing baseline.

| Bindings | Construction into existing ECS/physics objects (µs) | Lookup per call (ns) | Live / reserved binding payload bytes |
| ---: | ---: | ---: | ---: |
| 8 | 9.50 | 13.75 | 704 / 1,040 |
| 1,000 | 277.10 | 14.08 | 88,000 / 133,120 |
| 10,000 | 2,943.80 | 19.76 | 880,000 / 1,327,104 |

Each lookup measurement exercises both directions and verifies its checksums. Construction includes ECS migration and registry capacity growth. Binding payload estimates exclude hash-table metadata, allocator overhead and ECS component storage. Each launch observed growth during construction and stable tracked binding capacities over the measured ticks. Measurements, launch hashes, executable, commands and environment are archived under [evidence/009b3a/final-benchmark](../evidence/009b3a/final-benchmark).

## Native observation

The release profiling build initialized at 1280 × 720 on a GeForce RTX 5070 using Vulkan. The captured frames show falling circles and boxes, changing orientation markers, movement of the kinematic platform and floor contacts with a five-box stack still standing. Native contact diagnostics reported up to 11 physical manifolds and zero sensors in the observed sequence. Numerical restitution and box rest are also covered by the headless replay. The screenshot sequence does not quantify restitution or penetration.

The Windows smoke verified pause stability, a held N advancing one tick, resume, two resets to tick zero, camera pan and zoom, camera reset, resize, minimize and restore, and exit code zero. Paused and restored frames had zero changed client pixels outside the compositor's rounded corners. In the first 120 successful presentations, average CPU callback, render and queue-submit time were 28, 1,585 and 84 µs respectively. Those CPU call times include host-side work and waiting. GPU execution time was not measured. [Native screenshots and logs](../evidence/009b3a/native-final)
