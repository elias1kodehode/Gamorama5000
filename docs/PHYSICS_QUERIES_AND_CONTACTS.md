# Public physics queries and detailed contacts

Use `PhysicsWorld2d::query_geometry` for construction clearance, picking
and translational clearance through current geometry. The API sees live
engine colliders directly, including edits made before the next tick.
The existing `query(SpatialQuery, QueryFilter)` and transition events
remain available.

## Query API

```rust,ignore
fn query_geometry(
    &mut self,
    query: GeometryQuery2d,
    filter: GeometryFilter2d,
) -> Result<GeometryQueryResult2d<'_>, PhysicsError>

fn ray(
    origin: [f64; 2],
    direction: [f64; 2],
    max_distance: f64,
    mode: QueryMode2d,
) -> Result<GeometryQuery2d, PhysicsError>
```

Call `query_geometry` on `PhysicsWorld2d`, `PhysicsRuntime2d` or
`TickInputs`. The `GeometryQuery2d::ray` constructor accepts a finite
direction of any nonzero magnitude and creates a finite segment. The
`profiling` feature exposes `query_geometry_profiled` on the world and
runtime. Both query paths return a borrowed result buffer and
`QueryStats` with synchronization, visits, candidates examined, narrow
tests and reserved output capacity. The next mutable world operation
requires the borrowed result to be released.

| Operation | Shapes tested | Result and order |
| --- | --- | --- |
| `Point { position, mode }` | Circle, oriented box | All containing colliders, or the lowest collider ID in Closest mode |
| `Overlap { pose, shape }` | Circle and oriented box against both shapes | All intersections in collider ID order |
| `Segment { from, to, mode }` | Circle, oriented box | First entry per collider, ordered by distance then collider ID. Closest returns at most one. |
| `Cast { pose, shape, translation, mode }` | All four circle/box pairings | First intersection per collider, same ordering as a segment |

An overlap box with angle zero is axis-aligned. The existing `Region`
variant also accepts min/max corners. All supported colliders are
centered on the owning body. Rotation follows the current body pose.
The engine currently has no independent local collider offsets or
multi-shape colliders.

Queries include touching endpoints, edges and tangencies within
floating-point precision. Overlap uses primitive geometry after AABB
pruning. Overlap results provide identities without contact witnesses
or penetration estimates. Use detailed contacts for the solver's
observed geometry.

### Sweep results and limits

Every hit carries `body`, `collider` and the `sensor` flag.
Ray and cast hits also carry a `QueryImpact2d`.

- `position` is the ray hit or the moving shape center at impact in
  world meters. `distance` is travel in meters. `fraction` is distance
  divided by segment or cast length.
- `normal` is outward from the target, toward the query shape on entry.
  Ambiguous box contacts can return `None`.
- `witness` is the ray hit or an outside circle–circle or circle–box
  surface point. Box–box casts omit a witness because a face may admit
  a continuum of points.
- Starting inside or touching produces distance and fraction zero,
  `initial_overlap = true`, and no normal or witness. This also applies
  when moving away from an initial contact.

All values are world-space, Y up, with positive counterclockwise angles
in radians. Point and segment coordinates are supported within
±1,000,000 m. Overlap and cast poses use the regular body domain of
±100,000 m per component and ±2π radians. Both cast endpoints must
be admitted. Shape radius or half-extent ranges from 0.005 through
100 m. Invalid and nonfinite inputs return `InvalidNumber`. A segment
requires distinct representable endpoints, and a cast requires a finite
nonzero displacement. Use a point or overlap for a stationary probe.

Circle casts use a radius sum against circles and exact strip and corner
intersections against rounded boxes. The inverse circle/box order uses
relative translation in the box frame. Box/box casts intersect time
intervals along four fixed separating axes. All casts keep orientation
and targets fixed. They provide a continuous geometric query along an
explicit path. The separate [rotational sweep](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md)
accepts angular displacement. Physical [continuous collision detection](PHYSICS_CCD.md)
is an optional simulation setting.

### Filters and freshness

The default selects all three body kinds and sensors on any nonzero
category. `categories` intersects the target's category bits.
`accepted_categories = Some(bits)` additionally requires those bits to
intersect the target collider's accepted mask. This models the reciprocal
filter of a virtual collider when combined with the caller's category
selection. The filter can omit sensors and independently select static,
kinematic and dynamic bodies. Exclusions require live handles from the
queried world. A foreign or stale exclusion returns its identity error.
Filtering precedes narrow phase and closest selection. Exact ties break
on the full collider handle, regardless of tree traversal order.

The first query after a pose, shape, material or topology change refreshes
the existing index and checked shape cache. Runtime code should flush
deferred ECS edits or call `reconcile` when physics destruction needs
to be visible. A shape edit or teleport made through the runtime takes
effect immediately in queries. Steps and failed steps invalidate derived
index data as needed. Queries update derived bounds and reusable result
buffers only. Tick count, authoritative bodies, events and warm-start
cache entries are unaffected. Closest mode retains one result and still
visits intersecting branches. Queries may return `QueryLimit` if the
bounded traversal or output budget is exhausted.

### Construction clearance and a high-speed probe

