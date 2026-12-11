# Collision events and spatial queries

## 009B.3B.2 implementation contract

Contact events are optional and sampled from the sorted physical and sensor manifolds used as solver input, prior to pose integration and position correction. One sorted record per canonical full collider pair retains both historical body identities. Comparison emits beginnings and endings, with old-class end followed by new-class begin on a classification change. Contact features and point counts do not change pair identity. Changes to topology and policy are observed at the next successful tick, including after pause. A replacement world starts with empty history. ECS lookup is a separate current-liveness check.

Prepare the pair observations, transitions and output capacity within the existing rollback boundary. Commit history and append a tick batch only after all fallible work succeeds. Keep bounded reusable buffers for up to 262,144 active pairs, 524,288 transitions for one tick or one application update, and up to 32 tick batches. A tick that cannot fit rolls back and retains previously committed batches. A successful standalone tick replaces the prior delivery window. The first successful tick of a runtime update replaces it, and further successful catch-up ticks append. No-tick and failed-first-tick updates leave previously delivered data intact and return zero new batches. Include an empty batch for every successful tracked tick. Applications read batches after pose publication and apply consequences at the next explicit mutation boundary.

Queries share the existing dynamic tree and checked collider geometry. Pose and collider edits mark the index dirty, as does successful pose integration. Rollback discards the stale derived index. The first query on a dirty index refreshes and maintains it without generating collision pairs. Warm queries walk its bounded tree and test exact circle/box geometry, using independent reusable result storage. Point and region results sort by full ColliderId. Ray results sort by distance and then ColliderId. Closest queries retain one best hit during traversal. All forms include exact boundaries, validate finite coordinates in ±1,000,000 m, and read current authoritative geometry. Regions must have positive extents; finite segments must have distinct endpoints. Starting inside or on the boundary gives zero distance and no normal. Outside hits use outward normals where a unique face exists. Query filters use category bits, an optional sensor filter, and optional body/collider exclusions. Foreign and stale exclusions are errors. Queries neither advance time nor alter event history.

Tree visits and leaf examinations are bounded by the current 199,999-node and 100,000-collider limits. Keep up to 65,536 returned results, fail before exposing partial results, and reuse capacity. Numerical solver ordering, response and world ownership stay in place. The opt-in sandbox interaction view uses the existing authored scene and camera.

## Using contact events

Enable `set_contact_tracking(true)` on a standalone `PhysicsWorld2d` or a `PhysicsRuntime2d`. `contact_batches()` yields the last successful delivery window as borrowed batches. Reading it repeatedly leaves it intact. A new successful standalone tick replaces that window. In an integrated update, the first successful tick replaces it and the rest append in increasing tick order. Handle events once when the latest `UpdateReport.event_batches` is nonzero. The count includes ticks with no transitions. A paused update, zero-tick update, failed first tick or tracking disabled yields zero new batches. If some ticks completed before failure, process only their committed batches. Existing scheduling still discards the failed and unexecuted work.

Each event stores canonical collider IDs, corresponding body IDs and `PhysicalBegin`, `PhysicalEnd`, `SensorEnter` or `SensorExit`. Sorted pair comparison gives deterministic pair order. On a classification change, end the old class before beginning the new one. A changing manifold point count or warm-start state has no effect on continuity. A detach, despawn, filter edit, teleport or other structural change affects the next successful observation. A paused scene can therefore retain active history after an endpoint is destroyed. A reused slot carries a distinct generation and may begin a separate interaction. Restored or reloaded authored scenes start with fresh history and no old-world exit batch.

Use `runtime.entity_for(body)` to resolve a still-live bound endpoint. Unbound or destroyed bodies have no live entity association. A [`set_contact_tracking` doctest](../crates/engine/src/physics/events.rs) creates a sensor and dynamic body, consumes an enter, checks liveness and despawns the entity after iteration. The body may already have participated in more catch-up ticks by then. Applications can apply consequences at the next mutation boundary. The solver exposes no reentrant event callback.

The previous observation and staged next observation are compact pair vectors. Transitions use a staging vector and a delivery vector, plus spans for at most 32 ticks. The caps are 262,144 pairs and 524,288 delivered transitions. Reservations are fallible and occur before commit. Overflow returns `PhysicsError::EventLimit` and rolls back the offending tick before event history changes. Clear or disable tracking by toggling it off, which drops its history and capacity. Each history belongs to exactly one world.

