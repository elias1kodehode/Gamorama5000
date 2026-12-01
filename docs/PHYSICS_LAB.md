# Interactive 2D physics laboratory

## 009C implementation contract

Add an opt-in sandbox mode using the production physics runtime, its ECS ownership and pose publication, and the existing renderer and camera. Build deterministic presets in the sandbox because throughput tiers need dimensioned lattices and changing body counts. All colliders are rendered from current authoritative dimensions. No application-local physics simulation or transform authority is introduced.

Tools select on mouse press using the canonical exact point query. Repositioning keeps the grabbed offset and uses validated teleports while preserving both velocities. Impulse aiming ends on explicit mouse release and applies a bounded center-of-mass velocity edit using authoritative mass. A missing/outside cursor, focus loss, a tool change or replacement cancels pending gestures. The paused runtime still publishes pose edits with an update that executes zero ticks.

Spawn validated ECS-bound bodies through combined construction. Limit the arena to 1,024 total bodies and an explicit batch of ten. Place stress fixtures deterministically with sufficient spacing except for intentional contact stacks. A failing batch reports the number successfully spawned. Preset replacement stages a fresh runtime before installing it.

Keep simulation at its existing 60 Hz. Apply validated iteration edits between ticks, clear stale warm-start history on a real settings change, and preserve event history. Use existing validated velocity edits for the impulse and production checked shape bounds for the diagnostics. Consume only new event batches, including successful prefixes of failed updates. Pause on a fault and require an explicit resume, manual retry or reset. Optional diagnostic geometry stays bounded independently of the scene body limit.