```rust
use gamorama5000_engine::physics::{PhysicsError, PhysicsWorld2d, Pose2d, Shape2d};
use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};

# fn main() -> Result<(), PhysicsError> {
let mut world = PhysicsWorld2d::new()?;
let shape = Shape2d::Circle { radius: 0.25 };
let pose = Pose2d { position: [1.0, 3.0], angle: 0.0 };
let filter = GeometryFilter2d { include_sensors: false, ..Default::default() };
let can_place = world.query_geometry(GeometryQuery2d::Overlap { pose, shape }, filter)?
    .hits.is_empty();
let clearance = world.query_geometry(GeometryQuery2d::Cast {
    pose, shape, translation: [2.0, 0.0], mode: QueryMode2d::Closest,
}, filter)?;
let first_impact = clearance.hits.first().and_then(|hit| hit.impact);
# let _ = (can_place, first_impact);
# Ok(())
# }
```

To grow an existing disk, query the larger circle at its current pose and
set `exclude_body` to the disk's live handle. A sliding box uses the same
cast variant with a box shape and known translation. A fast disk can cast
along anticipated travel to find a small obstacle between its endpoints.

## Detailed contacts

Enable `set_detailed_contact_tracking(true)` on the world or runtime.
`detailed_contact_batches()` exposes each successful tick's borrowed
`contacts` and `ended` slices. They sort by canonical collider pair.
Use `UpdateReport::detailed_contact_batches` to distinguish newly
published runtime batches from a previous window. A standalone world
retains its last successful tick. The runtime retains all successful
ticks in its latest delivery window. Failed ticks leave published
batches intact. Disabling detailed tracking releases its buffers and
restarts detail history when next enabled. Existing transitions can be
enabled separately.

| Field | Timing and convention |
| --- | --- |
| `manifold` | Detection before pose integration, with outward facing pair normal A to B, one or two surface witness pairs and their signed separations in meters |
| `point_motion()` | B relative to A at each witness midpoint after force/gravity integration and before warm starting. Negative normal speed means closing. Tangent is the counterclockwise perpendicular. |
| `material` | Mixed restitution and friction for physical pairs. The coefficient describes material mixing, while the solver can suppress the bounce target. |
| `solved_impulse` | Final accumulated velocity-solver normal and signed friction impulse for this point in N·s, including warm start. The normal target is in m/s after threshold and support processing. |

Sensors supply observed geometry and relative motion, with no material or
solver impulse. Per-point motion uses the manifold's point order.
Positional correction uses a separate solve. Pre-solve motion and final
velocity impulse describe different stages of the same discrete tick.

- `Started` is the first observed tick of a pair/classification.
  `Persisting` denotes uninterrupted observation. A shape change or
  explicit teleport that retains contact produces `GeometryChanged`.
  Material-only edits keep the lifecycle continuous.
- An ending distinguishes removal, rejected reciprocal filters, a changed
  sensor classification, a geometry edit or ordinary separation.
  Historical handles can have expired. When multiple changes occur,
  removal takes precedence, followed by filtering, classification and
  geometry for pairs absent from the new observation. A classification
  change with continuing geometry ends the old kind and starts the new one.
- A renewed observed pair after an absent tick starts again. Resting
  contacts keep persisting, even when the solver needs to apply impulses.
  An observed contact can already be separated when queried after the
  tick's integration. No sub-tick crossing or exact impact time is inferred.

Check `phase == ContactPhase2d::Started` together with a meaningful
negative `normal_speed` or positive solved normal impulse for an
application impact effect. A new geometric contact alone can have zero
physical response. Detailed tracking allocates bounded scratch and
publication buffers when enabled. Up to 65,536 observations and 65,536
endings fit in a delivery window of up to 32 batches. A detail capacity
failure rejects the offending tick through the existing event-limit and
rollback path.

```rust
use gamorama5000_engine::physics::events::ContactPhase2d;

// world is the application's populated PhysicsWorld2d.
world.set_detailed_contact_tracking(true);
world.step()?;
for batch in world.detailed_contact_batches() {
    for hit in batch.contacts.iter().filter(|hit| hit.phase == ContactPhase2d::Started) {
        if hit.point_motion().iter().any(|point| point.normal_speed < -1.0) {
            // Use hit.bodies and hit.manifold.points() for an impact effect.
        }
    }
}
```

## Native query sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-queries
```

- Use **1–7** for point, circle overlap, box overlap, ray, circle cast,
  box cast and detailed contacts. Move the mouse in the geometry panel
  to set the point or destination. The keyboard presets also aim the
  query without moving the mouse.
- Use the **arrow keys** to move the marked box and **Q / E** to rotate
  it. **Z / X** rotate the query box. Results update while paused.
- Use **F** for sensors, **K** for static targets and **H** for
  closest/all on point and travel queries. Use **B** to place the cast
  origin inside the marked box and observe the initial-overlap result.
- In contact mode, press **I** to lift the dynamic box and **N** twice
  to observe its separation. **P** resumes or pauses fixed steps.
  **R** restores the initial state. Close using the window control.

For CCD research, use the analytical casts as per-pair reference cases
and compare predicted time of impact against a relative-motion oracle.
Investigate conservative swept candidate bounds, moving and rotating
targets, simultaneous hit scheduling, and a bounded time-of-impact
solver before integrating any automatic sub-stepping policy.

[Analytical results, timings and native captures](PHYSICS_QUERIES_VERIFICATION.md)