A begin describes pre-integration geometry. Querying immediately after that tick can show a separated pair, and the end is reported only when a successful tick subsequently observes absence. Observations use existing reciprocal filters and body-kind eligibility. A sensor pair needs a dynamic participant or at least one kinematic participant, so two static colliders produce no event. Sensors contribute no impulses. Both forms are discrete and can miss transient overlaps between ticks. Continuous collision detection remains a separate problem.

## Querying current geometry

The typed query API adds oriented overlaps, translational casts and
opt-in per-tick contact details. The interfaces and measurements below
document the original transition and query modes.
[Typed queries and detailed contacts](PHYSICS_QUERIES_AND_CONTACTS.md)

Call `query(SpatialQuery, QueryFilter)` on the standalone world or integrated runtime. The [query doctest](../crates/engine/src/physics/collision/query.rs) casts a finite segment at a static wall. The runtime query observes authoritative physical geometry. Commit deferred ECS commands with `flush`, or reconcile explicit low-level ECS edits before querying when their physical destruction should be visible.

- **Point and region.** Coordinates use meters and Y up. Regions are axis-aligned with strictly positive width and height. Point containment and rectangle intersections include touching and reject fat or tight AABB false positives. Results sort by full collider identity. A region uses circle-to-rectangle distance and the four separating axes for boxes.
- **Segment.** Supply distinct finite endpoints in the supported range. Direction is normalized internally and the endpoints are included. Starting inside or on the boundary gives distance zero at the origin, with no surface normal. Outside intersections give the first hit position and outward unit normal, except ambiguous box corners. Tangencies are included within floating-point arithmetic. `RayMode::Closest` keeps the earliest hit and breaks exact distance ties by collider ID. `RayMode::All` sorts by that same key. These are thin rays.
- **Filters.** Sensors are included by default. `categories` intersects the collider's own category. The collider's accepted mask and solver pair policy do not filter the query. Category zero intersects no selection. `body_kind` is optional. Body and collider exclusions require a live handle from the same world. A stale or foreign exclusion returns its identity error. Queries can return static colliders.
- **Synchronization and recovery.** The first query following pose integration or a geometry or collider policy edit synchronizes the existing tree and checked shape cache. It never enumerates global collision pairs. Subsequent warm queries skip the refresh. A rolled-back step invalidates the derived detector, so its next query rebuilds as needed. Query traversal uses a bounded stack independent of detection traversal scratch. Result capacity is reusable and capped at 65,536 records. A failed query clears the incomplete results while leaving authoritative values and committed events intact. Successful borrowed results must be dropped before another mutable query or world operation.

## Focused release measurements

```powershell
cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_interaction
& target/release/examples/physics_interaction.exe persistent 10000
& target/release/examples/physics_interaction.exe queries 10000
powershell -NoProfile -ExecutionPolicy Bypass -File benchmark/physics_interaction/measure.ps1 -Output evidence/009b3b2/new-baseline
python -B benchmark/physics_interaction/measure.py evidence/009b3b2 --audit
```

Thirty sequential launches covered ten cases on an i9-12900KF, Windows 26300.9974, Rust 1.100.1 with LLVM 23.1.5, inherited affinity mask 1 and the High Performance power plan. Each process recorded a cold trial, three warm-ups and six measured trials. Case estimates are medians of three launch medians. The monotonic clock's 100 ns granularity matters for the smallest timings. The initial runner audit treated measured zero as no synchronization. The benchmark independently checks the boolean synchronization flag, so the corrected audit retained all raw launches and resumed the remainder. [Benchmark evidence](../evidence/009b3b2)

Each event sample is one runtime update with three successful ticks. The same fixture runs with tracking disabled, alternating execution order, and exact pose/velocity equality is checked outside the timed calls. The persistent fixture supplies one resting contact per pair. The churn fixture teleports across independent sensors before each measured update, outside its timed region. The small interactive analogue contains a floor, five boxes and a sensor/body pair. The tracked timing includes event preparation and publication. Treat differences between independently summarized update totals as context for their variability.

