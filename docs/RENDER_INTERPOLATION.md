# Fixed-step render interpolation

Physics rendering defaults to the latest committed pose. Enable history
with `PhysicsRuntime2d::set_pose_history_enabled(true)` and choose
`PoseSampling2d::Interpolated` for the bodies that should use it. Use
`PoseSampling2d::Latest` to draw other bodies from the same runtime. Both
choices validate the full entity and body handles. The sampler borrows
the runtime immutably and returns copied presentation poses.

```rust
let sampler = runtime.presentation_sampler(PoseSampling2d::Interpolated);
if let Some(pose) = sampler.pose(entity) {
    let mut world = draw.world();
    world.set_transform(pose.transform());
    world.fill_rectangle(-8.0, -5.0, 16.0, 10.0, Color::WHITE);
}
```

`PhysicsRuntime2d::presentation(entity)` continues to read the derived
ECS publication. The latest sampler reads the live committed body and
reflects accepted teleports immediately. The [compiled sampler example](../crates/engine/src/physics/runtime/history.rs)
shows setup. The [compiled redraw example](../crates/engine/src/application.rs)
shows the application entry point.

## History and continuity

The runtime owns a dense vector of pose pairs aligned with its existing
binding rows. Capture shifts each pair immediately after a successful
step has committed the physics pose and contact batch. The last two
committed poses survive ordinary multi-tick catch-up. The ECS still
receives the latest pose after the scheduler loop, including zero-tick
updates and the successful prefix of a failed update.

| Boundary | Sample behavior |
| --- | --- |
| Enable, spawn, bind or rebind | Seed both endpoints from the accepted body. |
| Despawn, destroy or unbind | Remove the row with the registry. Low-level ECS deletion makes the binding unavailable immediately and reconciliation releases it. Recycled handles start fresh. |
| Accepted teleport | Seed the edited body's pair immediately. Rejected edits preserve it. Velocity, force, collider and mass edits preserve continuity while they leave the pose intact. |
| Scene replacement | Stage the scene, enable history on its new runtime if needed, then publish it. Failed staging preserves the live scene and history. |
| Pause or resume | Seed from latest on each actual pause state change. Paused sampling uses alpha 1. A successful paused manual tick displays its new committed pose immediately. |
| Discarded ticks or tick failure | Collapse to the latest committed pose after the successful prefix. Preserve accepted gameplay edits, contact batches and the recorded remainder. A later successful tick rebuilds consecutive endpoints. |
| Application time-scale change | Call `reset_pose_history()` when changing the elapsed-time admission policy. The remainder is preserved. A different solver frequency requires a new runtime. Production supports 30–240 Hz. |

History supports up to 100,000 rows and 200,000 endpoints. Each pair
occupies 48 bytes on x64, for a maximum live payload of 4,800,000 bytes.
The vector uses fallible bounded geometric growth and retains capacity
through ordinary removals. Disabling history releases it. If reservation
fails during a later accepted bind, the runtime releases the history and
reports `StorageUnavailable`. Interpolated sampling then reads latest.
An explicit enable failure preserves the prior selection and the caller
can retry. `pose_history_stats()` reports live rows, actual vector
capacity and their separate payload byte counts. Reserved payload
excludes allocator overhead and the existing binding registry.

## Sampling and rendering

Running alpha is the exact admitted scheduler remainder in billionths
divided by 1,000,000,000. For each axis compute
`previous + alpha * (current - previous)` in f64. For angle, take the
shortest signed physical arc modulo one turn. Exact half-turns choose
the negative physical arc. The endpoints can represent at most a
shortest arc. Reconstructing arbitrary rotation between ticks would
require additional information. Convert physics Y-up position and
rotation to the presentation convention once after interpolation.

With consecutive endpoints, the sampled trajectory trails admitted
continuous simulation time by about one tick. At 30 Hz this is about
33.3 ms of admitted time, plus any queue and display delay. The elapsed
time passed by the caller defines how admitted time relates to wall time.

`run_presented_with_redraw` and the `profiling` feature's
`run_profiled_presented_with_redraw` opt in to independent command
recording. Existing run functions retain their update and retained
command behavior. The new path retains the existing update deadlines,
elapsed cap and input drains. Update receives mutable application state
and read-only `PresentationFrame` observations. It handles gameplay,
contact batches and UI resolution. Store copied UI responses from that
update and paint them using `UiPainter::new(draw.overlay(), scale)`.
Keep button geometry stable until the next registration. Layout changes
retain the usual UI cancellation and presentation-stability rules.

Draw receives read-only application state, a `DrawObservation` for the
latest completed update and the current draw start, and restricted
`PresentationDraw2d` access. Each draw resets world and overlay commands,
transforms and their shared text budget. It can choose camera, world
rasterization and background, and read current metrics and the last
successful presentation. Each new application admission can change
alpha, including updates that execute zero physics ticks. Extra redraws
between admissions rebuild commands with the same physics phase. They
consume no gameplay events and advance no physics. Timer requests
coalesce, skip expired deadlines and pause while the window is
unavailable. `RedrawRate` validates 1–240 Hz and bounds timer requests.
Callback cadence, distinct samples, successful presentations and
physical display refresh are separate observations.

