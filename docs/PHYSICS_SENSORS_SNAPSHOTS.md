# Continuous sensors and physics world snapshots

## Enable a continuous sensor

Attach an ordinary sensor collider with `ColliderDesc2d::sensor = true`,
then call `world.set_sensor_continuous(sensor, true)?`.
`sensor_continuous_enabled` reads the current opt-in.
`PhysicsRuntime2d` exposes the same setter and observation reader.
Physical CCD is independent. An opted-in sensor can observe an ordinary
moving body, and a body flagged for physical CCD still requires a
continuous sensor request on one of its sensor endpoints. If both endpoints
request observations, one canonical stream carries both flags.

| Pair or motion | Observation |
| --- | --- |
| Circles, any circle spin | Analytical relative translation |
| Circle and fixed-orientation rectangle, either endpoint moving | Analytical rounded-rectangle interval |
| Two fixed-orientation rectangles, either endpoint moving | Analytical four-axis interval |
| Two static colliders | Excluded by ordinary sensor policy |
| Moving kinematic sensor or kinematic visitor | Supported under reciprocal filters when either endpoint is a sensor |
| Translating and rotating rectangle, including spin gained in an impact | Continuous interval unsupported. The tick reports affected candidate segments and samples final occupancy |
| Sensor with neither endpoint opted in | Ordinary discrete sensor policy |

A convex fixed-orientation pair has at most one overlap interval for a
constant relative translation. The search combines the forward and reverse
analytical casts and tests for interior overlap. Supported contact
dimensions and world units are those of the ordinary collider API. Endpoint
and midpoint overlap use a coordinate- and travel-scaled guard of 16 machine
epsilons per shape. A supporting face that stays within this guard is treated
as a boundary slide. Penetrations below numerical resolution can therefore
be classified as boundary contact. A contradictory interval that fails the
geometric checks rejects the tick.

The solver supplies the accepted segment of its physical clock. A rebound
can prevent entry, keep a pair inside, or cause re-entry. A sensor sweep
beyond the accepted cut is never published. Sensors leave physical impact
counts, impulses and motion unchanged. Position corrections are discontinuous
and can register a change at fraction 1 after the last integrated segment.

Read `sensor_observation_batches()` after successful standalone steps.
Runtime clients can consult `UpdateReport::sensor_observation_batches`
before processing the delivery window. An empty committed batch may mean
that overlaps persisted. These observations are independent of compact
contact events and detailed contacts, whose ordinary start-of-step sampling
cadence remains in effect. A transient visit can contribute entry and exit
to the continuous stream during one tick and leave no ordinary event.

- `Enter` adds the pair. A new observation of an existing interior overlap
  at the beginning of a tick sets `initial_overlap` and uses fraction 0.
- `Exit` removes the pair. Configuration exits cover filter changes, removal,
  or disabling the last opt-in. Those records can contain retired handles.
- `CoverageLost` clears an active continuous pair on an unsupported angular
  segment. Final occupancy can be re-established by an `Endpoint` observation.
  Consumers that depend on complete angular histories should use the
  `unsupported_rotating_pairs` count in `StepReport::sensors` to identify
  incomplete coverage even when no active pair was lost.

Apply the transitions in sequence to reconstruct the tracked overlap set.
Fractions refer to the original tick. Ordering is fraction, canonical
collider pair, then transition occurrence for the same pair and time.
A boundary shared by two accepted segments can keep one persistent
episode. A point tangent has no positive-duration interior overlap.
The origins distinguish sweep estimates, endpoint samples, configuration
changes, and unsupported rotation. Fraction values have no per-event
contact manifold or surface normal.

The engine bounds sensor work per tick to 2,000,000 tree visits, 1,000,000
leaf examinations, and 131,072 candidates. Active pairs are bounded.
`ContinuousSensorConfig2d::max_transitions_per_tick` admits 1–32,768.
The delivery window admits 131,072 records and 32 batches. Exhaustion
rejects the step. Previous publications, poses, velocities and warm-start
state survive a sensor failure. Commands already applied to the world
before a step remain explicit inputs.

A future angular extension should enumerate every provable interior and
clearance interval per accepted segment, using the existing angular CCD
bounds and independent interval and storage limits. The physical CCD
first-impact search's contact-release band is specific to physical contact
episodes and unsuitable for a complete sensor lifecycle.

## Capture, restore and branch