| Fixture | Colliders | Active pairs at final trial | Per-update transitions at final trial | Tracked total (µs) | Tracking disabled (µs) | Preparation (µs) | Batch publication (µs) | Tracked reserved event bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Interactive | 8 | 5 | 0 | 21.45 | 22.00 | 0.25 | 0.10 | 1,968 |
| Sparse | 1,000 | 0 | 0 | 94.15 | 94.75 | 0.10 | 0.05 | 96 |
| Sparse | 10,000 | 0 | 0 | 1,213.85 | 1,242.75 | 0.25 | 0.10 | 96 |
| Persistent | 1,000 | 500 | 0 | 862.80 | 853.55 | 12.80 | 0.10 | 144,960 |
| Persistent | 10,000 | 5,000 | 0 | 10,118.40 | 9,773.40 | 173.60 | 0.25 | 1,669,920 |
| Churn | 1,000 | 0 | 500 | 286.10 | 271.30 | 7.90 | 0.80 | 144,960 |
| Churn | 10,000 | 0 | 5,000 | 4,354.70 | 4,291.20 | 102.25 | 14.65 | 1,669,920 |

The 10k persistent fixture held 360,072 live bytes at the final trial. The final churn trial also reported 360,072 live bytes, all but its batch metadata in exit events. Odd churn trials held both 5,000 active pairs and 5,000 enter events. The measured trials recorded no tracked capacity growth. That metric describes the tracked vectors only. Preparation is the dominant measured event cost for dense persistent contacts. Sparse tracked/untracked total differences at this scale are too noisy to infer a throughput change.

Query fixtures contain only separated circles. The first dirty sample builds the tree. Subsequent dirty samples mark one pose for maintenance using a same-pose teleport. The reference scans a prepared flat array and uses circle-specific geometry. It excludes index refresh and independently verifies exact hit IDs and distances. The heavy region requests all colliders. Ray hits cross the first row only. Times below are microseconds.

| Query | 1k tree | 10k tree | 10k direct reference | 10k visits / examined leaves / hits |
| --- | ---: | ---: | ---: | --- |
| Dirty point, including synchronization | 4.65 | 87.25 | 40.40 | 27 / 1 / 1 |
| Warm point hit | 0.20 | 0.30 | 40.20 | 27 / 1 / 1 |
| Warm point miss | 0.10 | 0.10 | 40.80 | 1 / 0 / 0 |
| Full region | 44.25 | 598.60 | 94.75 | 19,999 / 10,000 / 10,000 |
| Closest ray, hit | 7.05 | 7.85 | 10.00 | 499 / 100 / 1 |
| All-hits ray | 7.50 | 7.85 | 6.35 | 499 / 100 / 100 |
| Closest ray, miss | 0.20 | 0.20 | 5.30 | 1 / 0 / 0 |

Median initial synchronization for 8, 1k and 10k was 13.8 µs, 272.7 µs and 3,525.3 µs respectively. Median dirty synchronization at 10k was 86.75 µs. The full 10k region spent 234.3 µs in traversal and narrow testing and 350.2 µs in sorting. Result storage reserved 1,441,792 bytes after the 10k region, including spare capacity for reuse. Closest casts retain one hit but traverse the same intersecting branches. The hit-heavy and miss-heavy results illustrate output size and pruning effects for these scenes. They do not establish a universal speedup over exhaustive scanning.

## Windows demonstration

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features profiling -- --physics-interaction
```

The blue segment aims toward the mouse using the current logical viewport and inverse camera. A gold diamond marks the closest hit, and a gold cursor ring reports overlap. The ring is smaller and neutral when the point misses. The sensor remains an outline. Sensor enters increment an application counter and add a temporary bright rim to a live dynamic object. Sensor exits increment a separate counter. Space, N, R, F5, F6 and the camera controls match the authored physics sandbox. Scene replacement clears the counter and highlight.

The final Windows probe verified native startup, ray and overlap marker pixels, closest-hit placement, visible motion, sensor enter/exit console counters, paused cursor aim, pause, one-tick stepping, camera pan/zoom/reset, resize, minimize/restore, reset and clean close. Screenshots show the double rim around the blue circle while it overlaps the sensor. The first probe left the mouse in a different logical cursor state after restore, so its overlay comparison failed. The final probe repositioned the pointer to the same client coordinate. An offline refinement confirmed the floor hit diamond separately from the overlap ring. All seven previous sandbox modes passed their native probes. GPU execution was outside this measurement. [Final interaction captures](../evidence/009b3b2/native-verified) · [Legacy probes](../evidence/009b3b2/native-legacy)

## Limits and follow-up

This baseline supports the next interactive physics laboratory assignment after owner review. Collider queries use current geometry. Event observations use discrete solver input. Fast crossings may evade both event observation and ordinary collision response. Interpolation, swept shapes and continuous collision detection remain future work.

Before UltraMegaPang, design configurable viewport policies, render resolution and UI scaling as independent developer-controlled choices. The interaction view uses the existing viewport and rendering behavior.
