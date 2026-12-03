# Fixed-step presentation experiment

The fixture includes the repository's exact `crates/engine/src/physics/runtime/schedule.rs` using `include!`. The scheduler and its reports compile in the standalone binary. A small constant-velocity body supplies a known analytical trajectory independent of the production collision solver. The experiment exercises rendering as a pure read of two committed samples.

## Results at revision 7c73295

| Simulated draw cadence | Draw samples in 2 s | Zero-tick frames | Multiple-tick frames | Successful ticks | Final latest / interpolated X |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 Hz | 60 | 0 | 40 | 120 | 240 / 238 |
| 60 Hz | 120 | 40 | 40 | 120 | 240 / 238 |
| 90 Hz | 180 | 60 | 0 | 120 | 240 / 238 |
| 120 Hz | 240 | 120 | 0 | 120 | 240 / 238 |
| 144 Hz | 288 | 168 | 0 | 120 | 240 / 238 |
| Repeating 3, 21, 6, 39, 9, 2, 13, 7 ms | 160 | 80 | 20 | 120 | 240 / 238 |

Fixed render times are generated as `floor(frame_index × 1,000,000,000 / render_rate)` ns. Flooring can put a 60 Hz sample just before its exact physics tick. A later sample catches up with two ticks. All repetitions execute the same 120 steps. The irregular sequence spans exactly two seconds. Each frame compares the unchanged authoritative state before and after reading latest, interpolated and extrapolated poses. A second reference executes the same 120 body steps without sampling.

At each tick the body advances (2, −0.5) units and 0.05 rad. With an X velocity of 120 units/s, previous-to-current interpolation lags the analytic trajectory by exactly two units after the first tick, within the 1e−10 test tolerance. On this linear trajectory extrapolating by the remaining fraction matches the current analytic location after the first tick. On the separate reversal fixture, a half-step prediction reaches x=5 while the actual reversed trajectory reaches x=3. Collision responses and input changes make future velocities uncertain. Latest-pose display introduces a phase-dependent delay below one tick during ordinary real-time forward execution, and repeats and jumps are visible in the CSV. Interpolation replaces those sample-and-hold steps with a consistent one-tick delay. Display queuing can add latency to any scheme.

The seven automated experiments cover constant and irregular cadences, analytical precision, handling of zero and multiple ticks, shortest-arc rotation through wrap and an exact half-turn, teleports and slot reuse, pause/manual step/resume and scene replacement, discarded time and a failed step, and reversal risk. All passed. For a 205 ms admission with catch-up limit four, eight overdue ticks were discarded. The first two planned ticks succeeded, the third failed, the fourth went unexecuted, and the remainder was 300,000,000 billionths. The presentation history contains only successful states. Ten targeted production physics runtime tests also passed, including real-world last-success publication on step failure, pause and manual steps, Y/angle conversion and binding reconciliation. The standalone failure and slot tests model presentation discontinuities. They do not exercise a GPU or rebuild the production solver.

## Recommended ownership and lifecycle

Let the integration layer keep an optional pair of committed physical poses per bound, generation-checked entity/body. A dedicated adapter owned by the runtime is a small way to achieve this. ECS already stores the derived latest-pose component, and storing an additional pair there is possible. It would require writing borrowed components after each success and managing low-level component copies/removals. Application-owned history is useful for game-specific smoothing such as a following camera, but sampling only at the end of an update can skip intermediate ticks. An engine-side adapter can obtain consecutive commits once and supply immutable samples to any number of views. Two 2D poses with three f64 fields require 48 payload bytes per binding; indexing, generation and allocator overhead are additional.

1. Seed both samples with the current authoritative pose on spawn, bind, teleport, rewind or scene replacement. Remove history on unbind/despawn/destroy so a recycled handle cannot inherit motion. Publish the edit even when the schedule executes zero ticks.
2. After **each successful step**, rotate history and capture the new committed pose. Across catch-up ticks retain only the final two. A pre-step input or simulation failure must not rotate history. On failure or a budget discard, collapse to the last committed pose for the discontinuity. Successful authoritative work and valid collision event batches remain available through the runtime.
3. Use the scheduler's `ScheduleReport.remainder / 1_000_000_000.0` for α under running forward simulation. Sample positions as `p0 + α(p1 − p0)` and angles as `a0 + α × ((a1 − a0 + π) mod 2π − π)`, with Euclidean modulo. At exactly half a turn this chooses the negative arc. Rotations over half a turn per tick need unwrapped angle or angular velocity if the visual direction matters.
4. During pause, freeze the current pose and display a manual step immediately. Re-anchor on resume to prevent a visual rewind. A future time-scale setting should affect admitted simulation duration before scheduling. Changing epochs or the time source requires an explicit re-anchor. Alpha derived independently from wall time can disagree with discarded/clamped game time.
5. Physics queries, contacts, events, collision detection, gameplay decisions and the ECS identity registry continue to use authoritative state. Apply axis and unit conversion to the sampled presentation pose, then object/camera/view mapping. Optional pixel snapping belongs after continuous interpolation and before final rasterization in the chosen pixel grid.
6. Production retains drawing commands from the game update. A redraw repeats those commands with a fresh window size. To benefit from redraws faster than updates, an opt-in render-time callback or a prepared snapshot sampling stage must rebuild presentation from read-only state without calling gameplay update. The clock owner must publish the sample pair, admitted fraction and simulation timestamp together. If advancing a presentation-only fraction between updates, clamp at the latest committed sample until the runtime admits more time and freeze on pause, failure or dropped time. Measure scheduling separately before changing the default 60 Hz event-loop policy.

Current production publishes only the latest pose after all scheduled ticks and already exposes the integer fraction. Capturing consecutive successful states is the missing prerequisite for engine-supplied interpolation. The first arena can initially render the latest state; interpolation can be separately approved when observed motion, refresh behavior or camera jitter warrants it. [Current runtime](../../../crates/engine/src/physics/runtime/mod.rs#L575) · [Scheduler](../../../crates/engine/src/physics/runtime/schedule.rs#L98)

## Reproduce

From the repository root on Windows:

```powershell
python -B experiments/viewport-rendering/interpolation/run.py
cargo test --offline --locked -p gamorama5000-engine --lib physics::runtime::tests
```

The Python runner invokes rustfmt check, strict Clippy for normal and test harnesses, release binary/test compilation, seven tests and two raw CSV executions. The repeated 1,048-frame CSV files compared byte-for-byte. Source identity, the compiled scheduler hash, commands, counts and output hash are recorded in [experiment.json](../../../evidence/011a/interpolation/experiment.json). See [raw samples](../../../evidence/011a/interpolation/frames.csv) and the [focused production tests](../../../evidence/011a/interpolation/runtime-tests.txt).