`world.capture_snapshot()?` returns a reusable opaque
`PhysicsWorldSnapshot2d`. Use `snapshot.fork()?` for another independent
world or `world.fork()?` to copy a live world directly. The returned
`PhysicsBranch2d` contains an owned world and a handle map.
`destination.restore_snapshot(&snapshot)?` atomically replaces any
destination and returns its handle map. World configuration comes from the
snapshot. A returned allocation or token error leaves the destination unchanged.
The API accepts only opaque in-process captures of an invariant-preserving
world, so there is no format version selection or deserialization path.

| State | Capture treatment |
| --- | --- |
| Bodies, colliders, forces, torques, mass, inertia, masks, geometry and materials | Copied, including motion and collider revisions |
| Dense order, occupied slots, generations, retired slots and free list | Copied so structural inputs allocate equivalent local identities |
| Tick, gravity, fixed rate, solver settings, restitution mix, CCD and sensor configuration | Copied |
| Warm-start impulses, anchors, feature keys and support-conditioned restitution history | Copied as persistent solver state |
| Active and delivered compact events, detailed contact phases and endings, CCD batches, continuous sensor lifecycle and delivery windows | Copied, with handles retokened on restore/fork |
| Spatial indices, query outputs, temporary solve and sweep records, spare capacities and profiling results | Rebuilt or measured again on use |
| ECS bindings, presentation poses, external command queues and fixed-step scheduler | Outside the world image |

The engine does not store a separate damping parameter. A force or impulse
already applied to the world is represented by its current force or velocity
state. World images contain no game resources, scoring, timers, random
number generators, external queues or application state.

Every fork and restore issues a fresh world token. To address a captured
body in the destination, call `branch.handles.body(source_body)?`.
The collider mapping works the same way. Handles created after capture,
stale handles and handles from other worlds cannot be mapped. Restoring
also invalidates old destination handles. Reuse the original snapshot
source handles when applying the next restore's map. Branches own their
storage and can outlive their source and intermediate snapshots. Historical
observations may retoken a retired local identity, which remains stale.

Canonical pairs and contact feature keys preserve solver order across a
cold spatial rebuild. Matching successful runs on the same build and
toolchain produce identical physical trajectories under identical inputs.
Derived work counts, capacities, timings, and a pathological spatial
budget rejection can depend on index history. Snapshot metadata estimates
vector payload. Restored worlds allocate scratch on demand.

For runtime-owned worlds use `runtime.physics().capture_snapshot()?`
or `runtime.physics().fork()?`. A fork is an independent
`PhysicsWorld2d`. Reconcile scheduler and ECS state at the application's
own boundary. The runtime does not replace its bound world in place.
The API is for in-memory physics images and isolated simulation.

## Hypothetical projectile

~~~rust
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError,
    PhysicsWorld2d, Pose2d, Shape2d, Velocity2d,
};

fn estimate(live: &PhysicsWorld2d) -> Result<Vec<[f64; 2]>, PhysicsError> {
    let mut branch = live.fork()?.world;
    let shot = branch.create_body(BodyDesc2d {
        pose: Pose2d { position: [-2.1, 0.3], angle: 0.0 },
        mode: BodyMode2d::Dynamic {
            velocity: Velocity2d { linear: [220.0, 0.0], angular: 0.0 },
            mass: MassProperties2d { mass: 1.0, bare_inertia: 1.0 },
        },
    })?;
    branch.attach_collider(shot, ColliderDesc2d::new(Shape2d::Circle { radius: 0.15 }))?;
    branch.set_body_ccd(shot, true)?;
    let mut path = Vec::new();
    for _ in 0..30 {
        branch.step()?;
        path.push(branch.body(shot)?.pose.position);
    }
    Ok(path)
}
~~~

The checked-in prediction example constructs a larger factory fixture and
retains observed impacts, sensor transitions and state digests while comparing
a hypothetical launch, an identical live launch and a changed impulse.

## Native lab and owner smoke test

~~~powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-sensors-snapshots
python -B sandbox/tools/capture_physics_sensors_snapshots.py
~~~

- Choose **1–5** and press **N**. Check pass-through, persistence, a moving
  gate, overlapping gate streams and four events from a rebound. The
  physical state digests on the two panels agree.
- Choose **6**. Press **C**, **N**, **T**, **N**. The replayed live and
  branch digests agree with the original step. Press **B** to fork the live
  world. Press **I** to change only the branch and **H** to launch an
  extra hypothetical disk in it.
- **P** toggles slow playback, **N** advances a paused step, and **R** resets.
- Gold circles mark entries and squares mark exits. Fractions come from
  committed engine observations. Their display positions are interpolated
  along the probe's trajectory using its actual impact poses as cut points.

[Verification, timings and reproduction](PHYSICS_SENSORS_SNAPSHOTS_VERIFICATION.md)