Direct and Fixed world modes consume the same logical pose. A camera
can follow that sample. Successful presentation publishes the camera and
destination used for the draw. Skipped redraws preserve the last usable
snapshot under unchanged metrics, and metrics transitions continue
invalidating it. Pointer mapping uses the displayed camera and
destination. Authoritative world queries continue to use current physics
geometry, which can differ from the interpolated object. Historical
visual-geometry queries are deferred. The native overlay retains its
logical units and density.

History captures, reseeded rows, removals and allocation failures are
cumulative saturating counters. `pose_history_stats()` exposes the raw
remainder and the sampler exposes effective alpha. The application can
count successful and unavailable samples per draw and associate them
with `ScheduleReport.completed` and the update ID.
`UpdateTimings.pose_history` reports per-update capture and continuity
collapse time. `RenderSample.draw_callback` reports fresh command
recording time for that redraw. Use `ProfileEvent::Render` for completed
native attempts and successful application-side presentations.

## Demo and smoke test

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --interpolation-demo
```

The blue rectangle and gold authoritative cross share the same motion
track. The HUD shows the solver rate, observed successful presentations,
tick, alpha, endpoints and continuity status. The falling rotating boxes
exercise gravity and contact delivery.

- Press **S** for 0.5× reduced simulation speed. The solver stays at
  30 Hz and receives half the elapsed time. Press **I** or click
  **Toggle mode** to compare visually with Latest.
- Press **Space** to pause, **T** to teleport the probe and **N** to
  advance one paused tick. Press **Space** again to resume. **B** adds or
  removes a falling body. **C** follows the sampled probe. **R** restores
  the startup bodies and resumes the simulation.
- Use **1** for Direct and **2** for a 400 × 300 Fixed world. Resize the
  window and compare the native HUD. **3** uses strict integer fit with
  an 800 × 600 target. In a smaller window, return to **1** or **2** to
  recover presentation.

The demo despawns each dynamic rectangle whose authoritative center
falls below Y = −24 m, including the optional body. The floor bottom
is at −13.9 m. The cutoff leaves room for bodies to visibly leave the
floor and lies well inside the numerical domain. The demo checks the
cutoff around its fixed-step admissions. Runtime despawn releases the
entity, collider, binding and history row, and the demo removes the
corresponding draw record.

The HUD distinguishes running, intentional pause and a latched failure.
A tick failure retains its attempted tick and typed cause alongside
the last committed scene. While latched, presentation and camera
controls remain available. **R** stages a fresh scene, resets the
simulation clock and clears the failure on success. That update
admits zero time. Subsequent updates use their ordinary elapsed
duration. Mode, camera follow, raster selection and simulation speed
remain selected across the reset.

For the profiled lifecycle trial, use `--validate-lifecycle`. It uses
the 30 Hz startup scene at restitution 0.9 and full simulation speed.
**F8** in that trial injects a force to trigger the existing numerical
velocity guard so failure and explicit recovery can be observed.
The regular demonstration uses restitution 0.65.
[Lifecycle capture and verification](../experiments/native-interpolation/README.md#011f2-lifecycle-and-latch)

The Windows Vulkan FIFO trace recorded 432 draw callbacks and 377
successful presentations, including 274 from zero-tick admissions.
There were 68 adjacent interpolated pairs with distinct positions after
a zero-tick admission and 151 held pairs across redraws of the same
admission. In 145 of the held pairs the endpoints differed. The
reduced-speed segment observed 15.78 physics ticks per wall second.
Successful application-side presentations averaged 130.71/s over the
recorded sequence, including the interval with 55 skipped attempts.
Position error against the separate tick-entry reference was zero,
and maximum wrapped angle error was 2.23 × 10⁻¹⁶ rad. The run measured
application-side presentation calls. Physical panel refresh and scanout
remain unmeasured. [Native trace and captures](../evidence/011f/native-final/)

## Optimized CPU measurements

Windows, Intel i9-12900KF, Rust 1.100.1 x64 MSVC, Cargo release profile.
The fixture runs one 60 Hz step per sample with matched seeded kinematic
bodies and no colliders. It warms each case for 12 iterations, then
records 60 samples per case. Table entries are medians in microseconds.

| Bindings | Latest sampler | History capture per tick | Interpolated sampler | Draw recording latest / interpolated | Live / reserved history bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 2.10 | 1.90 | 2.40 | 1.40 / 1.40 | 4,800 / 4,800 |
| 1,000 | 20.80 | 18.70 | 23.90 | 13.30 / 13.65 | 48,000 / 48,000 |
| 10,000 | 237.75 | 187.40 | 259.80 | 134.00 / 129.45 | 480,000 / 480,000 |

Sampling includes full binding lookup, conversion and writes into a
preallocated output vector. Draw recording starts with scratch reset and
records one transformed rectangle per sampled pose. It excludes GPU
preparation, submit and present. The full profiled update at 10,000
measured 357.65 µs with history disabled and 539.00 µs with it enabled,
including a median 187.40 µs in capture. Allocation and seeding took
148.7 µs once at 10,000. One hundred subsequent despawn/spawn pairs
took 33.1 µs total with history and reused capacity. The headless case
isolates the history and drawing costs from collision workloads.
[Raw optimized samples](../evidence/011f/final-checks/optimized-measurement.log)

For reproduction, run the `optimized_pose_history_cost` test in release
mode with `--features profiling -- --ignored --nocapture`. The native
capture command and the trace layout are in the
[Windows validation instructions](../experiments/native-interpolation/README.md).