## Launch and controls

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-lab
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-lab --preset contacts100 --overlays
```

The native window has a stable lab title. Tool selections, settings, inspected objects and periodic measurements appear in the console. The mode works without `profiling` and omits the opt-in timing measurements in that configuration.

| Control | Action |
| --- | --- |
| 1 / 2 | Circle / box. Left press creates a single dynamic object at the pointer. |
| 3 | Left press selects the first eligible collider in canonical query order. Hold and move to reposition. |
| 4 | Hold left to aim the selected object, then release to apply. If nothing is selected, press on an object to begin aiming. |
| 5 | Aim the finite ray with the mouse. A gold diamond marks a hit and a white arrow shows its normal when available. A neutral ring marks a miss, and a gold X marks a rejected query. |
| Delete / I | Delete through the ECS/physics lifecycle / inspect the selected body's kind, shape, pose, velocities, mass and material. |
| B | Spawn a batch of ten circles in a separated 5 × 2 grid around the pointer. |
| P / R | Load the next preset / rebuild the current preset. |
| S / M / L | Cycle size, material and mass for future spawns. |
| G | Cycle whole-world gravity. |
| V / C | Cycle velocity and position sweeps. |
| H | Cycle diagnostic overlays. |
| Space / N | Pause or resume / advance one physics tick while paused. |
| Arrows / Q and E / Z and X | Pan / rotate / zoom the existing camera. |
| F1 / F2 | Reset camera / print help. |

Circle radii and box half-widths cycle through 0.45, 0.25 and 0.75 m. Box half-height is 78% of its half-width. Future spawn mass cycles through 1, 0.5 and 3 kg. Friction/restitution presets are 0.60/0.15, 0.20/0.85 and 1.20/0.00. Gravity cycles from ordinary down to zero, reduced down, reversed and rightward. Velocity sweeps cycle 8/4/12/16 and position sweeps 3/0/1/2. Changing the sweep count clears cached impulses while keeping 60 Hz and event history.

Repositioning preserves angular and linear velocity and can create overlaps. The ordinary solver handles them on subsequent ticks within its validated limits. Center-of-mass impulses scale the aim displacement by 2.5 N·s/m, cap its magnitude at 20 N·s and apply `Δv = J / mass`. Angular velocity and stored force remain intact. The preview uses the same cap as release. Missing or out-of-client cursor input, focus loss and tool changes cancel gestures. Simulation faults pause further scheduling until explicit action, while ordinary edits remain available. Correct the cause, press N to retry one tick, resume with Space, or reset with R.

## Presets and bounds

| Preset | Population |
| --- | --- |
| `mixed` | Four dynamic bodies. Circles and rotated boxes with room to spawn. |
| `empty` | Four walls and the outline-only sensor. |
| `stacks` | A five-box and a ten-box stack. |
| `contacts100` | Twenty independent five-box stacks. |
| `separated100` | A zero-gravity 10 × 10 circle lattice. |
| `separated1000` | A wider zero-gravity 40 × 25 lattice, with presentation scale adjusted for the arena. |

Every preset includes four walls and one sensor. Total body capacity is 1,024. Batch positions and capacity are checked before spawning. If a later construction fails, the console reports the successfully created prefix. Reset and preset replacement keep the camera, pause, active tool, spawn settings and overlay choice. They restore preset gravity and default solver iterations and clear old identities, selection, gestures, tick state, event counts and faults.

Overlay levels are 0 for minimal, 1 for collider outlines, 2 for outlines and velocity vectors, and 3 for outlines, vectors and tight AABBs. The first 120 nonselected dynamic rows plus a selected body receive the optional velocity or AABB overlays. Outlines, selection rims, orientation indicators, sensor boundaries and ray markers give shape cues independently of color. AABB visualization asks the production checked geometry for current bounds. The lab does no extra contact pass.

## Implementation and diagnostics

`PhysicsRuntime2d::spawn_bound` owns each body, collider and ECS entity. The lab reads `entity_for` and the runtime-owned presentation, then reads each collider's live dimensions. Mouse conversion uses the inverse of the existing camera with the current logical viewport, divides by presentation units per meter and reflects Y. The selection result is an owned generational `BodyId`, so no borrow survives a world edit. The lab applies `set_velocity` for impulses, retaining the production invalidation policy. Events are counted only when `UpdateReport.event_batches` announces new successful batches. A partial catch-up failure still delivers its successful prefix. Event counts show discrete solver-input observations and ray hits describe current geometry.

Console updates are throttled to approximately once per second. They report current counts, last successful solver-input physical and sensor manifolds, completed ticks, last-update steps, cumulative dropped and failed work, and delivered begins/ends/enters/exits. CPU timing scopes distinguish physics, additional runtime reconciliation/publication, active ray synchronization/traversal, callback, render geometry and CPU queue submission. Application updates, successful physics ticks and successful presentation calls have separate rates. Tracked bytes are capacity estimates for selected vectors and binding storage. Collision and solver capacity estimates come from the last successful step, so paused edits can temporarily leave those estimates stale. GPU execution time and total process memory are outside the measurements.

## Bounded native release observations

Four sequential launches ran for four seconds each on Windows build 26300.9974 with the i9-12900KF and GeForce RTX 5070 using Vulkan. The table reports the last complete update window and the last complete render window from each launch. The tick column is the cumulative successful count at the sampled update-window boundary. Startup samples are kept in the logs. CPU times are means in microseconds. The test used the native compositor and the ordinary scheduler, with no mouse-driven ray in these four runs. This is a short baseline on one desktop. Remote desktop presentation rates and Radeon 780M results were outside the observation.

| Fixture | Bodies / colliders | Physical / sensor manifolds | Ticks | Physics µs | Other runtime µs | Geometry µs | Submit µs | Present/s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Mixed | 9 / 9 | 1 / 0 | 216 | 8.61 | 2.81 | 5.12 | 69.92 | 60.00 |
| Contact stacks | 105 / 105 | 100 / 0 | 217 | 167.57 | 5.79 | 15.99 | 72.42 | 59.99 |
| Separated | 1,005 / 1,005 | 0 / 3 | 218 | 70.64 | 32.35 | 254.74 | 75.64 | 59.98 |
| Separated with extra overlays | 1,005 / 1,005 | 0 / 3 | 215 | 67.91 | 33.64 | 270.13 | 76.10 | 60.01 |

The contact fixture cost more physics time than the larger separated fixture. The separated scene expanded 90,144 vertices in its sampled redraw. The bounded overlays raised that to 93,024, with geometry time increasing from 254.74 to 270.13 µs in these two observations. The individual durations and observed rates vary between launches. The smoke logs independently report the active ray diagnostic. [Commands, host and raw observations](../evidence/009c/baseline)

The 26-check Windows smoke exercised real pointer spawning, selection, paused drag, the impulse preview and release, deletion, settings, batch/preset/reset, sensor counters, manual ticks, ray, camera, resize, minimize/restore and exit. The captured 1 kg body received 5.2083 N·s and changed to 5.2083 m/s, with angular velocity unchanged. [Populated overlay](../evidence/009c/native-checked/populated-overlays.png) · [Impulse preview](../evidence/009c/native-checked/impulse-preview.png) · [Ray and normal](../evidence/009c/native-checked/ray.png)

The laboratory intentionally defers selected-body material editing, contact witness overlays, rain and a 10,000-body native preset. Existing constraints on tall stacks, highly unequal masses and discrete collision detection remain. Future viewport policies, internal render resolution and UI scaling remain independent developer controls before UltraMegaPang.
